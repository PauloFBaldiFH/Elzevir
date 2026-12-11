#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records a year of receiving one fictional subscription in Koha
# (docs/specs/serials/receiving.md, item 25). It writes the fictional frequencies and
# patterns of `serials-switch-setup.sql`, a fictional branch, item type and record, and a
# monthly subscription with Koha's own `C4::Serials::NewSubscription`. Then it runs each
# step as Koha's receiving page (`serials/serials-edit.pl`) does: `ModSerialStatus` for
# a listed issue (with `skip_issues` as its count), `NewIssue` for the unexpected line,
# and for an arrived issue with copies, `AddItemFromMarc` and `AddItem2Serial` with the
# issue's number in `952$h` (the page's script copies it there) and each copy's barcode
# from `C4::Barcodes::next_value`. It prints each step with the values the page sends,
# the lists after it, every issue at the end, the Items and the `952$h` of the record
# with its Items embedded, and the tables the switch reads, before the first step and at
# the end, as SQL. Everything runs inside one transaction that is undone at the end, the
# search index and background jobs are not touched, and the next ids are put back
# exactly where they were, so the copy keeps none of it. Run it on the disposable oracle
# only, with `koha-shell library -c 'perl serials_receiving_year.pl
# serials-switch-setup.sql' > koha-receiving-year-oracle.tsv`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Barcodes;
use C4::Context;
use C4::Items qw( AddItemFromMarc );
use C4::Serials qw( AddItem2Serial ModSerialStatus NewIssue NewSubscription );
use Koha::Biblios;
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

my $monthly = 7;     # 'Monthly' in serials-switch-setup.sql
my $number  = 11;    # 'No. {X}'
my $biblio_title = 'Revista ficticia de um ano';

# Each step is one submission of the receiving page: the issue by its number (or the
# unexpected line), its new state, and what staff changed; the rest is sent as stored.
my @steps = (
    { number => 'No. 1',  status => 2, copies => 2, barcode => 'FICS0001' },
    { number => 'No. 2',  status => 3 },
    { number => 'No. 3',  status => 2, note => 'Chegou com atraso', copies => 1,
      barcode => 'FICS0010' },
    { number => 'No. 2',  status => 2 },
    { number => 'No. 4',  status => 4 },
    { number => 'No. 5',  status => 41, skip => 1 },
    { number => 'No. 7',  status => 42 },
    { number => 'No. 8',  status => 43 },
    { number => 'No. 9',  status => 44 },
    { number => 'No. 10', status => 5 },
    { add => 1, number => 'Suplemento 1', status => 2, planned => '2025-08-01',
      published => '2025-08-01', text => 'Edicao especial', copies => 1,
      barcode => 'FICS0020' },
    { number => 'No. 11', status => 2, published => '2025-11-20', text => 'Novembro' },
    { number => 'No. 10', status => 6 },
    { number => 'No. 12', status => 6 },
    { number => 'No. 4',  status => 2 },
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
            irregularity skip_serialseq closed aqbooksellerid cost aqbudgetid letter)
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
    serialitems => [qw(itemnumber serialid)],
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
    my ( $stage, $table, $where, @bind ) = @_;
    my @names = @{ $columns{$table} };
    line( 'sql', $stage,
        "CREATE TABLE `$table` (" . join( ', ', map {"`$_` text"} @names ) . ');' );
    my $rows = $dbh->selectall_arrayref(
        'SELECT ' . join( ',', @names ) . " FROM $table WHERE $where ORDER BY 1", undef,
        @bind );
    return unless @$rows;
    line( 'sql', $stage,
        "INSERT INTO `$table` VALUES "
            . join( ',', map { '(' . join( ',', map { $dbh->quote($_) } @$_ ) . ')' } @$rows )
            . ';' );
}

sub dump_all {
    my ( $stage, $id ) = @_;
    dump_table( $stage, 'subscription_frequencies',    '1' );
    dump_table( $stage, 'subscription_numberpatterns', '1' );
    dump_table( $stage, $_, 'subscriptionid = ?', $id )
        for qw(subscription serial subscriptionhistory);
    dump_table( $stage, 'serialitems',
        'serialid IN (SELECT serialid FROM serial WHERE subscriptionid = ?)', $id );
}

sub lists {
    my ($id) = @_;
    return $dbh->selectrow_array(
        'SELECT recievedlist, missinglist FROM subscriptionhistory WHERE subscriptionid = ?',
        undef, $id );
}

