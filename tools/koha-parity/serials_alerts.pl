#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records who Koha alerts of a new serial issue (docs/specs/serials/history-and-alerts.md,
# items 26 and 31). It writes the fictional frequencies and patterns of
# `serials-switch-setup.sql`, a fictional branch, patron category and record, four
# fictional patrons (one with no e-mail address) and two monthly subscriptions of that
# record with Koha's own `C4::Serials::NewSubscription`: A names the letter
# `SERIAL_ALERT`, B none. The patrons ask for alerts with Koha's own
# `Koha::Subscription::add_subscriber`, as `opac/opac-alert-subscribe.pl` does. Then it
# runs each step as Koha's receiving page (`serials/serials-edit.pl`: `ModSerialStatus`
# for a listed issue, `NewIssue` for an issue added by hand) and the "generate next"
# button (`serials/serials-collection.pl`, `cud-gennext`) do. Mail never leaves the VM:
# `C4::Letters::SendAlerts` is wrapped to print each call, and `Email::Stuffer`'s
# `send_or_die`, which Koha's own calls last, only prints the patron the e-mail was for.
# It prints the tables the switch reads, before the first step, as SQL; then each step
# with the values sent, the alerts and e-mails it made, and the issues after it.
# Preferences are answered in this process (nothing is written to the copy or its cache).
# Everything runs inside one transaction that is undone at the end, the search index and
# background jobs are not touched, and the next ids are put back exactly where they were,
# so the copy keeps none of it. Run it on the disposable oracle only, with `koha-shell
# library -c 'perl serials_alerts.pl serials-switch-setup.sql' >
# koha-serial-alerts-oracle.tsv`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Letters;
use C4::Serials qw( ModSerialStatus NewIssue NewSubscription );
use Email::Stuffer;
use Koha::Database;
use Koha::Patrons;
use Koha::Subscriptions;
use MARC::Field;
use MARC::Record;
binmode STDOUT, ':encoding(UTF-8)';

my ($setup) = @ARGV;
die "the setup file is required\n" unless $setup;

