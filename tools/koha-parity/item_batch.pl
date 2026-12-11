#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's batch modification of Items on fictional records
# (docs/specs/catalog/item-batches.md, item 39, part a1). For each scenario the script
# makes fictional Items, reads a barcode list the way `tools/batchMod.pl` does (split on
# `BarcodeSeparators`, `uniq`, `barcodedecode`, one database search, then `lc` on both
# sides), builds the new values the way its form does (a value sets a column, a ticked
# "blank" sets a nullable column to NULL) and runs `Koha::Items::batch_update`. It prints,
# tab-separated:
#   marcxml   the record and its Items before any change, as Koha exports them, one line;
#   scenario  name, the list (lines joined by `|`, a tab written `\t`), the change (`column=value` or
#             `column=` for a blank, joined by `;`);
#   entry     scenario, the barcode as listed, the barcode of the Item it found or empty;
#   item      scenario, barcode, 1 when batch_update counted it modified, then the columns
#             homebranch, holdingbranch, itype, itemcallnumber, copynumber, stocknumber,
#             price, replacementprice and dateaccessioned after the change (`\N` for NULL);
#   result    scenario, modified_fields, errors.
# Everything runs inside one transaction that is undone at the end, and the next ids are
# put back to what they were, so the copy keeps none of it. Reindexing and background jobs are
# turned off in this process, so nothing leaves the transaction. Run it on the disposable
# oracle only, with
# `koha-shell library -c 'perl item_batch.pl' > koha-item-batch-oracle.tsv`.
use Modern::Perl;
use utf8;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( barcodedecode );
use C4::Context;
use Koha::Biblios;
use Koha::Database;
use Koha::Item;
use Koha::Items;
use List::MoreUtils qw( uniq );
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

my @COLUMNS = qw( homebranch holdingbranch itype itemcallnumber copynumber stocknumber
    price replacementprice dateaccessioned );

# Each Item: barcode, then the columns above that differ from the base Item.
# A date is always given: Koha dates an Item made without one today.
my %BASE = ( homebranch => 'FICA', holdingbranch => 'FICA', itype => 'FICL', dateaccessioned => '2025-01-15' );

