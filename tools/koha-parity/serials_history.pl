#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the collection history and the issue views of two fictional subscriptions in
# Koha (docs/specs/serials/history-and-alerts.md, item 16). It writes the fictional
# frequencies and patterns of `serials-switch-setup.sql`, a fictional branch and record,
# and two monthly subscriptions of that record with Koha's own
# `C4::Serials::NewSubscription`: A keeps its history by itself, B by hand
# (`manualhistory`). Then it runs each step as Koha's receiving page
# (`serials/serials-edit.pl`) does: `ModSerialStatus` for a listed issue (arrived,
# late, each missing reason, not issued, deleted) and `NewIssue` for an issue added by
# hand; and as the history form (`serials/subscription-history.pl`) does:
# `ModSubscriptionHistory`. It prints each step with the values sent and the lists after
# it; at the end, each history row, `GetLatestSerials` with counts 1, 3 and 50, and
# `PrepareSerialsData` over `GetFullSubscriptionsFromBiblionumber` (years and order); and
# the tables the switch reads, before the first step, as SQL. Everything runs inside one
# transaction that is undone at the end, the search index and background jobs are not
# touched, and the next ids are put back exactly where they were, so the copy keeps none
# of it. Run it on the disposable oracle only, with `koha-shell library -c 'perl
# serials_history.pl serials-switch-setup.sql' > koha-serial-history-oracle.tsv`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Serials qw(
    GetFullSubscriptionsFromBiblionumber GetLatestSerials ModSerialStatus
    ModSubscriptionHistory NewIssue NewSubscription PrepareSerialsData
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

my $monthly      = 7;     # 'Monthly' in serials-switch-setup.sql
my $number       = 11;    # 'No. {X}'
my $biblio_title = 'Revista ficticia com historico';

# The two subscriptions: A keeps its lists by itself, B by hand.
my %subscriptions = (
    A => { start => '2025-01-15', manual => 0 },
    B => { start => '2024-06-01', manual => 1 },
);

# Each step is one submission of the receiving page (an issue by its number, or a new
# one) or of the history form, for subscription A or B. An empty date sends none. The
# expected issue always leaves with a published date, as Elzevir requires
# (docs/specs/serials/receiving.md, item 5.3); issues without a date come from a late
# issue and from an issue added by hand.
my @steps = (
    { of => 'A', number => 'No. 1', status => 2 },
    { of => 'A', number => 'No. 2', status => 3 },
    { of => 'A', number => 'No. 3', status => 41 },
    { of => 'A', number => 'No. 4', status => 42 },
    { of => 'A', number => 'No. 5', status => 43 },
    { of => 'A', number => 'No. 6', status => 44 },
    { of => 'A', number => 'No. 7', status => 5 },
    { of => 'A', number => 'No. 2', status => 2, published => '' },
    { of => 'A', add => 1, number => 'Suplemento 1', status => 2, planned => '2025-03-01',
      published => '2025-03-01' },
    { of => 'A', number => 'No. 8', status => 2, published => '2025-01-15' },
    { of => 'A', number => 'No. 6', status => 6 },
    { of => 'A', number => 'No. 7', status => 6 },
    { of => 'A', history => [ '2025-01-15', '2025-12-31', '; No. 1; No. 2', 'No. 3',
      '; Colecao na hemeroteca', 'Conferir com o fornecedor' ] },
    { of => 'A', number => 'No. 9', status => 2 },
    { of => 'B', number => 'No. 1', status => 2 },
    { of => 'B', number => 'No. 2', status => 41 },
    { of => 'B', add => 1, number => 'Indice 2024', status => 2, planned => '2024-12-20',
      published => '2024-12-20' },
    { of => 'B', add => 1, number => 'Numero especial', status => 2, planned => '',
      published => '' },
    { of => 'B', number => 'No. 1', status => 6 },
    { of => 'B', number => 'No. 3', status => 2, published => '2025-03-01' },
    { of => 'B', history => [ '2024-06-01', '', 'Vol. 1', '', '', '' ] },
    { of => 'B', number => 'No. 4', status => 43 },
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
            opacdisplaycount)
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
    biblio biblioitems biblio_metadata items action_logs zebraqueue background_jobs);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;

