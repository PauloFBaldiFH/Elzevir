#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's batch deletion of Items with "Delete bibliographic records if no items
# remain" (`Koha::BackgroundJob::BatchDeleteItem` with `delete_biblios`, which runs
# `C4::Biblio::DelBiblio` for each record its deleted Items leave empty) on fictional
# records (docs/specs/catalog/item-batches.md, items 31 and 32, part b2). Each scenario
# makes its records, with their Items, loans, an ended hold, a subscription or a host
# link, and runs one job over some of the Items. It prints, tab-separated:
#   pref      name, value: the preferences the job reads;
#   job       scenario, the barcodes as listed, whether it deletes records (1 or 0);
#   deleted   scenario, barcode: in the order the job deleted them;
#   refused   scenario, barcode, Koha's reason: in the order the job met them;
#   record    scenario, title, `deleted` or `kept`: each record, in record number order;
#   gone      scenario, title: the records the job deleted, in the order it deleted them;
#   metadata  scenario, title, the 245$a kept in `deletedbiblio_metadata`;
#   ended     scenario, title, whether its ended hold lost its record (1 or 0), whether it
#             names the deleted record (1 or 0).
# Everything runs inside one transaction that is undone at the end, and the next ids are
# put back to what they were, so the copy keeps none of it. Reindexing and background jobs
# are turned off in this process, so nothing leaves the transaction. Run it on the
# disposable oracle only, with `koha-shell library -c 'perl item_batch_delete_records.pl'
# > koha-item-batch-delete-records-oracle.tsv`.
use Modern::Perl;
use utf8;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use Koha::BackgroundJob::BatchDeleteItem;
use Koha::Biblio::Metadatas;
use Koha::Database;
use Koha::Item;
use MARC::Field;
use MARC::Record;
use MARC::File::XML;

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

# Name, whether the job deletes records, the records (title suffix, what the record has,
# its Items as [barcode, what it has]), the barcodes listed. What a record has:
# `ended-hold` (a hold that ended, in `old_reserves`), `subscription`, `host` (the next
# record of the scenario is its part, by `773$w`). What an Item has: `loan`.
my @SCENARIOS = (
    [ 'free record', 1, [ [ '', 'ended-hold', [ [ 'FICT-R01', '' ] ] ] ], ['FICT-R01'] ],
    [ 'one of two listed', 1, [ [ '', '', [ [ 'FICT-R02', '' ], [ 'FICT-R03', '' ] ] ] ], ['FICT-R02'] ],
    [ 'both listed', 1, [ [ '', '', [ [ 'FICT-R04', '' ], [ 'FICT-R05', '' ] ] ] ], [ 'FICT-R05', 'FICT-R04' ] ],
    [ 'one refused', 1, [ [ '', '', [ [ 'FICT-R06', 'loan' ], [ 'FICT-R07', '' ] ] ] ], [ 'FICT-R06', 'FICT-R07' ] ],
    [ 'two records, listed backwards', 1,
        [ [ ' X', '', [ [ 'FICT-R08', '' ] ] ], [ ' Y', '', [ [ 'FICT-R09', '' ] ] ] ], [ 'FICT-R09', 'FICT-R08' ] ],
    [ 'with a subscription', 1, [ [ '', 'subscription', [ [ 'FICT-R10', '' ] ] ] ], ['FICT-R10'] ],
    [ 'host of a part', 1,
        [ [ ' host', 'host', [ [ 'FICT-R11', '' ] ] ], [ ' part', '', [ [ 'FICT-R12', '' ] ] ] ], ['FICT-R11'] ],
    [ 'not asked', 0, [ [ '', '', [ [ 'FICT-R13', '' ] ] ] ], ['FICT-R13'] ],
);

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
# The undone rows still move the counters: they are put back as they were.
my @counted = qw( biblio biblioitems biblio_metadata deletedbiblio_metadata items borrowers
    issues reserves old_reserves subscription action_logs zebraqueue background_jobs );
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    # A table without a counter, or missing from this version, has nothing to put back.
    $status && defined $status->{Auto_increment} ? ( $_ => $status->{Auto_increment} ) : ()
} @counted;

for my $pref (qw( IndependentBranches RealTimeHoldsQueue CataloguingLog )) {
    say join "\t", 'pref', $pref, C4::Context->preference($pref) // '';
}