# Name, list, change, Items.
my @scenarios = (
    [
        'set',
        "FICT-S01\nfict-s02 FICT-S03\tFICT-SZZ\nFICT-S01\nFICT-C1\n FICT-S04 ",
        [
            [ homebranch     => 'FICB' ],     [ holdingbranch => 'FICB' ],
            [ itype          => 'FICR' ],     [ itemcallnumber => '869.3 B2' ],
            [ copynumber     => '2' ],        [ stocknumber => 'T-9' ],
            [ dateaccessioned => '2026-03-01' ],
        ],
        [
            [ 'FICT-S01', itemcallnumber => '869.3 A1', copynumber => '1', stocknumber => 'T-1',
                dateaccessioned => '2025-02-01' ],
            # Already holds every new value: unchanged.
            [ 'FICT-S02', homebranch => 'FICB', holdingbranch => 'FICB', itype => 'FICR',
                itemcallnumber => '869.3 B2', copynumber => '2', stocknumber => 'T-9',
                dateaccessioned => '2026-03-01' ],
            # Stored in lower case, listed in upper case.
            ['fict-s03'],
            # Differs in one column only.
            [ 'FICT-S04', homebranch => 'FICB', holdingbranch => 'FICB', itype => 'FICR',
                itemcallnumber => '869.3 B2', copynumber => '2', stocknumber => 'T-9',
                dateaccessioned => '2026-03-02' ],
            # Listed without its cedilla: the database finds it, the `lc` map does not.
            ['FICT-Ç1'],
        ],
    ],
    [
        'clear',
        "FICT-K01 FICT-K02",
        [
            [ itemcallnumber => undef ], [ copynumber => undef ], [ stocknumber => undef ],
            [ price => undef ], [ replacementprice => undef ], [ dateaccessioned => undef ],
        ],
        [
            [ 'FICT-K01', itemcallnumber => '869.3 K1', copynumber => '3', stocknumber => 'T-3',
                price => '45.90', replacementprice => '60', dateaccessioned => '2025-02-01' ],
            # Nothing to clear: unchanged.
            [ 'FICT-K02', dateaccessioned => undef ],
        ],
    ],
    [
        'price',
        "FICT-P01 FICT-P02 FICT-P03",
        [ [ price => '45.90' ], [ replacementprice => '60.00' ] ],
        [
            # The same amounts as stored: Koha compares the text it reads back.
            [ 'FICT-P01', price => '45.90', replacementprice => '60' ],
            [ 'FICT-P02', price => '30' ],
            ['FICT-P03'],
        ],
    ],
    [
        'price written otherwise',
        "FICT-Q01 FICT-Q02",
        [ [ price => '45.9' ], [ replacementprice => '60' ] ],
        [
            # The same amounts as stored, written with fewer decimals.
            [ 'FICT-Q01', price => '45.90', replacementprice => '60' ],
            [ 'FICT-Q02', price => '45.90' ],
        ],
    ],
);

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
# The undone rows still move the counters: they are put back as they were.
my @counted = qw(biblio biblioitems biblio_metadata items action_logs zebraqueue background_jobs);
my %next    = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICA', 'Ficticia A'), ('FICB', 'Ficticia B')});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICL', 'Livro ficticio'), ('FICR', 'Referencia ficticia')});
    my %made;
    for my $scenario (@scenarios) {
        my ( $name, undef, undef, $items ) = @$scenario;
        my $record = MARC::Record->new;
        $record->append_fields( MARC::Field->new( '245', '0', '0', a => "Registro ficticio ($name)" ) );
        my ($biblionumber) = AddBiblio( $record, '' );
        for my $item (@$items) {
            my ( $barcode, %columns ) = @$item;
            my %wanted = ( %BASE, %columns );
            my $stored = Koha::Item->new( { biblionumber => $biblionumber, barcode => $barcode, %wanted } )->store;
            # Koha fills an empty date on store, so a column left empty is emptied after.
            for my $empty ( grep { !defined $wanted{$_} } keys %wanted ) {
                $dbh->do( "UPDATE items SET $empty = NULL WHERE itemnumber = ?", undef, $stored->itemnumber );
            }
            $made{$barcode} = $stored->itemnumber;
        }
        my $xml = Koha::Biblios->find($biblionumber)->metadata_record( { embed_items => 1 } )
            ->as_xml_record('MARC21');
        $xml =~ s/<\?xml[^>]*\?>//;
        $xml =~ s/>\s+</></g;
        $xml =~ s/\s*\n\s*/ /g;
        say join "\t", 'marcxml', $xml;
    }
    my $split_chars = C4::Context->preference('BarcodeSeparators');
    for my $scenario (@scenarios) {
        my ( $name, $list, $change ) = @$scenario;
        ( my $shown = join '|', split /\n/, $list ) =~ s/\t/\\t/g;
        say join "\t", 'scenario', $name, $shown,
            join ';', map { $_->[0] . '=' . ( $_->[1] // '' ) } @$change;

        # tools/batchMod.pl, op `show`, the list typed in the box.
        my @barcodes = grep /\S/, ( split /[$split_chars]/, $list );
        @barcodes = uniq @barcodes;
        @barcodes = map { barcodedecode($_) } @barcodes;
        my %itemdata = map { lc( $_->{barcode} ) => $_->{itemnumber} } @{ Koha::Items->search(
                { barcode => { -in => \@barcodes } }, { columns => [ 'itemnumber', 'barcode' ] } )->unblessed };
        my @itemnumbers = map { exists $itemdata{ lc $_ } ? $itemdata{ lc $_ } : () } @barcodes;
        for my $barcode (@barcodes) {
            my $found = $itemdata{ lc $barcode };
            say join "\t", 'entry', $name, $barcode, $found ? Koha::Items->find($found)->barcode : '';
        }

        # tools/batchMod.pl, op `cud-action`: a value sets, a blank empties a nullable column.
        my %new_values = map { $_->[0] => $_->[1] } @$change;
        my ($report) = Koha::Items->search( { itemnumber => { -in => \@itemnumbers } } )
            ->batch_update( { new_values => \%new_values } );
        my %modified = map { $_ => 1 } @{ $report->{modified_itemnumbers} };
        for my $item ( @{ $scenario->[3] } ) {
            my $stored = Koha::Items->find( $made{ $item->[0] } );
            say join "\t", 'item', $name, $stored->barcode, $modified{ $stored->itemnumber } ? 1 : 0,
                map { $stored->$_ // '\N' } @COLUMNS;
        }
        say join "\t", 'result', $name, $report->{modified_fields} // 0, scalar @{ $report->{errors} };
    }
};
my $failed = $@;
$schema->storage->txn_rollback;
die $failed if $failed;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
