#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's batch deletion of Items (`Koha::BackgroundJob::BatchDeleteItem`, which
# calls `Koha::Item::safe_delete` for each Item) on fictional records
# (docs/specs/catalog/item-batches.md, items 23 to 25, part b1). Each scenario is one
# record with its own Items, loans, holds and transfers made by raw rows, and one job that
# lists some of them. It prints, tab-separated:
#   pref      name, value: the preferences `safe_to_delete` reads;
#   job       scenario, the barcodes as listed;
#   deleted   scenario, barcode: in the order the job deleted them;
#   refused   scenario, barcode, Koha's reason: in the order the job met them;
#   left      scenario, the barcodes the record still has, in item number order;
#   kept      scenario, how many of the listed Items `deleteditems` has.
# Everything runs inside one transaction that is undone at the end, and the next ids are
# put back to what they were, so the copy keeps none of it. Reindexing and background jobs
# are turned off in this process, so nothing leaves the transaction. Run it on the
# disposable oracle only, with
# `koha-shell library -c 'perl item_batch_delete.pl' > koha-item-batch-delete-oracle.tsv`.
use Modern::Perl;
use utf8;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use Koha::BackgroundJob::BatchDeleteItem;
use Koha::Database;
use Koha::Item;
use Koha::Items;
use MARC::Field;
use MARC::Record;

binmode STDOUT, ':encoding(UTF-8)';

{
    no warnings qw( redefine once );
    # Nothing may leave the transaction: no search index update, no queued job. The
    # indexer is made per search engine, so both engines' are turned off.
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

# Name, the record's Items (barcode, what it has), the barcodes listed in the job.
# What an Item has: `loan`, `hold` (an Item-level hold not filled), `waiting` or
# `transit` (a hold filled by it), `transfer` (an open transfer between branches),
# `other-hold` (an Item-level hold on the record's other Item, not this one). `record-hold`
# on the first Item puts a hold on the record, with no Item.
my @SCENARIOS = (
    [ 'free',              [ [ 'FICT-E01', '' ] ],                                ['FICT-E01'] ],
    [ 'on loan',           [ [ 'FICT-E02', 'loan' ] ],                            ['FICT-E02'] ],
    [ 'on loan, waiting',  [ [ 'FICT-E03', 'loan waiting' ] ],                    ['FICT-E03'] ],
    [ 'waiting',           [ [ 'FICT-E04', 'waiting' ] ],                         ['FICT-E04'] ],
    [ 'hold in transit',   [ [ 'FICT-E05', 'transit' ] ],                         ['FICT-E05'] ],
    [ 'item hold',         [ [ 'FICT-E06', 'hold' ], [ 'FICT-E07', '' ] ],        ['FICT-E06'] ],
    [ 'last item',         [ [ 'FICT-E08', 'record-hold' ] ],                     ['FICT-E08'] ],
    [ 'both, listed backwards', [ [ 'FICT-E09', 'record-hold' ], [ 'FICT-E10', '' ] ], [ 'FICT-E10', 'FICT-E09' ] ],
    [ 'one of two',        [ [ 'FICT-E11', 'record-hold' ], [ 'FICT-E12', '' ] ], ['FICT-E11'] ],
    [ 'in transfer',       [ [ 'FICT-E13', 'transfer' ] ],                        ['FICT-E13'] ],
    [ 'hold on the other', [ [ 'FICT-E14', '' ], [ 'FICT-E15', 'hold' ] ],        ['FICT-E14'] ],
    [ 'all reasons in one list',
        [ [ 'FICT-E16', 'record-hold' ], [ 'FICT-E17', 'loan' ], [ 'FICT-E18', 'hold' ], [ 'FICT-E19', '' ] ],
        [ 'FICT-E19', 'FICT-E18', 'FICT-E17', 'FICT-E16' ] ],
);

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
# The undone rows still move the counters: they are put back as they were.
my @counted = qw( biblio biblioitems biblio_metadata items borrowers issues reserves
    branchtransfers action_logs zebraqueue background_jobs );
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    # A table without a counter, or missing from this version, has nothing to put back.
    $status && defined $status->{Auto_increment} ? ( $_ => $status->{Auto_increment} ) : ()
} @counted;

for my $pref (qw( IndependentBranches RealTimeHoldsQueue )) {
    say join "\t", 'pref', $pref, C4::Context->preference($pref) // '';
}