$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICA', 'Ficticia A')});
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
    C4::Context->set_userenv( $staff, 'lote', 'FICT-S1', 'Lote', 'Ficticio', 'FICA', 'Ficticia A', 0, '' );
    # An ended hold keeps its own number, above every hold's.
    my ($ended_id) = $dbh->selectrow_array(
        q{SELECT GREATEST(COALESCE((SELECT MAX(reserve_id) FROM old_reserves), 0),
                          COALESCE((SELECT MAX(reserve_id) FROM reserves), 0)) + 1}
    );

    for my $scenario (@SCENARIOS) {
        my ( $name, $delete_biblios, $records, $listed ) = @$scenario;
        my ( %made, %barcode_of, %title_of, @biblios, %ended_of );
        my $host_number;
        for my $record (@$records) {
            my ( $suffix, $has, $items ) = @$record;
            my $title = "Registro ficticio ($name)$suffix";
            my $marc  = MARC::Record->new;
            $marc->append_fields( MARC::Field->new( '245', '0', '0', a => $title ) );
            # The part names its host by the host's control number, as the switch reads it.
            $marc->append_fields( MARC::Field->new( '773', '0', ' ', w => $host_number, t => 'Hospedeiro' ) )
                if defined $host_number;
            my ($biblionumber) = AddBiblio( $marc, '' );
            push @biblios, $biblionumber;
            $title_of{$biblionumber} = $title;
            $host_number = $has eq 'host' ? $biblionumber : undef;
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
                next unless $item->[1] eq 'loan';
                $dbh->do(
                    q{INSERT INTO issues (borrowernumber, itemnumber, date_due, branchcode, issuedate)
                      VALUES (?, ?, '2026-12-20 23:59:00', 'FICA', '2026-12-01 10:00:00')}, undef,
                    $patron, $stored->itemnumber
                );
                $dbh->do( q{UPDATE items SET onloan = '2026-12-20' WHERE itemnumber = ?}, undef, $stored->itemnumber );
            }
            if ( $has eq 'ended-hold' ) {
                $dbh->do(
                    q{INSERT INTO old_reserves (reserve_id, borrowernumber, reservedate, biblionumber, branchcode,
                                                priority, found, itemnumber, cancellationdate)
                      VALUES (?, ?, '2026-11-01', ?, 'FICA', 0, 'F', ?, NULL)}, undef, $ended_id, $patron,
                    $biblionumber, $made{ $items->[0][0] }
                );
                $ended_of{$biblionumber} = $ended_id++;
            } elsif ( $has eq 'subscription' ) {
                $dbh->do(
                    q{INSERT INTO subscription (biblionumber, branchcode, startdate, status)
                      VALUES (?, 'FICA', '2026-01-15', '1')}, undef, $biblionumber
                );
            }
        }

        say join "\t", 'job', $name, join( ' ', @$listed ), $delete_biblios;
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
        $job->process(
            { record_ids => \@record_ids, delete_biblios => $delete_biblios, delete_serial_issues => 0 } );
        my $data = $job->get_from_storage->decoded_data;
        say join "\t", 'deleted', $name, $barcode_of{$_} for @{ $data->{report}{deleted_itemnumbers} };
        for my $message ( @{ $data->{messages} } ) {
            die "job failed: $message->{error}\n" unless $message->{code} eq 'item_not_deleted';
            say join "\t", 'refused', $name, $barcode_of{ $message->{itemnumber} }, $message->{reason};
        }
        for my $biblionumber (@biblios) {
            my $exists = $dbh->selectrow_array( 'SELECT COUNT(*) FROM biblio WHERE biblionumber = ?', undef, $biblionumber );
            say join "\t", 'record', $name, $title_of{$biblionumber}, $exists ? 'kept' : 'deleted';
        }
        for my $biblionumber ( @{ $data->{report}{deleted_biblionumbers} } ) {
            say join "\t", 'gone', $name, $title_of{$biblionumber};
            my $xml = $dbh->selectrow_array(
                q{SELECT metadata FROM deletedbiblio_metadata WHERE biblionumber = ? AND format = 'marcxml'},
                undef, $biblionumber
            );
            my $kept = $xml ? MARC::Record->new_from_xml( $xml, 'UTF-8' )->subfield( '245', 'a' ) : '';
            say join "\t", 'metadata', $name, $title_of{$biblionumber}, $kept;
        }
        for my $biblionumber ( sort { $a <=> $b } keys %ended_of ) {
            my ( $current, $deleted ) = $dbh->selectrow_array(
                'SELECT biblionumber, deleted_biblionumber FROM old_reserves WHERE reserve_id = ?',
                undef, $ended_of{$biblionumber}
            );
            say join "\t", 'ended', $name, $title_of{$biblionumber}, defined $current ? 0 : 1,
                ( $deleted // 0 ) == $biblionumber ? 1 : 0;
        }
    }
};
my $failed = $@;
$schema->storage->txn_rollback;
# Put back even after a failure: the undone rows moved the counters all the same.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for sort keys %next;
die $failed if $failed;
