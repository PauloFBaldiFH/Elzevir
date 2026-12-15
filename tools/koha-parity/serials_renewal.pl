#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's renewal, expiry answers, closing and reopening of fictional
# subscriptions (docs/specs/serials/renewal-and-expiry.md, item 23). It writes the
# fictional frequencies and patterns of `serials-switch-setup.sql`, a fictional branch
# and record, and one subscription per scenario with Koha's own
# `C4::Serials::NewSubscription`, which computes each end date. The scenarios cover
# lengths in issues, weeks and months; monthly, weekly, ten-day and twice-a-month
# frequencies; a month-end start; an irregular frequency with a length in issues; and a
# subscription that ended long ago. All dates are decades away from today, so the real
# today decides nothing.
#
# For each scenario it prints the subscription and its end date, then adds issues one by
# one with `NewIssue` at chosen planned and published dates and prints the answers of
# `abouttoexpire`, `HasSubscriptionExpired` and `HasSubscriptionStrictlyExpired` after
# creation and after each issue. Then it runs `ReNewSubscription` with a new start and
# length, prints the new end date and the answers again. One more subscription, with its
# expected issue and an arrived one, is closed with `CloseSubscription` and reopened with
# `ReopenSubscription`, and the states of its issues are printed after each. The tables
# the switch reads are printed as SQL before any issue is added and before any renewal.
#
# Everything runs inside one transaction that is undone at the end, the search index and
# background jobs are not touched, and the next ids are put back exactly where they were,
# so the copy keeps none of it. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl serials_renewal.pl serials-switch-setup.sql'
# > koha-renewal-oracle.tsv`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Serials qw(
    CloseSubscription HasSubscriptionExpired HasSubscriptionStrictlyExpired NewIssue
    NewSubscription ReNewSubscription ReopenSubscription abouttoexpire
);
use Koha::Database;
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

# Frequencies of serials-switch-setup.sql.
my %frequency = (
    monthly => 7, weekly => 2, ten_days => 3, twice_a_month => 4, irregular => 5,
    month   => 1,
);
my $number = 11;    # 'No. {X}'

# label, frequency, start, first issue, length (unit and count), end date (irregular
# only), the issues added one by one (planned and published), and the renewal (start,
# unit and count).
my @scenarios = (
    {   label => 'monthly-issues', frequency => 'monthly', start => '2040-01-01',
        first => '2040-01-15', length => [ issues => 12 ],
        added => [ [ '2040-11-15', '2040-11-15' ], [ '2040-12-15', '2040-12-15' ],
            [ '2041-01-15', '2041-01-15' ] ],
        renew => [ '2041-01-01', issues => 12 ],
    },
    {   label => 'weekly-weeks', frequency => 'weekly', start => '2040-03-02',
        first => '2040-03-02', length => [ weeks => 52 ],
        added => [ [ '2041-02-15', '2041-02-15' ], [ '2041-02-22', '2041-02-22' ],
            [ '2041-03-01', '2041-03-01' ] ],
        renew => [ '2041-03-01', weeks => 26 ],
    },
    {   label => 'monthly-months', frequency => 'month', start => '2040-05-10',
        first => '2040-05-10', length => [ months => 6 ],
        added => [ [ '2040-09-10', '2040-09-10' ], [ '2040-10-10', '2040-10-10' ],
            [ '2040-11-10', '2040-11-10' ] ],
        renew => [ '2040-11-10', months => 12 ],
    },
    {   label => 'twice-a-month', frequency => 'twice_a_month', start => '2040-01-01',
        first => '2040-01-01', length => [ issues => 24 ],
        added => [ [ '2040-12-01', '2040-12-01' ], [ '2040-12-16', '2040-12-16' ],
            [ '2041-01-01', '2041-01-01' ] ],
        renew => [ '2041-01-01', issues => 12 ],
    },
    {   label => 'ten-days', frequency => 'ten_days', start => '2040-01-01',
        first => '2040-01-01', length => [ issues => 9 ],
        added => [ [ '2040-03-11', '2040-03-11' ], [ '2040-03-21', '2040-03-21' ],
            [ '2040-03-31', '2040-03-31' ] ],
        renew => [ '2040-04-01', issues => 3 ],
    },
    {   label => 'month-end', frequency => 'monthly', start => '2040-01-31',
        first => '2040-01-31', length => [ months => 1 ],
        added => [ [ '2040-02-29', '2040-02-29' ] ],
        renew => [ '2040-02-29', issues => 3 ],
    },
    {   label => 'irregular', frequency => 'irregular', start => '2040-01-01',
        first => '2040-01-01', length => [ issues => 4 ], end => '2040-12-31',
        added => [ [ '2040-01-01', '2040-01-01' ], [ '2040-02-01', '2040-02-01' ],
            [ '2040-03-01', '2040-03-01' ], [ '2040-04-01', '2040-04-01' ],
            [ '2040-05-01', '2040-05-01' ] ],
        # Koha keeps an irregular subscription's end date; the new start stays before it.
        renew => [ '2040-06-01', issues => 4 ],
    },
    {   label => 'past', frequency => 'monthly', start => '2000-01-01',
        first => '2000-01-15', length => [ issues => 12 ],
        added => [ [ '2000-12-15', '2000-12-15' ], [ '2001-01-15', '2001-01-15' ] ],
        renew => [ '2001-01-01', months => 12 ],
    },
);
my %closing = ( label => 'closing', frequency => 'monthly', start => '2040-01-01',
    first => '2040-01-15', length => [ issues => 12 ] );