BEGIN {
    # Nothing goes to the search index or the job queue.
    no warnings qw( redefine once );
    require Koha::BackgroundJob;
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

my $monthly      = 7;     # 'Monthly' in serials-switch-setup.sql
my $number       = 11;    # 'No. {X}'
my $biblio_title = 'Revista ficticia com avisos';

# The preferences the alert reads, answered here so the copy's own stay as they are.
my %preferences = (
    EmailFieldPrimary   => '',
    SendAllEmailsTo     => '',
    ReplytoDefault      => '',
    ReturnpathDefault   => '',
    PreserveSerialNotes => 0,
);
{
    no warnings 'redefine';
    my $preference = \&C4::Context::preference;
    *C4::Context::preference = sub {
        my ( $self, $name ) = @_;
        return $preferences{$name} if defined $name && exists $preferences{$name};
        return $preference->(@_);
    };
}

# One line, tabs and line breaks never inside a value.
sub line { say join "\t", map { my $v = $_ // ''; $v =~ s/[\t\n\r]/ /g; $v } @_ }

my $dbh = C4::Context->dbh;

# The step being recorded, and the patron of each fictional address.
my $step = 0;
my %card_of_address;
{
    no warnings 'redefine';
    my $send_alerts = \&C4::Letters::SendAlerts;
    *C4::Letters::SendAlerts = sub {
        my ( $type, $externalid, $letter ) = @_;
        my ($serialseq) =
            $dbh->selectrow_array( 'SELECT serialseq FROM serial WHERE serialid = ?', undef,
            $externalid );
        line( 'alert', $step, $type, $serialseq, $letter );
        return $send_alerts->(@_);
    };
    *Email::Stuffer::send_or_die = sub {
        my ($self) = @_;
        my $to = $self->email->header_str('To') // '';
        line( 'mail', $step, $card_of_address{$to} // "unknown $to",
            $self->email->header_str('Subject') // '' );
        return 1;
    };
}

# The patrons: card number, surname, first name, e-mail address, and the subscriptions
# whose alerts they ask for.
my @patrons = (
    [ 'FICAL01', 'Souza', 'Ana',  'ana@example.org',  [qw(A B)] ],
    [ 'FICAL02', 'Lima',  'Bia',  'bia@example.org',  ['A'] ],
    [ 'FICAL03', 'Rocha', 'Caio', '',                 ['A'] ],
    [ 'FICAL04', 'Dias',  'Duda', 'duda@example.org', ['B'] ],
);

# The subscriptions: A names Koha's letter, B none.
my %subscriptions = (
    A => { start => '2025-01-15', letter => 'SERIAL_ALERT' },
    B => { start => '2025-01-15', letter => undef },
);

# Each step: a listed issue changed (by its number), an issue added by hand, or "generate
# next" with or without a count of arrived issues. The expected issue always leaves with
# its published date, as Elzevir requires (docs/specs/serials/receiving.md, item 5.3).
my @steps = (
    { of => 'A', number => 'No. 1', status => 2 },    # expected -> arrived: sends
    { of => 'A', number => 'No. 2', status => 3 },    # expected -> late
    { of => 'A', number => 'No. 3', status => 2 },    # expected -> arrived: sends
    { of => 'A', number => 'No. 2', status => 2 },    # late -> arrived
    { of => 'A', number => 'No. 4', status => 41 },   # expected -> missing
    { of => 'A', number => 'No. 4', status => 2 },    # missing -> arrived
    { of => 'A', add => 1, number => 'Suplemento 1', status => 2, planned => '2025-05-01',
      published => '2025-05-01' },                    # added by hand as arrived
    { of => 'A', generate => 2 },                     # two expected issues arrive: sends twice
    { of => 'A', generate => undef },                 # the expected issue is late
    { of => 'A', number => 'No. 7', status => 7 },    # late -> claimed
    { of => 'A', number => 'No. 7', status => 2 },    # claimed -> arrived
    { of => 'A', number => 'No. 8', status => 2 },    # expected -> arrived: sends
    { of => 'B', number => 'No. 1', status => 2 },    # no letter
    { of => 'B', generate => 1 },                     # no letter
);

my @order = qw(
    auser branchcode aqbooksellerid cost aqbudgetid biblionumber startdate periodicity
    numberlength weeklength monthlength lastvalue1 innerloop1 lastvalue2 innerloop2 lastvalue3
    innerloop3 status notes letter firstacquidate irregularity numberpattern locale callnumber
    manualhistory internalnotes serialsadditems staffdisplaycount opacdisplaycount graceperiod
    location enddate skip_serialseq itemtype previousitemtype mana_id ccode
    published_on_template preselect_issues_in_collections_table
);

# The columns the switch reads, by table.
my %columns = (
    branches   => [qw(branchcode branchname branchemail)],
    categories => [qw(categorycode description enrolmentperiod category_type)],
    borrowers  => [
        qw(borrowernumber cardnumber surname firstname email branchcode categorycode
            dateenrolled dateexpiry)
    ],
    subscription_frequencies =>
        [qw(id description displayorder unit unitsperissue issuesperunit)],
    subscription_numberpatterns => [
        qw(id label displayorder description numberingmethod label1 add1 every1
            whenmorethan1 setto1 numbering1 label2 add2 every2 whenmorethan2 setto2 numbering2
            label3 add3 every3 whenmorethan3 setto3 numbering3)
    ],
    subscription => [
        qw(subscriptionid biblionumber librarian branchcode location ccode serialsadditems
            callnumber notes internalnotes periodicity numberpattern locale lastvalue1
            lastvalue2 lastvalue3 innerloop1 innerloop2 innerloop3 countissuesperunit
            firstacquidate startdate numberlength weeklength monthlength enddate graceperiod
            irregularity skip_serialseq closed manualhistory staffdisplaycount
            opacdisplaycount letter)
    ],
    serial => [
        qw(serialid biblionumber subscriptionid serialseq serialseq_x serialseq_y
            serialseq_z status planneddate publisheddate publisheddatetext notes claimdate
            claims_count routingnotes)
    ],
    subscriptionhistory => [
        qw(subscriptionid histstartdate histenddate missinglist recievedlist opacnote
            librariannote)
    ],
    alert => [qw(alertid borrowernumber type externalid)],
);

my $schema  = Koha::Database->schema;
my @counted = qw(subscription_frequencies subscription_numberpatterns subscription serial
    biblio biblioitems biblio_metadata items borrowers alert action_logs zebraqueue
    background_jobs message_queue);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;

# The rows of `$table` that `$where` picks, as the SQL the switch reads, one statement
# per line.
sub dump_table {
    my ( $table, $where, @bind ) = @_;
    my @names = @{ $columns{$table} };
    line( 'sql', "CREATE TABLE `$table` (" . join( ', ', map {"`$_` text"} @names ) . ');' );
    my $rows = $dbh->selectall_arrayref(
        'SELECT ' . join( ',', @names ) . " FROM $table WHERE $where ORDER BY 1", undef,
        @bind );
    return unless @$rows;
    line( 'sql',
        "INSERT INTO `$table` VALUES "
            . join( ',', map { '(' . join( ',', map { $dbh->quote($_) } @$_ ) . ')' } @$rows )
            . ';' );
}

# The issues of a subscription after a step: number, state, planned and published dates.
sub issues {
    my ( $label, $id ) = @_;
    my $rows = $dbh->selectall_arrayref(
        'SELECT serialseq, status, planneddate, publisheddate FROM serial
         WHERE subscriptionid = ? ORDER BY serialid', undef, $id );
    line( 'issue', $step, $label, @$_ ) for @$rows;
}

# "Generate next" as `serials-collection.pl` runs it, with the dates of the issue.
sub generate_next {
    my ( $id, $count ) = @_;
    my $status = defined $count ? 2 : 3;
    for ( 1 .. ( $count || 1 ) ) {
        my $issue = $dbh->selectrow_hashref(
            'SELECT serialid, serialseq, planneddate, publisheddate, publisheddatetext, notes
             FROM serial WHERE status = 1 AND subscriptionid = ?', undef, $id )
            or die "no expected issue\n";
        ModSerialStatus( $issue->{serialid}, $issue->{serialseq}, $issue->{planneddate},
            $issue->{publisheddate}, $issue->{publisheddatetext}, $status, $issue->{notes}, 1 );
    }
}

$schema->storage->txn_begin;
eval {
    $dbh->do('DELETE FROM subscription_numberpatterns');
    $dbh->do('DELETE FROM subscription_frequencies');
    open my $in, '<', $setup or die "$setup: $!\n";
    my $sql = join '', grep { !/^\s*--/ } <$in>;
    close $in;
    $dbh->do($_) for grep {/\S/} split /;\s*\n/, $sql;
    $dbh->do(
        q{INSERT INTO branches (branchcode, branchname, branchemail)
          VALUES ('FIC', 'Biblioteca Ficticia', 'biblioteca@example.org')}
    );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, enrolmentperiod, category_type)
          VALUES ('FICAL', 'Leitor ficticio', 12, 'A')}
    );
    C4::Context->set_userenv( 0, 'alerts', 'FICT-S1', 'Aviso', 'Ficticio', 'FIC',
        'Biblioteca Ficticia', 1, '' );
    my $record = MARC::Record->new;
    $record->append_fields( MARC::Field->new( '245', '0', '0', a => $biblio_title ) );
    my ($biblionumber) = AddBiblio( $record, '', { skip_record_index => 1 } );
    $dbh->do( 'UPDATE biblio SET serial = 1 WHERE biblionumber = ?', undef, $biblionumber );
    line( 'biblionumber', $biblionumber );
    my %id;
    for my $label ( sort keys %subscriptions ) {
        my $wanted    = $subscriptions{$label};
        my %arguments = (
            auser => undef, branchcode => 'FIC', status => 1, numberlength => 12,
            weeklength => 0, monthlength => 0, lastvalue1 => 1, innerloop1 => 0,
            innerloop2 => 0, innerloop3 => 0, irregularity => '', serialsadditems => 0,
            skip_serialseq => 0, manualhistory => 0, numberpattern => $number,
            locale => 'en', graceperiod => 0, biblionumber => $biblionumber,
            periodicity => $monthly, startdate => $wanted->{start},
            firstacquidate => $wanted->{start}, letter => $wanted->{letter},
        );
        $id{$label} = NewSubscription( map { $arguments{$_} } @order );
        line( 'subscription', $label, $id{$label} );
    }
    my @borrowernumbers;
    for my $patron (@patrons) {
        my ( $card, $surname, $first, $email, $asks ) = @$patron;
        $dbh->do(
            q{INSERT INTO borrowers (cardnumber, surname, firstname, email, branchcode,
                  categorycode, dateenrolled, dateexpiry)
              VALUES (?, ?, ?, ?, 'FIC', 'FICAL', '2025-01-01', '2027-12-31')}, undef,
            $card, $surname, $first, $email
        );
        my $borrowernumber = $dbh->last_insert_id( undef, undef, 'borrowers', undef );
        push @borrowernumbers, $borrowernumber;
        $card_of_address{$email} = $card if $email;
        Koha::Subscriptions->find( $id{$_} )->add_subscriber( Koha::Patrons->find($borrowernumber) )
            for @$asks;
        line( 'patron', $card, $borrowernumber, $email ? 'email' : 'no-email', @$asks );
    }
    my $ids     = join ',', map { $dbh->quote($_) } values %id;
    my $patrons = join ',', map { $dbh->quote($_) } @borrowernumbers;
    dump_table( 'branches',   q{branchcode = 'FIC'} );
    dump_table( 'categories', q{categorycode = 'FICAL'} );
    dump_table( 'borrowers',  "borrowernumber IN ($patrons)" );
    dump_table( 'subscription_frequencies',    '1' );
    dump_table( 'subscription_numberpatterns', '1' );
    dump_table( $_, "subscriptionid IN ($ids)" ) for qw(subscription serial subscriptionhistory);
    dump_table( 'alert', "borrowernumber IN ($patrons)" );
    for my $wanted (@steps) {
        $step++;
        my $label = $wanted->{of};
        my $id    = $id{$label};
        if ( exists $wanted->{generate} ) {
            line( 'generate', $step, $label, $wanted->{generate} );
            generate_next( $id, $wanted->{generate} );
        } elsif ( $wanted->{add} ) {
            my @sent = map { $wanted->{$_} } qw(number planned published);
            NewIssue( $sent[0], $id, $biblionumber, $wanted->{status}, @sent[ 1, 2 ], undef,
                undef, undef );
            line( 'step', $step, $label, 'new', $wanted->{status}, @sent );
        } else {
            my $stored = $dbh->selectrow_hashref(
                'SELECT * FROM serial WHERE subscriptionid = ? AND serialseq = ?
                 ORDER BY serialid DESC LIMIT 1', undef, $id, $wanted->{number} )
                or die "no issue $wanted->{number} of $label\n";
            ModSerialStatus( $stored->{serialid}, $stored->{serialseq},
                $stored->{planneddate}, $stored->{publisheddate}, $stored->{publisheddatetext},
                $wanted->{status}, $stored->{notes}, 1 );
            line( 'step', $step, $label, $stored->{status}, $wanted->{status},
                $stored->{serialseq}, $stored->{planneddate}, $stored->{publisheddate} );
        }
        issues( $label, $id );
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
