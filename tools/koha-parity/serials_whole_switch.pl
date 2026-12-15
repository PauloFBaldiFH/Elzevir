#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records a fictional set of serials for the proof of the whole serials switch
# (docs/specs/migration/koha-verification.md, item 28). On the copy's own frequencies and
# numbering patterns, plus one library frequency and one library pattern, it makes with
# Koha's own functions: a fictional branch, patron category and item type; fictional
# patrons; staff with serials sub-permissions; vendors with contacts
# (`Koha::Acquisition::Bookseller`); records (`AddBiblio`); five subscriptions
# (`NewSubscription`) that receive their issues as the receiving page does
# (`ModSerialStatus`, `updateClaim`, and `AddItemFromMarc` with `AddItem2Serial` for the
# Items of arrived issues), a manual history (`ModSubscriptionHistory`), a renewal
# (`ReNewSubscription`), a closing (`CloseSubscription`) and new-issue requests
# (`Koha::Subscription::add_subscriber`).
#
# It prints, as the SQL dump `switch-from-koha` and `verify-koha` read, the table
# definitions as Koha has them and only the rows it made (and the copy's frequencies and
# patterns, which hold no personal data). Then, for each open subscription, it receives
# the expected issue and prints, as `-- next` comment lines, the issue Koha expects next.
#
# Everything runs inside one transaction that is undone at the end, the search index,
# background jobs and alert e-mails are not touched, and the next ids are put back exactly
# where they were, so the copy keeps none of it. Run it on the disposable oracle only,
# with `koha-shell library -c 'perl serials_whole_switch.pl' >
# koha-serials-whole-oracle.sql`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Items qw( AddItemFromMarc );
use C4::Serials qw(
    AddItem2Serial CloseSubscription GetNextExpected ModSerialStatus ModSubscriptionHistory
    NewSubscription ReNewSubscription updateClaim
);
use Koha::Acquisition::Bookseller;
use Koha::Database;
use Koha::Patrons;
use Koha::Subscriptions;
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
    *C4::Letters::SendAlerts                                   = sub { return };
}

# The tables the switch reads, in the order the dump prints them.
my @tables = qw(
    branches categories itemtypes borrowers user_permissions biblio biblioitems
    biblio_metadata items aqbooksellers aqcontacts subscription_frequencies
    subscription_numberpatterns subscription serial serialitems subscriptionhistory alert
);