$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICA', 'Ficticia A')});
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICB', 'Ficticia B')});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICL', 'Livro ficticio')});
    $dbh->do(q{INSERT INTO categories (categorycode, description, category_type) VALUES ('FICC', 'Ficticia', 'A')});
    $dbh->do(
        q{INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode, dateenrolled, dateexpiry)
          VALUES ('FICT-P1', 'Ficticia', 'Ana', 'FICA', 'FICC', '2026-01-31', '2027-01-31')}
    );
    my $patron = $dbh->last_insert_id( undef, undef, 'borrowers', 'borrowernumber' );
    $dbh->do(
        q{INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode, dateenrolled, dateexpiry)
          VALUES ('FICT-S1', 'Ficticio', 'Lote', 'FICA', 'FICC', '2026-01-31', '2027-01-31')}
    );
    my $staff = $dbh->last_insert_id( undef, undef, 'borrowers', 'borrowernumber' );
    # The job runs as a staff member of the Items' branch, which `not_same_branch` reads
    # when IndependentBranches is on.
    C4::Context->set_userenv( $staff, 'lote', 'FICT-S1', 'Lote', 'Ficticio', 'FICA', 'Ficticia A', 0, '' );

    for my $scenario (@SCENARIOS) {
        my ( $name, $items, $listed ) = @$scenario;
        my $record = MARC::Record->new;
        $record->append_fields( MARC::Field->new( '245', '0', '0', a => "Registro ficticio ($name)" ) );
        my ($biblionumber) = AddBiblio( $record, '' );
        my ( %made, %barcode_of );
        for my $item (@$items) {
            my $stored = Koha::Item->new(
                {
                    biblionumber    => $biblionumber,
                    barcode         => $item->[0],
                    homebranch      => 'FICA',
                    holdingbranch   => 'FICA',
                    itype           => 'FICL',
                    dateaccessioned => '2025-01-15',
                }
            )->store;
            $made{ $item->[0] } = $stored->itemnumber;
            $barcode_of{ $stored->itemnumber } = $item->[0];
        }
        my $priority = 1;
        for my $item (@$items) {
            my ( $barcode, $has ) = @$item;
            my $number = $made{$barcode};
            for my $what ( split ' ', $has ) {
                if ( $what eq 'loan' ) {
                    $dbh->do(
                        q{INSERT INTO issues (borrowernumber, itemnumber, date_due, branchcode, issuedate)
                          VALUES (?, ?, '2026-12-20 23:59:00', 'FICA', '2026-12-01 10:00:00')}, undef,
                        $patron, $number
                    );
                    $dbh->do( q{UPDATE items SET onloan = '2026-12-20' WHERE itemnumber = ?}, undef, $number );
                } elsif ( $what eq 'waiting' || $what eq 'transit' ) {
                    $dbh->do(
                        q{INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority,
                                                found, itemnumber, waitingdate, item_level_hold)
                          VALUES (?, '2026-12-01', ?, 'FICA', 0, ?, ?, ?, 0)}, undef, $patron, $biblionumber,
                        $what eq 'waiting' ? 'W' : 'T', $number, $what eq 'waiting' ? '2026-12-02' : undef
                    );
                } elsif ( $what eq 'hold' ) {
                    $dbh->do(
                        q{INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority,
                                                itemnumber, item_level_hold)
                          VALUES (?, '2026-12-01', ?, 'FICA', ?, ?, 1)}, undef, $patron, $biblionumber,
                        $priority++, $number
                    );
                } elsif ( $what eq 'record-hold' ) {
                    $dbh->do(
                        q{INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority,
                                                item_level_hold)
                          VALUES (?, '2026-12-01', ?, 'FICA', ?, 0)}, undef, $patron, $biblionumber, $priority++
                    );
                } elsif ( $what eq 'transfer' ) {
                    $dbh->do(
                        q{INSERT INTO branchtransfers (itemnumber, daterequested, datesent, frombranch, tobranch, reason)
                          VALUES (?, '2026-12-10 10:00:00', '2026-12-10 10:00:00', 'FICA', 'FICB', 'Manual')}, undef,
                        $number
                    );
                    $dbh->do( q{UPDATE items SET holdingbranch = 'FICA' WHERE itemnumber = ?}, undef, $number );
                } else {
                    die "unknown setup $what\n";
                }
            }
        }

        say join "\t", 'job', $name, join( ' ', @$listed );
        my @record_ids = map { $made{$_} } @$listed;
        # As tools/batchMod.pl enqueues it, run in this process instead of the worker.
        my $job = Koha::BackgroundJob::BatchDeleteItem->new(
            {
                status         => 'new',
                size           => scalar @record_ids,
                borrowernumber => $staff,
                type           => 'batch_item_record_deletion',
                queue          => 'default',
                data           => '{}',
            }
        )->store;
        $job->process( { record_ids => \@record_ids, delete_biblios => 0, delete_serial_issues => 0 } );
        my $data = $job->get_from_storage->decoded_data;
        say join "\t", 'deleted', $name, $barcode_of{$_} for @{ $data->{report}{deleted_itemnumbers} };
        for my $message ( @{ $data->{messages} } ) {
            die "job failed: $message->{error}\n" unless $message->{code} eq 'item_not_deleted';
            say join "\t", 'refused', $name, $barcode_of{ $message->{itemnumber} }, $message->{reason};
        }
        my @left = map { $_->barcode }
            Koha::Items->search( { biblionumber => $biblionumber }, { order_by => 'itemnumber' } )->as_list;
        say join "\t", 'left', $name, join( ' ', @left );
        my $kept = $dbh->selectrow_array(
            sprintf( 'SELECT COUNT(*) FROM deleteditems WHERE itemnumber IN (%s)', join ',', ('?') x @record_ids ),
            undef, @record_ids
        );
        say join "\t", 'kept', $name, $kept;
    }
};
my $failed = $@;
$schema->storage->txn_rollback;
# Put back even after a failure: the undone rows moved the counters all the same.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for sort keys %next;
die $failed if $failed;
