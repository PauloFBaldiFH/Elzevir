#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's batch modification of Item statuses and "Mark items returned" on
# fictional Items lent to a fictional patron (docs/specs/catalog/item-batches.md,
# items 15 to 18 and 39, part a2). The Items are lent by raw rows: a loan due on
# 2026-11-26 with an overdue fine of 1.00 still accruing (`UNRETURNED`), as the daily
# run leaves it two days later at 0.50 a day. Each step runs `Koha::Items::batch_update`
# as `tools/batchMod.pl` calls it, then prints, tab-separated:
#   step  name, the barcodes, the change (`column=value` joined by `;`), 1 when "Mark items
#         returned" is ticked;
#   item  step, barcode, 1 when batch_update counted it modified, itemlost, damaged, 1 when
#         it is still on loan, how many ended loans it has;
#   line  step, barcode, the debit or credit type, amount, amount outstanding, status: every
#         account line of the patron after the step, in the order they were made;
#   done  step, modified_fields, errors.
# The steps follow one another on the same Items, so a step sees what the earlier ones did.
# Everything runs inside one transaction that is undone at the end, and the next ids are
# put back to what they were, so the copy keeps none of it. Reindexing and background jobs
# are turned off in this process, so nothing leaves the transaction. Run it on the
# disposable oracle only, with
# `koha-shell library -c 'perl item_batch_status.pl' > koha-item-batch-status-oracle.tsv`.
use Modern::Perl;
use utf8;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use Koha::Account::Lines;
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

# Barcode, replacement price, whether it is lent (with its accruing overdue fine).
my @ITEMS = (
    [ 'FICT-L01', '45.00', 1 ],    # lent, then lost, lost again, found
    [ 'FICT-L02', '30.00', 0 ],    # on the shelf, lost with it
    [ 'FICT-R01', '20.00', 1 ],    # lent, returned with no field changed
    [ 'FICT-R02', '20.00', 0 ],    # on the shelf: nothing to return
    [ 'FICT-R03', '25.00', 1 ],    # lent, lost and returned at once
    [ 'FICT-R04', '25.00', 1 ],    # lent, damaged and returned
);

