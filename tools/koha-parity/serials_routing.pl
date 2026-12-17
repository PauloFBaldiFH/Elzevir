#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the proof of routing lists (docs/specs/serials/routing-lists.md, item 23). With
# Koha's own functions it makes fictional branches, a patron category and item type,
# fictional patrons and one staff member with the `routing` permission, a serial record
# (`AddBiblio`) and a monthly subscription (`NewSubscription`) whose first two issues
# arrive with one Item each (`ModSerialStatus`, `AddItemFromMarc`, `AddItem2Serial`). The
# Item of the later issue is made first, at another branch, so that only the issues'
# order names the slip's branch. Three holds wait on the record (`AddReserve`): one of a
# patron who will join the list, one of a patron who never does, and one for an Item.
#
# It prints those rows as the SQL dump `switch-from-koha` reads, with the table
# definitions as Koha has them. Then it changes the list as the routing list pages do:
# `serials/routing.pl` adds patrons (`addroutingmember`, a patron already on the list
# ignored), removes one (`delroutingmember`) and saves the note (`serial.routingnotes` of
# every issue); `serials/reorder_members.pl` moves one (`reorder_members`);
# `serials/routing-preview.pl` prints the slip with `RoutingListAddReserves` on (its
# `AddReserve` and `ModReserve` calls, made here as the page makes them, so the
# preference itself is not changed) and deletes the list. After each step it prints, as
# `--` comment lines, the list (card numbers in `getroutinglist` order, with their
# rankings) and the note as `GetSerials` gives it; with the slip, the slip's branch and
# patrons; and the record's hold queue at the start and after the slip.
#
# Preferences the holds read are answered in this process (nothing is written to the
# copy or its cache): `AllowHoldDateInFuture` off, as Elzevir has it. Everything runs
# inside one transaction that is undone at the end, the search index, background jobs and
# notices are not touched, and the next ids are put back exactly where they were, so the
# copy keeps none of it. Run it on the disposable oracle only, with `koha-shell library
# -c 'perl serials_routing.pl' > koha-routing-lists-oracle.sql`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Items qw( AddItemFromMarc );
use C4::Reserves qw( AddReserve ModReserve );
use C4::Serials qw(
    AddItem2Serial GetNextExpected GetSerials GetSubscription ModSerialStatus NewSubscription
    addroutingmember delroutingmember getroutinglist reorder_members
);
use Koha::Biblios;
use Koha::Database;
use Koha::Libraries;
use MARC::Field;
use MARC::Record;
binmode STDOUT, ':encoding(UTF-8)';

BEGIN {
    # Nothing goes to the search index, the job queue or anyone's mailbox.
    no warnings qw( redefine once );
    require C4::Letters;
    require Koha::BackgroundJob;
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
    *C4::Letters::EnqueueLetter                                = sub { return };
    *C4::Letters::SendAlerts                                   = sub { return };
}

# The preferences the holds read, answered here so the copy's own stay as they are.
my %preferences = ( AllowHoldDateInFuture => 0, HoldsLog => 0, RealTimeHoldsQueue => 0 );
{
    no warnings 'redefine';
    my $preference = \&C4::Context::preference;
    *C4::Context::preference = sub {
        my ( $self, $name ) = @_;
        return $preferences{$name} if defined $name && exists $preferences{$name};
        return $preference->(@_);
    };
}

# The tables the switch reads, in the order the dump prints them.
my @tables = qw(
    branches categories itemtypes borrowers user_permissions biblio biblioitems
    biblio_metadata items reserves subscription_frequencies subscription_numberpatterns
    subscription serial serialitems subscriptionhistory subscriptionroutinglist
);

my @counted = qw(
    biblio biblioitems biblio_metadata items borrowers reserves subscription serial
    subscriptionroutinglist action_logs zebraqueue background_jobs message_queue
);

my @order = qw(
    auser branchcode aqbooksellerid cost aqbudgetid biblionumber startdate periodicity
    numberlength weeklength monthlength lastvalue1 innerloop1 lastvalue2 innerloop2 lastvalue3
    innerloop3 status notes letter firstacquidate irregularity numberpattern locale callnumber
    manualhistory internalnotes serialsadditems staffdisplaycount opacdisplaycount graceperiod
    location enddate skip_serialseq itemtype previousitemtype mana_id ccode
    published_on_template preselect_issues_in_collections_table
);

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my %next   = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;

