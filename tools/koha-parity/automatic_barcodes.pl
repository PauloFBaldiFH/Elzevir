#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's automatic barcode formats (docs/specs/catalog/automatic-barcodes.md,
# item 22, part d6):
#   - the next barcode of each `C4::Barcodes::ValueBuilder` (`incremental`, `annual`,
#     `hbyymmincr`, `EAN13`), the value the cataloguing screen's barcode plugin starts
#     from, over sets of fictional barcodes, on 2026-12-12 (the plugin's date arguments);
#   - `C4::Barcodes->new($format)->next_value($barcode)` for a set of typed barcodes, the
#     count of "Add multiple copies" and serial copies (with no branch, as both build it);
#   - the "Add multiple copies" loop of `cataloguing/additem.pl` in a format, over
#     fictional Items of the fictional branch FICB, with Koha's own `next_value`, its
#     `Koha::Items` search for a taken barcode, the home branch code put before the
#     branch format's copies after the first, and `Koha::Item` store.
# It prints, tab-separated:
#   today   the oracle's date (the formats' first barcode reads it);
#   auto    set name, format, the set's barcodes (space separated), the next barcode;
#   next    format, barcode, the next barcode (empty when Koha has none);
#   copies  scenario, format, starting barcode, copies asked, barcodes taken before;
#   copy    scenario, barcode: each Item stored, in order;
#   error   scenario, Koha's error (`no_next_barcode`).
# Everything runs inside one transaction that is undone at the end: every Item's barcode
# is emptied there so only the fictional ones count, and the next ids are put back to
# what they were, so the copy keeps none of it. Reindexing and background jobs are turned
# off in this process. Run it on the disposable oracle only, with
# `koha-shell library` and `perl automatic_barcodes.pl > koha-automatic-barcodes-oracle.tsv`.
use Modern::Perl;
use utf8;
use C4::Barcodes;
use C4::Barcodes::ValueBuilder;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use MARC::Field;
use MARC::Record;

binmode STDOUT, ':encoding(UTF-8)';

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

# The plugin's date arguments, as `barcode.pl` splits `dt_from_string()->ymd()`.
my %DAY = ( year => '2026', mon => '12', day => '12' );

# Sets of barcodes the formats count from (items 3 to 7 and the edge cases).
my @SETS = (
    [ 'none',              [] ],
    [ 'gaps',              [ '0041', '41A', 'ABC' ] ],
    [ 'widths',            [ '7', '0012', '000009' ] ],
    [ 'letters after',     [ '0041', '50A' ] ],
    [ 'letters before',    [ '0041', 'A90' ] ],
    [ 'years',             [ '2025-0099', '2026-0007' ] ],
    [ 'last year',         ['2025-0099'] ],
    [ 'year at 9999',      ['2026-9999'] ],
    [ 'year with letters', [ '2026-0007', 'X2026-0050', '2026-12A', '2026-0009-2' ] ],
    [ 'months',            [ 'CENTRO26120004', 'NORTE26110009' ] ],
    [ 'month at 9999',     [ 'NORTE26129999', 'NORTE26120001' ] ],
    [ 'month shapes',      [ '26120007', 'A-26120003', 'FIC26120002X', 'B2612001' ] ],
    [ 'ean',               [ '9780000000002', '9780000000000' ] ],
    [ 'ean invalid',       [ '9780000000002', '9780000000009' ] ],
    [ 'ean longer',        [ '97800000000020', '123' ] ],
);
my @FORMATS = qw( incremental annual hbyymmincr EAN13 );

# The typed barcodes whose next one is recorded.
my @NEXT = (
    'ABC0099',        '99',       'X-1',           'ABC',           '2026-0009', 'X2026-0009',
    '2026-0009-1',    '2026-99',  'CENTRO26120001', '26120001',     '12345',     '9780000000002',
    '9780000000000',  '9999999999994', '0000000000017', '0',
);