my %length_column = ( issues => 'numberlength', weeks => 'weeklength', months => 'monthlength' );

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
            opacdisplaycount reneweddate)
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
);

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(subscription_frequencies subscription_numberpatterns subscription serial
    biblio biblioitems biblio_metadata items action_logs zebraqueue background_jobs
    suggestions);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;

# One line, tabs and line breaks never inside a value.
sub line { say join "\t", map { my $v = $_ // ''; $v =~ s/[\t\n\r]/ /g; $v } @_ }

# The rows of `$table` that `$where` picks, as the SQL the switch reads, one statement
# per line.
sub dump_table {
    my ( $table, $where ) = @_;
    my @names = @{ $columns{$table} };
    line( 'sql', "CREATE TABLE `$table` (" . join( ', ', map {"`$_` text"} @names ) . ');' );
    my $rows = $dbh->selectall_arrayref(
        'SELECT ' . join( ',', @names ) . " FROM $table WHERE $where ORDER BY 1" );
    return unless @$rows;
    line( 'sql',
        "INSERT INTO `$table` VALUES "
            . join( ',', map { '(' . join( ',', map { $dbh->quote($_) } @$_ ) . ')' } @$rows )
            . ';' );
}

# The three answers for subscription `$id`.
sub answers {
    my ( $label, $stage, $id ) = @_;
    line( 'answers', $label, $stage, abouttoexpire($id) ? 1 : 0,
        HasSubscriptionExpired($id), HasSubscriptionStrictlyExpired($id) );
}

sub ends {
    my ($id) = @_;
    return $dbh->selectrow_array(
        'SELECT startdate, enddate, reneweddate FROM subscription WHERE subscriptionid = ?',
        undef, $id );
}

sub states {
    my ( $stage, $id ) = @_;
    my $rows = $dbh->selectall_arrayref(
        'SELECT serialseq, status FROM serial WHERE subscriptionid = ? ORDER BY serialid',
        undef, $id );
    line( 'states', $stage, map {@$_} @$rows );
}

$schema->storage->txn_begin;
eval {
    # A suggestion a renewal adds is undone with the rest.
    line( 'adds-suggestion', C4::Context->preference('RenewSerialAddsSuggestion') // '' );
    $dbh->do('DELETE FROM subscription_numberpatterns');
    $dbh->do('DELETE FROM subscription_frequencies');
    open my $in, '<', $setup or die "$setup: $!\n";
    my $sql = join '', grep { !/^\s*--/ } <$in>;
    close $in;
    $dbh->do($_) for grep {/\S/} split /;\s*\n/, $sql;
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FIC', 'Biblioteca Ficticia')});
    my $record = MARC::Record->new;
    $record->append_fields(
        MARC::Field->new( '245', '0', '0', a => 'Revista ficticia renovada' ) );
    my ($biblionumber) = AddBiblio( $record, '', { skip_record_index => 1 } );
    $dbh->do( 'UPDATE biblio SET serial = 1 WHERE biblionumber = ?', undef, $biblionumber );
    my ($today) = $dbh->selectrow_array('SELECT CURDATE()');
    line( 'today', $today );
    line( 'biblionumber', $biblionumber );
    my %id;
    for my $scenario ( @scenarios, \%closing ) {
        my ( $unit, $count ) = @{ $scenario->{length} };
        my %arguments = (
            auser => undef, branchcode => 'FIC', status => 1, numberlength => 0,
            weeklength => 0, monthlength => 0, lastvalue1 => 1, innerloop1 => 0,
            innerloop2 => 0, innerloop3 => 0, irregularity => '', serialsadditems => 0,
            skip_serialseq => 0, manualhistory => 0, numberpattern => $number,
            locale => 'en', graceperiod => 0, biblionumber => $biblionumber,
            periodicity => $frequency{ $scenario->{frequency} },
            startdate => $scenario->{start}, firstacquidate => $scenario->{first},
            $length_column{$unit} => $count, enddate => $scenario->{end},
        );
        my $id = NewSubscription( map { $arguments{$_} } @order );
        $id{ $scenario->{label} } = $id;
        my ( $start, $end ) = ends($id);
        line( 'subscription', $scenario->{label}, $id, $scenario->{frequency}, $start,
            $scenario->{first}, $unit, $count, $end );
    }
    # The closing subscription also has an arrived issue.
    NewIssue( 'No. 0', $id{closing}, $biblionumber, 2, '2039-12-15', '2039-12-15', undef,
        undef, undef );
    my $ids = join ',', map { $dbh->quote($_) } values %id;
    dump_table( 'subscription_frequencies',    '1' );
    dump_table( 'subscription_numberpatterns', '1' );
    dump_table( $_, "subscriptionid IN ($ids)" ) for qw(subscription serial subscriptionhistory);
    for my $scenario (@scenarios) {
        my ( $label, $id ) = ( $scenario->{label}, $id{ $scenario->{label} } );
        my ($first) = $dbh->selectrow_array(
            'SELECT planneddate FROM serial WHERE subscriptionid = ? ORDER BY serialid LIMIT 1',
            undef, $id );
        line( 'issue', $label, 0, $first, $first );
        answers( $label, 0, $id );
        my $stage = 0;
        for my $added ( @{ $scenario->{added} } ) {
            $stage++;
            NewIssue( "Extra $stage", $id, $biblionumber, 2, @$added, undef, undef, undef );
            line( 'issue', $label, $stage, @$added );
            answers( $label, $stage, $id );
        }
        my ( $start, $unit, $count ) = @{ $scenario->{renew} };
        ReNewSubscription(
            {   subscriptionid => $id, user => undef, startdate => $start,
                numberlength   => 0, weeklength => 0, monthlength => 0,
                $length_column{$unit} => $count,
            }
        );
        my ( $new_start, $end, $renewed ) = ends($id);
        line( 'renewal', $label, $new_start, $unit, $count, $end, $renewed );
        answers( $label, 'renewed', $id );
    }
    states( 'open', $id{closing} );
    CloseSubscription( $id{closing} );
    states( 'closed', $id{closing} );
    ReopenSubscription( $id{closing} );
    states( 'reopened', $id{closing} );
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