# The copy's monthly frequency and number pattern (`id` of the copy, 2026-12-15).
my $monthly = 7;
my $number  = 1;

# The rows the script makes, by table, as the `WHERE` that picks them.
my %made;

sub ids { join ',', map { $dbh->quote($_) } @_ }

# One comment line, tabs and line breaks never inside a value.
sub line { say join "\t", map { my $v = $_ // ''; $v =~ s/[\t\n\r]/ /g; $v } @_ }

# The table as Koha defines it and the rows `$where` picks, as `mysqldump` prints them.
sub dump_table {
    my ( $table, $where ) = @_;
    my ( undef, $create ) = $dbh->selectrow_array("SHOW CREATE TABLE `$table`");
    say "$create;";
    my $sth = $dbh->prepare("SELECT * FROM `$table` WHERE $where ORDER BY 1");
    $sth->execute;
    my @names = @{ $sth->{NAME} };
    my $rows  = $sth->fetchall_arrayref;
    return unless @$rows;
    say "INSERT INTO `$table` (", join( ',', map {"`$_`"} @names ), ') VALUES ',
        join( ",\n  ", map { '(' . join( ',', map { $dbh->quote($_) } @$_ ) . ')' } @$rows ),
        ';';
}

my %card_of;

# The list as `getroutinglist` gives it and the note as the pages read it, after `$step`.
sub list {
    my ( $step, $subscriptionid ) = @_;
    my @members = getroutinglist($subscriptionid);
    line( "-- list $step", map {"$card_of{ $_->{borrowernumber} }:$_->{ranking}"} @members );
    my ( undef, @serials ) = GetSerials($subscriptionid);
    line( "-- note $step", $serials[0]->{routingnotes} );
}

# The record's hold queue, as `reserves` orders it.
sub holds {
    my ( $step, $biblionumber ) = @_;
    my $rows = $dbh->selectall_arrayref(
        'SELECT borrowernumber, priority, branchcode, itemnumber, found FROM reserves
         WHERE biblionumber = ? ORDER BY priority, reserve_id', undef, $biblionumber );
    for my $row (@$rows) {
        my ( $borrowernumber, $priority, $branchcode, $itemnumber, $found ) = @$row;
        line( "-- hold $step", $card_of{$borrowernumber}, $priority,
            Koha::Libraries->find($branchcode)->branchname, defined $itemnumber ? 1 : 0,
            $found );
    }
}

$schema->storage->txn_begin;
eval {
    $dbh->do(
        q{INSERT INTO branches (branchcode, branchname) VALUES
              ('FIC', 'Biblioteca Ficticia'), ('FIC2', 'Sala Ficticia'),
              ('FIC3', 'Anexo Ficticio')}
    );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, enrolmentperiod, category_type)
          VALUES ('FICRT', 'Leitor ficticio', 12, 'A')}
    );
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICP', 'Periodico ficticio')});
    $made{branches}   = q{branchcode IN ('FIC', 'FIC2', 'FIC3')};
    $made{categories} = q{categorycode = 'FICRT'};
    $made{itemtypes}  = q{itemtype = 'FICP'};

    # Readers L1 to L5 join the list, R1 never does; S1 is staff with `catalogue` (flags
    # 4) and the `serials` sub-permission `routing` (module bit 15).
    my %borrower;
    for my $person (
        [ 'L1', 'Lia',  0, undef ],
        [ 'L2', 'Rui',  0, undef ],
        [ 'L3', 'Eva',  0, undef ],
        [ 'L4', 'Ivo',  0, undef ],
        [ 'L5', 'Ana',  0, undef ],
        [ 'R1', 'Bia',  0, undef ],
        [ 'S1', 'Caio', 4, 'fic.circulacao' ],
        )
    {
        my ( $key, $first, $flags, $userid ) = @$person;
        my $card = "FICR-$key";
        $dbh->do(
            q{INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode,
                  dateenrolled, dateexpiry, flags, userid)
              VALUES (?, 'Ficticia', ?, 'FIC', 'FICRT', '2026-01-02', '2028-12-31', ?, ?)},
            undef, $card, $first, $flags, $userid
        );
        $borrower{$key} = $dbh->last_insert_id( undef, undef, 'borrowers', undef );
        $card_of{ $borrower{$key} } = $card;
    }
    $dbh->do( q{INSERT INTO user_permissions (borrowernumber, module_bit, code) VALUES (?, 15, 'routing')},
        undef, $borrower{S1} );
    my $patrons = ids( values %borrower );
    $made{borrowers}        = "borrowernumber IN ($patrons)";
    $made{user_permissions} = "borrowernumber IN ($patrons)";

    my $record = MARC::Record->new;
    $record->append_fields(
        MARC::Field->new( '022', ' ', ' ', a => '0000-0078' ),
        MARC::Field->new( '245', '0', '0', a => 'Revista ficticia em circulacao' ),
        MARC::Field->new( '942', ' ', ' ', c => 'FICP' ),
    );
    my ($biblionumber) = AddBiblio( $record, '', { skip_record_index => 1 } );
    $dbh->do( 'UPDATE biblio SET serial = 1 WHERE biblionumber = ?', undef, $biblionumber );

    my %arguments = (
        auser => undef, branchcode => 'FIC', status => 1, numberlength => 12, weeklength => 0,
        monthlength => 0, lastvalue1 => 1, innerloop1 => 0, innerloop2 => 0, innerloop3 => 0,
        irregularity => '', serialsadditems => 1, skip_serialseq => 0, manualhistory => 0,
        locale => 'pt-BR', graceperiod => 0, biblionumber => $biblionumber,
        periodicity => $monthly, numberpattern => $number, startdate => '2026-01-15',
        firstacquidate => '2026-01-15', itemtype => 'FICP',
    );
    my $subscriptionid = NewSubscription( map { $arguments{$_} } @order );

    # The first two issues arrive; the second issue's Item is made first, at FIC3, and
    # the first issue's at FIC2, so Koha's slip branch (the Item of the earliest issue)
    # differs from the lowest Item number's.
    my @arrived;
    for ( 1 .. 2 ) {
        my $issue = GetNextExpected($subscriptionid) or die "no expected issue\n";
        ModSerialStatus( $issue->{serialid}, $issue->{serialseq}, $issue->{planneddate},
            $issue->{publisheddate}, $issue->{publisheddatetext}, 2, $issue->{notes} );
        push @arrived, $issue;
    }
    my %item;
    for my $made ( [ $arrived[1], 'FIC3', 'FICR0002' ], [ $arrived[0], 'FIC2', 'FICR0001' ] ) {
        my ( $issue, $holding, $barcode ) = @$made;
        my $marc = MARC::Record->new;
        $marc->append_fields(
            MARC::Field->new(
                '952', ' ', ' ', a => 'FIC', b => $holding, y => 'FICP',
                h => $issue->{serialseq}, p => $barcode
            )
        );
        my ( undef, undef, $itemnumber ) =
            AddItemFromMarc( $marc, $biblionumber, { skip_record_index => 1 } );
        AddItem2Serial( $issue->{serialid}, $itemnumber );
        $item{$holding} = $itemnumber;
    }

    # The holds waiting before the list exists: L2 and R1 on the record, L5 for the Item
    # at FIC3 (picked up at FIC, so it is not set aside at once).
    AddReserve(
        {   branchcode => 'FIC', borrowernumber => $borrower{L2}, biblionumber => $biblionumber,
            priority => 1
        }
    );
    AddReserve(
        {   branchcode => 'FIC', borrowernumber => $borrower{R1}, biblionumber => $biblionumber,
            priority => 2
        }
    );
    AddReserve(
        {   branchcode => 'FIC', borrowernumber => $borrower{L5}, biblionumber => $biblionumber,
            priority => 3, itemnumber => $item{FIC3}
        }
    );

    $made{$_} = "biblionumber = $biblionumber"
        for qw(biblio biblioitems biblio_metadata items reserves);
    $made{subscription_frequencies}    = '1';
    $made{subscription_numberpatterns} = '1';
    $made{$_} = "subscriptionid = $subscriptionid"
        for qw(subscription serial subscriptionhistory subscriptionroutinglist);
    $made{serialitems} =
        "serialid IN (SELECT serialid FROM serial WHERE subscriptionid = $subscriptionid)";

    say '-- Fictional routing list recorded on the Koha oracle by tools/koha-parity/serials_routing.pl';
    say '-- (docs/specs/serials/routing-lists.md, item 23); every row was undone afterwards.';
    my ($today) = $dbh->selectrow_array('SELECT CURDATE()');
    say "-- recorded $today";
    say "-- subscription $subscriptionid";
    dump_table( $_, $made{$_} ) for @tables;
    holds( 0, $biblionumber );

    my $routingid = sub {
        my ($key) = @_;
        my ($id) = $dbh->selectrow_array(
            'SELECT routingid FROM subscriptionroutinglist
             WHERE subscriptionid = ? AND borrowernumber = ?', undef, $subscriptionid,
            $borrower{$key} );
        return $id;
    };

    # Each step as the pages send it: what it is, then whose card numbers or what text.
    my @steps = (
        [ add    => qw(L1 L2 L3) ],
        [ add    => qw(L2 L4) ],          # L2 is on the list already
        [ move   => 'L4', 1 ],
        [ move   => 'L1', 9 ],            # past the end
        [ remove => 'L3' ],
        [ note   => 'Passe adiante em uma semana.' ],
        [ add    => 'L5' ],
        [ move   => 'L1', 2 ],
        ['slip'],
        ['delete'],
    );
    my $step = 0;
    for my $wanted (@steps) {
        $step++;
        my ( $op, @values ) = @$wanted;
        if ( $op eq 'add' ) {
            line( "-- step $step", $op, map {"FICR-$_"} @values );

            # routing.pl `cud-add_new_recipients`: a duplicate is caught and ignored.
            for my $key (@values) {
                eval { addroutingmember( $borrower{$key}, $subscriptionid ); 1 }
                    or line( "-- refused $step", "FICR-$key" );
            }
        } elsif ( $op eq 'move' ) {
            line( "-- step $step", $op, "FICR-$values[0]", $values[1] );
            reorder_members( $subscriptionid, $routingid->( $values[0] ), $values[1] );
        } elsif ( $op eq 'remove' ) {
            line( "-- step $step", $op, "FICR-$values[0]" );
            delroutingmember( $routingid->( $values[0] ), $subscriptionid );
        } elsif ( $op eq 'note' ) {
            line( "-- step $step", $op, $values[0] );

            # routing.pl `cud-save`.
            $dbh->do( 'UPDATE serial SET routingnotes = ? WHERE subscriptionid = ?',
                undef, $values[0], $subscriptionid );
        } elsif ( $op eq 'slip' ) {
            line( "-- step $step", $op );
            slip( $step, $subscriptionid, $biblionumber );
        } elsif ( $op eq 'delete' ) {
            line( "-- step $step", $op );

            # routing-preview.pl `cud-delete`.
            delroutingmember( undef, $subscriptionid );
            $dbh->do( 'UPDATE serial SET routingnotes = NULL WHERE subscriptionid = ?',
                undef, $subscriptionid );
        }
        list( $step, $subscriptionid );
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;

# routing-preview.pl `cud-save_and_preview` with `RoutingListAddReserves`, then the
# printed slip: its branch, patrons and the hold queue after it.
sub slip {
    my ( $step, $subscriptionid, $biblionumber ) = @_;
    my @routinglist = getroutinglist($subscriptionid);
    my $subs        = GetSubscription($subscriptionid);
    my $items       = Koha::Biblios->find($biblionumber)->items->search_ordered;
    my $branch =
          $items->count
        ? $items->next->holding_branch->branchcode
        : $subs->{branchcode};
    for my $routing (@routinglist) {
        my $sth = $dbh->prepare(
            'SELECT * FROM reserves WHERE biblionumber = ? AND borrowernumber = ? LIMIT 1');
        $sth->execute( $biblionumber, $routing->{borrowernumber} );
        my $reserve = $sth->fetchrow_hashref;
        if ( $reserve && $routing->{borrowernumber} == $reserve->{borrowernumber} ) {
            ModReserve(
                {   rank           => $routing->{ranking},
                    biblionumber   => $biblionumber,
                    borrowernumber => $routing->{borrowernumber},
                    branchcode     => $branch
                }
            );
        } else {
            AddReserve(
                {   branchcode     => $branch,
                    borrowernumber => $routing->{borrowernumber},
                    biblionumber   => $biblionumber,
                    priority       => $routing->{ranking},
                    notes          => undef,
                    title          => $subs->{bibliotitle},
                }
            );
        }
    }
    line( "-- slip-branch $step", Koha::Libraries->find($branch)->branchname );
    line( "-- slip $step", map { $card_of{ $_->{borrowernumber} } } getroutinglist($subscriptionid) );
    holds( $step, $biblionumber );
}