# Name, format, starting barcode, copies, barcodes taken before.
my @SCENARIOS = (
    [ 'branch typed',      'hbyymmincr', 'X26120001',     3, [] ],
    [ 'branch start taken', 'hbyymmincr', 'FICB26120001', 2, ['FICB26120001'] ],
    [ 'branch one taken',  'hbyymmincr', 'FICB26120010',  3, ['FICB26120011'] ],
    [ 'annual typed',      'annual',     'X2026-0009',    3, ['2026-0011'] ],
    [ 'annual no number',  'annual',     'ABC0099',       2, [] ],
    [ 'ean typed',         'EAN13',      '9780000000002', 2, [] ],
    [ 'ean invalid',       'EAN13',      '9780000000000', 2, [] ],
);

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my @counted = qw( biblio biblioitems biblio_metadata items action_logs zebraqueue background_jobs );
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    $status && defined $status->{Auto_increment} ? ( $_ => $status->{Auto_increment} ) : ()
} @counted;

say join "\t", 'today', dt_from_string()->ymd();

# Koha warns about barcodes it cannot read; the recorded answers say it.
local $SIG{__WARN__} = sub { };

for my $format (@FORMATS) {
    my $barcodes = C4::Barcodes->new($format);
    for my $barcode (@NEXT) {
        say join "\t", 'next', $format, $barcode, $barcodes->next_value($barcode) // '';
    }
}

$schema->storage->txn_begin;
eval {
    $dbh->do(q{UPDATE items SET barcode = NULL});
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICB', 'Ficticia B')});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICL', 'Livro ficticio')});
    my $marc = MARC::Record->new;
    $marc->append_fields( MARC::Field->new( '245', '0', '0', a => 'Registro ficticio' ) );
    my ($biblionumber) = AddBiblio( $marc, '' );
    my %fields = (
        biblionumber    => $biblionumber,
        homebranch      => 'FICB',
        holdingbranch   => 'FICB',
        itype           => 'FICL',
        dateaccessioned => '2026-12-12',
    );

    for my $set (@SETS) {
        my ( $name, $barcodes ) = @$set;
        $dbh->do(q{UPDATE items SET barcode = NULL});
        Koha::Item->new( { %fields, barcode => $_ } )->store for @$barcodes;
        my %builder = (
            incremental => \&C4::Barcodes::ValueBuilder::incremental::get_barcode,
            annual      => \&C4::Barcodes::ValueBuilder::annual::get_barcode,
            hbyymmincr  => \&C4::Barcodes::ValueBuilder::hbyymmincr::get_barcode,
            EAN13       => \&C4::Barcodes::ValueBuilder::EAN13::get_barcode,
        );
        for my $format (@FORMATS) {
            my ($value) = $builder{$format}->( {%DAY} );
            say join "\t", 'auto', $name, $format, join( ' ', @$barcodes ), $value // '';
        }
    }

    for my $scenario (@SCENARIOS) {
        my ( $name, $format, $start, $copies, $taken ) = @$scenario;
        $dbh->do(q{UPDATE items SET barcode = NULL});
        Koha::Item->new( { %fields, barcode => $_ } )->store for @$taken;
        say join "\t", 'copies', $name, $format, $start, $copies, join( ' ', @$taken );

        # cataloguing/additem.pl, "Add multiple copies", with the form's barcode in place
        # of the posted Item and the format in place of the `autoBarcode` preference.
        my $oldbarcode  = $start;
        my $barcodeobj  = C4::Barcodes->new($format);
        my $testbarcode = $barcodeobj ? $barcodeobj->next_value($oldbarcode) : undef;
        if ( $oldbarcode && !$testbarcode ) {
            say join "\t", 'error', $name, 'no_next_barcode';
            next;
        }
        my $barcodevalue = $oldbarcode;
        my $exist_itemnumber;
        for ( my $i = 0 ; $i < $copies ; ) {
            die "too many tries\n" if $i > 1000;
            if ($barcodevalue) {
                $barcodevalue = $barcodeobj->next_value($oldbarcode) if ( $i > 0 || $exist_itemnumber );
                if ($barcodevalue) {
                    $barcodevalue = $fields{homebranch} . $barcodevalue
                        if $format eq 'hbyymmincr' && $i > 0;
                }
                $exist_itemnumber = Koha::Items->search( { barcode => $barcodevalue } )->count;
            }
            if ( !$exist_itemnumber ) {
                my $stored = Koha::Item->new( { %fields, barcode => $barcodevalue } )->store;
                say join "\t", 'copy', $name, $stored->barcode // '';
                $i++;
            }
            $oldbarcode = $barcodevalue;
        }
    }
};
my $failed = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for sort keys %next;
die $failed if $failed;