# Name, barcodes, change, "Mark items returned".
my @STEPS = (
    [ 'lose',                [qw( FICT-L01 FICT-L02 )], [ [ itemlost => 1 ] ], 0 ],
    [ 'lose again',          [qw( FICT-L01 FICT-L02 )], [ [ itemlost => 1 ] ], 0 ],
    [ 'another lost number', [qw( FICT-L01 FICT-L02 )], [ [ itemlost => 2 ] ], 0 ],
    [ 'find',                [qw( FICT-L01 FICT-L02 )], [ [ itemlost => 0 ] ], 0 ],
    [ 'return',              [qw( FICT-R01 FICT-R02 )], [],                     1 ],
    [ 'lose and return',     ['FICT-R03'],              [ [ itemlost => 1 ] ], 1 ],
    [ 'damage and return',   ['FICT-R04'],              [ [ damaged  => 1 ] ], 1 ],
);

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
# The undone rows still move the counters: they are put back as they were.
my @counted = qw( biblio biblioitems biblio_metadata items borrowers issues accountlines
    account_offsets circulation_rules statistics action_logs message_queue zebraqueue
    background_jobs borrower_debarments );
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    # A table without a counter, or missing from this version, has nothing to put back.
    $status && defined $status->{Auto_increment} ? ( $_ => $status->{Auto_increment} ) : ()
} @counted;
$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICA', 'Ficticia A')});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICL', 'Livro ficticio')});
    $dbh->do(q{INSERT INTO categories (categorycode, description, category_type) VALUES ('FICC', 'Ficticia', 'A')});
    $dbh->do(
        q{INSERT INTO circulation_rules (branchcode, categorycode, itemtype, rule_name, rule_value)
          VALUES (NULL, NULL, 'FICL', 'lost_item_processing_fee', '3.00')}
    );
    $dbh->do(
        q{INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode, privacy, dateenrolled, dateexpiry)
          VALUES ('FICT-P1', 'Ficticia', 'Ana', 'FICA', 'FICC', 1, '2026-01-31', '2027-01-31')}
    );
    my $patron = $dbh->last_insert_id( undef, undef, 'borrowers', 'borrowernumber' );
    $dbh->do(
        q{INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode, dateenrolled, dateexpiry)
          VALUES ('FICT-S1', 'Ficticio', 'Lote', 'FICA', 'FICC', '2026-01-31', '2027-01-31')}
    );
    my $staff = $dbh->last_insert_id( undef, undef, 'borrowers', 'borrowernumber' );
    # The batch runs as a staff member at the Items' branch, which MarkIssueReturned, the
    # charges (their manager) and the refunds of a found Item read.
    C4::Context->set_userenv( $staff, 'batch', 'FICT-S1', 'Lote', 'Ficticio', 'FICA', 'Ficticia A', 1, '' );

    my $record = MARC::Record->new;
    $record->append_fields( MARC::Field->new( '245', '0', '0', a => 'Registro ficticio (situacoes)' ) );
    my ($biblionumber) = AddBiblio( $record, '' );
    my ( %made, %barcode_of );
    for my $item (@ITEMS) {
        my ( $barcode, $price, $lent ) = @$item;
        my $stored = Koha::Item->new(
            {
                biblionumber     => $biblionumber,
                barcode          => $barcode,
                homebranch       => 'FICA',
                holdingbranch    => 'FICA',
                itype            => 'FICL',
                replacementprice => $price,
                dateaccessioned  => '2025-01-15',
            }
        )->store;
        $made{$barcode} = $stored->itemnumber;
        $barcode_of{ $stored->itemnumber } = $barcode;
        next unless $lent;
        $dbh->do(
            q{INSERT INTO issues (borrowernumber, itemnumber, date_due, branchcode, issuedate)
              VALUES (?, ?, '2026-11-26 23:59:00', 'FICA', '2026-11-19 10:00:00')}, undef, $patron,
            $stored->itemnumber
        );
        my $issue_id = $dbh->last_insert_id( undef, undef, 'issues', 'issue_id' );
        $dbh->do( q{UPDATE items SET onloan = '2026-11-26' WHERE itemnumber = ?}, undef, $stored->itemnumber );
        Koha::Account::Line->new(
            {
                borrowernumber    => $patron,
                itemnumber        => $stored->itemnumber,
                issue_id          => $issue_id,
                debit_type_code   => 'OVERDUE',
                status            => 'UNRETURNED',
                amount            => 1,
                amountoutstanding => 1,
                interface         => 'cron',
                branchcode        => 'FICA',
                date              => '2026-11-28 00:00:00',
            }
        )->store;
    }

    for my $step (@STEPS) {
        my ( $name, $barcodes, $change, $returned ) = @$step;
        say join "\t", 'step', $name, join( ' ', @$barcodes ),
            join( ';', map { "$_->[0]=$_->[1]" } @$change ), $returned;
        # tools/batchMod.pl, op `cud-action`.
        my %new_values = map { $_->[0] => $_->[1] } @$change;
        my ($report) = Koha::Items->search( { itemnumber => { -in => [ map { $made{$_} } @$barcodes ] } } )
            ->batch_update( { new_values => \%new_values, mark_items_returned => $returned } );
        my %modified = map { $_ => 1 } @{ $report->{modified_itemnumbers} };
        for my $barcode (@$barcodes) {
            my $item  = Koha::Items->find( $made{$barcode} );
            my $ended = $dbh->selectrow_array( 'SELECT COUNT(*) FROM old_issues WHERE itemnumber = ?',
                undef, $item->itemnumber );
            say join "\t", 'item', $name, $barcode, $modified{ $item->itemnumber } ? 1 : 0,
                $item->itemlost, $item->damaged, $item->checkout ? 1 : 0, $ended;
        }
        my $lines = Koha::Account::Lines->search( { borrowernumber => $patron }, { order_by => 'accountlines_id' } );
        while ( my $line = $lines->next ) {
            say join "\t", 'line', $name, $barcode_of{ $line->itemnumber // 0 } // '',
                $line->debit_type_code // $line->credit_type_code,
                sprintf( '%.2f', $line->amount ), sprintf( '%.2f', $line->amountoutstanding ),
                $line->status // '';
        }
        say join "\t", 'done', $name, $report->{modified_fields} // 0, scalar @{ $report->{errors} };
    }
};
my $failed = $@;
$schema->storage->txn_rollback;
# Put back even after a failure: the undone rows moved the counters all the same.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for sort keys %next;
die $failed if $failed;