# The Items of an arrived issue, as the receiving page makes them.
sub add_items {
    my ( $biblionumber, $serialid, $serialseq, $copies, $barcode ) = @_;
    for my $copy ( 0 .. $copies - 1 ) {
        $barcode = C4::Barcodes->new->next_value($barcode) if $copy > 0;
        my $record = MARC::Record->new;
        $record->append_fields(
            MARC::Field->new(
                '952', ' ', ' ', a => 'FIC', b => 'FIC', y => 'FICP', h => $serialseq,
                p => $barcode
            )
        );
        my ( undef, undef, $itemnumber ) =
            AddItemFromMarc( $record, $biblionumber, { skip_record_index => 1 } );
        AddItem2Serial( $serialid, $itemnumber );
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
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FIC', 'Biblioteca Ficticia')});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICP', 'Periodico ficticio')});
    line( 'preserve-notes', C4::Context->preference('PreserveSerialNotes') );
    line( 'previous-available', C4::Context->preference('makePreviousSerialAvailable') );
    my $record = MARC::Record->new;
    $record->append_fields( MARC::Field->new( '245', '0', '0', a => $biblio_title ) );
    my ($biblionumber) = AddBiblio( $record, '', { skip_record_index => 1 } );
    $dbh->do( 'UPDATE biblio SET serial = 1 WHERE biblionumber = ?', undef, $biblionumber );
    my %arguments = (
        auser => undef, branchcode => 'FIC', status => 1, numberlength => 12,
        weeklength => 0, monthlength => 0, lastvalue1 => 1, innerloop1 => 0,
        innerloop2 => 0, innerloop3 => 0, irregularity => '', serialsadditems => 1,
        skip_serialseq => 0, manualhistory => 0, numberpattern => $number, locale => 'en',
        graceperiod => 0, biblionumber => $biblionumber, periodicity => $monthly,
        startdate => '2025-01-15', firstacquidate => '2025-01-15', itemtype => 'FICP',
    );
    my $id = NewSubscription( map { $arguments{$_} } @order );
    line( 'biblionumber', $biblionumber );
    dump_all( 'before', $id );
    my $step = 0;
    for my $wanted (@steps) {
        $step++;
        my ( $serialid, $was, @sent );
        if ( $wanted->{add} ) {
            @sent = (
                $wanted->{number},    $wanted->{planned}, $wanted->{published},
                $wanted->{text}, $wanted->{note}
            );
            $was      = 'new';
            $serialid = NewIssue(
                $wanted->{number}, $id, $biblionumber, $wanted->{status}, @sent[ 1 .. 4 ],
                undef
            );
        } else {
            my $stored = $dbh->selectrow_hashref(
                'SELECT * FROM serial WHERE subscriptionid = ? AND serialseq = ?
                 ORDER BY serialid DESC LIMIT 1', undef, $id, $wanted->{number} )
                or die "no issue $wanted->{number}\n";
            $serialid = $stored->{serialid};
            $was      = $stored->{status};
            @sent     = (
                $stored->{serialseq},
                $stored->{planneddate},
                $wanted->{published} // $stored->{publisheddate},
                $wanted->{text}      // $stored->{publisheddatetext},
                $wanted->{note}      // $stored->{notes},
            );
            ModSerialStatus( $serialid, @sent[ 0 .. 3 ], $wanted->{status}, $sent[4],
                ( $wanted->{skip} // 0 ) + 1 );
        }
        add_items( $biblionumber, $serialid, $sent[0], $wanted->{copies}, $wanted->{barcode} )
            if $wanted->{copies} && $wanted->{status} == 2;
        line( 'step', $step, $was, $wanted->{status}, @sent, $wanted->{skip} // 0,
            $wanted->{copies} // 0, $wanted->{barcode} );
        line( 'lists', $step, lists($id) );
    }
    my $issues = $dbh->selectall_arrayref(
        'SELECT serialid, serialseq, serialseq_x, serialseq_y, serialseq_z, status,
                planneddate, publisheddate, publisheddatetext, notes
         FROM serial WHERE subscriptionid = ? ORDER BY serialid', undef, $id );
    line( 'issue', @$_ ) for @$issues;
    my $items = $dbh->selectall_arrayref(
        'SELECT s.serialid, i.itemnumber, i.barcode, i.enumchron
         FROM serialitems s JOIN items i ON i.itemnumber = s.itemnumber
         WHERE s.serialid IN (SELECT serialid FROM serial WHERE subscriptionid = ?)
         ORDER BY i.itemnumber', undef, $id );
    line( 'item', @$_ ) for @$items;
    my $marc = Koha::Biblios->find($biblionumber)->metadata_record( { embed_items => 1 } );
    line( 'export', $_->subfield('p'), $_->subfield('h') ) for $marc->field('952');
    dump_all( 'after', $id );
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