# One line, tabs and line breaks never inside a value.
sub line { say join "\t", map { my $v = $_ // ''; $v =~ s/[\t\n\r]/ /g; $v } @_ }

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

sub history_row {
    my ($id) = @_;
    return $dbh->selectrow_array(
        'SELECT histstartdate, histenddate, recievedlist, missinglist, opacnote, librariannote
         FROM subscriptionhistory WHERE subscriptionid = ?', undef, $id );
}

$schema->storage->txn_begin;
eval {
    $dbh->do('DELETE FROM subscription_numberpatterns');
    $dbh->do('DELETE FROM subscription_frequencies');
    open my $in, '<', $setup or die "$setup: $!\n";
    my $sql = join '', grep { !/^\s*--/ } <$in>;
    close $in;
    $dbh->do($_) for grep {/\S/} split /;\s*\n/, $sql;
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FIC', 'Biblioteca Ficticia')});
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
            skip_serialseq => 0, manualhistory => $wanted->{manual}, numberpattern => $number,
            locale => 'en', graceperiod => 0, biblionumber => $biblionumber,
            periodicity => $monthly, startdate => $wanted->{start},
            firstacquidate => $wanted->{start},
        );
        $id{$label} = NewSubscription( map { $arguments{$_} } @order );
        line( 'subscription', $label, $id{$label} );
    }
    my $ids = join ',', map { $dbh->quote($_) } values %id;
    dump_table( 'subscription_frequencies',    '1' );
    dump_table( 'subscription_numberpatterns', '1' );
    dump_table( $_, "subscriptionid IN ($ids)" ) for qw(subscription serial subscriptionhistory);
    my $step = 0;
    for my $wanted (@steps) {
        $step++;
        my $label = $wanted->{of};
        my $id    = $id{$label};
        if ( my $history = $wanted->{history} ) {
            # The form sends an empty date as none and the rest as typed.
            my @sent = @$history;
            $_ = undef for grep { $_ eq '' } @sent[ 0, 1 ];
            ModSubscriptionHistory( $id, @sent );
            line( 'history-edit', $step, $label, @$history );
        } elsif ( $wanted->{add} ) {
            my @sent = map { $wanted->{$_} } qw(number planned published);
            $_ = undef for grep { defined && $_ eq '' } @sent[ 1, 2 ];
            NewIssue( $sent[0], $id, $biblionumber, $wanted->{status}, @sent[ 1, 2 ], undef,
                undef, undef );
            line( 'step', $step, $label, 'new', $wanted->{status}, @sent );
        } else {
            my $stored = $dbh->selectrow_hashref(
                'SELECT * FROM serial WHERE subscriptionid = ? AND serialseq = ?
                 ORDER BY serialid DESC LIMIT 1', undef, $id, $wanted->{number} )
                or die "no issue $wanted->{number} of $label\n";
            my $published = $wanted->{published} // $stored->{publisheddate};
            $published = undef if defined $published && $published eq '';
            ModSerialStatus( $stored->{serialid}, $stored->{serialseq},
                $stored->{planneddate}, $published, $stored->{publisheddatetext},
                $wanted->{status}, $stored->{notes}, 1 );
            line( 'step', $step, $label, $stored->{status}, $wanted->{status},
                $stored->{serialseq}, $stored->{planneddate}, $published );
        }
        my @row = history_row($id);
        line( 'lists', $step, $label, @row[ 2, 3 ] );
    }
    for my $label ( sort keys %id ) {
        line( 'history', $label, history_row( $id{$label} ) );
        for my $count ( 1, 3, 50 ) {
            my $position = 0;
            line( 'latest', $label, $count, ++$position, $_->{serialseq}, $_->{status} )
                for @{ GetLatestSerials( $id{$label}, $count ) };
        }
    }
    my %label_of = reverse %id;
    my $years    = PrepareSerialsData( GetFullSubscriptionsFromBiblionumber($biblionumber) );
    for my $year (@$years) {
        line( 'year', $year->{year}, $label_of{ $_->{subscriptionid} }, $_->{serialseq},
            $_->{status}, $_->{planneddate}, $_->{publisheddate} )
            for @{ $year->{serials} };
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