my @counted = qw(
    biblio biblioitems biblio_metadata items borrowers aqbooksellers aqcontacts
    subscription_frequencies subscription_numberpatterns subscription serial alert
    action_logs zebraqueue background_jobs message_queue suggestions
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

# The copy's rows of a table, by the factory row they are (`id` of the copy, 2026-12-15).
my %frequency = ( weekly => 4, monthly => 7, three_months => 9, irregular => 13 );
my %pattern   = ( number => 1, volume_number_issue => 2, volume_number => 3 );

# The rows the script makes, by table, as the `WHERE` that picks them.
my %made;

sub ids { join ',', map { $dbh->quote($_) } @_ }

# A record with an ISSN, marked serial as `NewSubscription` would.
sub record {
    my ( $title, $issn ) = @_;
    my $record = MARC::Record->new;
    $record->append_fields(
        MARC::Field->new( '022', ' ', ' ', a => $issn ),
        MARC::Field->new( '245', '0', '0', a => $title ),
        MARC::Field->new( '942', ' ', ' ', c => 'FICP' ),
    );
    my ($biblionumber) = AddBiblio( $record, '', { skip_record_index => 1 } );
    $dbh->do( 'UPDATE biblio SET serial = 1 WHERE biblionumber = ?', undef, $biblionumber );
    return $biblionumber;
}

sub subscription {
    my (%wanted) = @_;
    my %arguments = (
        auser => undef, branchcode => 'FIC', status => 1, numberlength => 0, weeklength => 0,
        monthlength => 0, lastvalue1 => 1, innerloop1 => 0, innerloop2 => 0, innerloop3 => 0,
        irregularity => '', serialsadditems => 0, skip_serialseq => 0, manualhistory => 0,
        locale => 'pt-BR', graceperiod => 0, %wanted,
    );
    return NewSubscription( map { $arguments{$_} } @order );
}

# Changes the expected issue to `$status`, as the receiving page sends it, adds the
# arrived issue's Items with their barcodes, and returns the issue's `serialid`.
sub receive {
    my ( $id, $status, @barcodes ) = @_;
    my $issue = GetNextExpected($id) or die "no expected issue of $id\n";
    ModSerialStatus( $issue->{serialid}, $issue->{serialseq}, $issue->{planneddate},
        $issue->{publisheddate}, $issue->{publisheddatetext}, $status, $issue->{notes} );
    my ($biblionumber) = $dbh->selectrow_array(
        'SELECT biblionumber FROM subscription WHERE subscriptionid = ?', undef, $id );
    for my $barcode (@barcodes) {
        my $record = MARC::Record->new;
        $record->append_fields(
            MARC::Field->new(
                '952', ' ', ' ', a => 'FIC', b => 'FIC', y => 'FICP',
                h => $issue->{serialseq}, p => $barcode
            )
        );
        my ( undef, undef, $itemnumber ) =
            AddItemFromMarc( $record, $biblionumber, { skip_record_index => 1 } );
        AddItem2Serial( $issue->{serialid}, $itemnumber );
    }
    return $issue->{serialid};
}

# The expected issue's number and dates.
sub expected {
    my ($id) = @_;
    my $issue = GetNextExpected($id) or return;
    return ( $issue->{serialid}, $issue->{serialseq}, $issue->{planneddate},
        $issue->{publisheddate} );
}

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

$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FIC', 'Biblioteca Ficticia')});
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, enrolmentperiod, category_type)
          VALUES ('FICSW', 'Leitor ficticio', 12, 'A')}
    );
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICP', 'Periodico ficticio')});
    $made{branches}   = q{branchcode = 'FIC'};
    $made{categories} = q{categorycode = 'FICSW'};
    $made{itemtypes}  = q{itemtype = 'FICP'};

    # Patrons who ask for new issues, and staff: `flags` 4 is `catalogue`, 32768 the whole
    # `serials` module (bit 15).
    my %borrower;
    for my $person (
        [ 'reader1', 'FICW-L1', 0,     undef ],
        [ 'reader2', 'FICW-L2', 0,     undef ],
        [ 'reader3', 'FICW-L3', 0,     undef ],
        [ 'staff1',  'FICW-S1', 4,     'fic.periodicos' ],
        [ 'staff2',  'FICW-S2', 32772, 'fic.chefe' ],
        [ 'staff3',  'FICW-S3', 4,     'fic.renovacoes' ],
        )
    {
        my ( $key, $card, $flags, $userid ) = @$person;
        $dbh->do(
            q{INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode,
                  dateenrolled, dateexpiry, flags, userid)
              VALUES (?, 'Ficticia', ?, 'FIC', 'FICSW', '2026-01-02', '2028-12-31', ?, ?)},
            undef, $card, $key, $flags, $userid
        );
        $borrower{$key} = $dbh->last_insert_id( undef, undef, 'borrowers', undef );
    }
    my %granted = (
        staff1 => [qw(create_subscription edit_subscription receive_serials)],
        staff3 => [qw(claim_serials renew_subscription check_expiration routing superserials)],
    );
    for my $key ( sort keys %granted ) {
        $dbh->do( 'INSERT INTO user_permissions (borrowernumber, module_bit, code) VALUES (?, 15, ?)',
            undef, $borrower{$key}, $_ )
            for @{ $granted{$key} };
    }
    my $patrons = ids( values %borrower );
    $made{borrowers}        = "borrowernumber IN ($patrons)";
    $made{user_permissions} = "borrowernumber IN ($patrons)";

    # Vendors: one with a claims contact, one without.
    my $agency = Koha::Acquisition::Bookseller->new( { name => 'Agencia Ficticia', active => 1 } )
        ->store;
    $agency->contacts(
        [   { name => 'Ana', email => 'ana@example.org', claimissues => 1, serialsprimary => 1 },
            { name => 'Bia', email => 'bia@example.org', claimissues => 0, serialsprimary => 0 },
        ]
    );
    my $publisher = Koha::Acquisition::Bookseller->new( { name => 'Editora Ficticia', active => 1 } )
        ->store;
    my $vendors = ids( $agency->id, $publisher->id );
    $made{aqbooksellers} = "id IN ($vendors)";
    $made{aqcontacts}    = "booksellerid IN ($vendors)";

    # A library frequency and pattern beside the copy's rows.
    $dbh->do(
        q{INSERT INTO subscription_frequencies
              (description, displayorder, unit, unitsperissue, issuesperunit)
          VALUES ('A cada 10 dias ficticio', 14, 'day', 10, 1)}
    );
    my $ten_days = $dbh->last_insert_id( undef, undef, 'subscription_frequencies', undef );
    $dbh->do(
        q{INSERT INTO subscription_numberpatterns
              (label, displayorder, description, numberingmethod, label1, add1, every1,
               whenmorethan1, setto1, label2, add2, every2, whenmorethan2, setto2)
          VALUES ('Ano e numero ficticio', 5, NULL, 'Ano {Y}, n. {X}', 'Numero', 1, 1, 6, 1,
                  'Ano', 1, 6, 99999, 1)}
    );
    my $year_number = $dbh->last_insert_id( undef, undef, 'subscription_numberpatterns', undef );
    $made{subscription_frequencies}    = '1';
    $made{subscription_numberpatterns} = '1';

    my %id;
    my @records;

    # A: monthly, adds Items, with a vendor, a grace period, alerts, and issues arrived,
    # late, claimed and missing.
    push @records, record( 'Revista ficticia mensal', '0000-0019' );
    $id{A} = subscription(
        biblionumber => $records[-1], periodicity => $frequency{monthly},
        numberpattern => $pattern{number}, numberlength => 12, startdate => '2026-01-15',
        firstacquidate => '2026-01-15', serialsadditems => 1, itemtype => 'FICP',
        aqbooksellerid => $agency->id, graceperiod => 5, letter => 'SERIAL_ALERT',
        callnumber => '050 F447',
    );
    receive( $id{A}, 2, 'FICW0001', 'FICW0002' );
    receive( $id{A}, 3 );
    updateClaim( receive( $id{A}, 3 ) );
    receive( $id{A}, 41 );
    receive( $id{A}, 2, 'FICW0003' );
    my $a = Koha::Subscriptions->find( $id{A} );
    $a->add_subscriber( Koha::Patrons->find( $borrower{$_} ) ) for qw(reader1 reader2 reader1);

    # B: weekly, three counters, an issue not issued, one deleted and one damaged; closed.
    push @records, record( 'Boletim ficticio semanal', '0000-0027' );
    $id{B} = subscription(
        biblionumber => $records[-1], periodicity => $frequency{weekly},
        numberpattern => $pattern{volume_number_issue}, weeklength => 26,
        startdate => '2026-03-02', firstacquidate => '2026-03-02', lastvalue1 => 3,
        lastvalue2 => 1, lastvalue3 => 1, aqbooksellerid => $publisher->id,
    );
    receive( $id{B}, $_ ) for 2, 5, 6, 43;
    CloseSubscription( $id{B} );

    # C: the library's frequency and pattern, an irregular position that skips its number,
    # renewed.
    push @records, record( 'Folha ficticia decenal', '0000-0035' );
    $id{C} = subscription(
        biblionumber => $records[-1], periodicity => $ten_days, numberpattern => $year_number,
        monthlength => 6, startdate => '2026-02-01', firstacquidate => '2026-02-01',
        lastvalue1 => 1, lastvalue2 => 2026, irregularity => '3', skip_serialseq => 1,
    );
    receive( $id{C}, 2 ) for 1, 2;
    ReNewSubscription(
        {   subscriptionid => $id{C}, user => undef, startdate => '2026-08-01',
            numberlength => 0, weeklength => 0, monthlength => 6,
        }
    );
    $a->add_subscriber( Koha::Patrons->find( $borrower{reader3} ) );
    Koha::Subscriptions->find( $id{C} )->add_subscriber( Koha::Patrons->find( $borrower{reader3} ) );

    # D: every three months, a manual history with its own lists, dates and notes.
    push @records, record( 'Anuario ficticio trimestral', '0000-0043' );
    $id{D} = subscription(
        biblionumber => $records[-1], periodicity => $frequency{three_months},
        numberpattern => $pattern{volume_number}, numberlength => 8,
        startdate => '2026-01-01', firstacquidate => '2026-01-10', manualhistory => 1,
        lastvalue1 => 12, lastvalue2 => 1,
    );
    receive( $id{D}, 2 );
    ModSubscriptionHistory( $id{D}, '2020-01-01', '2026-12-31', 'v. 1-11; v. 12, n. 1',
        'v. 4, n. 2', 'Colecao na sala de periodicos.', 'Doacao ficticia ate 2019.' );

    # E: irregular, four issues.
    push @records, record( 'Caderno ficticio irregular', '0000-0051' );
    $id{E} = subscription(
        biblionumber => $records[-1], periodicity => $frequency{irregular},
        numberpattern => $pattern{number}, numberlength => 4, startdate => '2026-01-10',
        firstacquidate => '2026-01-10',
    );
    receive( $id{E}, 2 );

    # A request of a type Koha no longer writes, as older versions left them.
    $dbh->do( q{INSERT INTO alert (borrowernumber, type, externalid) VALUES (?, 'virtual', ?)},
        undef, $borrower{reader2}, $id{B} );

    my $records = ids(@records);
    $made{$_} = "biblionumber IN ($records)" for qw(biblio biblioitems biblio_metadata items);
    my $subscriptions = ids( values %id );
    $made{$_} = "subscriptionid IN ($subscriptions)"
        for qw(subscription serial subscriptionhistory);
    $made{serialitems} = "serialid IN (SELECT serialid FROM serial WHERE subscriptionid IN ($subscriptions))";
    $made{alert}       = "borrowernumber IN ($patrons)";

    say '-- Fictional serials recorded on the Koha oracle by tools/koha-parity/serials_whole_switch.pl';
    say '-- (docs/specs/migration/koha-verification.md, item 28); every row was undone afterwards.';
    my ($today) = $dbh->selectrow_array('SELECT CURDATE()');
    say "-- recorded $today";
    say "-- subscription $_ $id{$_}" for sort keys %id;
    dump_table( $_, $made{$_} ) for @tables;

    # The issue Koha expects after the expected one arrives, for each open subscription.
    for my $key (qw(A C D E)) {
        my ( $serialid, $serialseq, $planned, $published ) = expected( $id{$key} );
        ModSerialStatus( $serialid, $serialseq, $planned, $published, undef, 2, undef );
        my ( undef, @next ) = expected( $id{$key} );
        say join "\t", "-- next $id{$key}", $serialseq, map { $_ // '' } @next;
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
