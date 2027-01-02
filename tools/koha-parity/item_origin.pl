#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha keeps of where an Item came from, of its address on the internet and of
# its prices, when a `952` is imported, edited and exported (docs/specs/catalog/items.md;
# cataloging study, scenarios O2 and O3), in
# `crates/elzevir-app/tests/data/koha-item-origin-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable,
# so none is written and no job is queued. A fictional branch, item type and record are
# inserted inside one transaction that is undone at the end, and the next ids are put back.
# It prints one tab-separated line per step. No patron data. Run it on the disposable oracle
# only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio GetMarcFromKohaField );
use C4::Context;
use C4::Items qw( AddItemBatchFromMarc Item2Marc );
use Koha::Database;
use Koha::Items;
use MARC::Field;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}       = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue} = 0;

my $code   = 'FICTORIG';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my $today  = $dbh->selectrow_array('SELECT curdate()');
my $show   = sub {
    my $text = join "\t", map { defined $_ && $_ ne '' ? $_ : '-' } @_;
    $text =~ s/\Q$today\E/TODAY/g;
    say $text;
};

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/item_origin.pl';
say "# step\twhat was written\tprice\treplacement price\tits date\tbooksellerid\turi";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $number = 0;
    my $import = sub {
        my (@subfields) = @_;
        my $barcode = $code . ++$number;
        my $record  = MARC::Record->new;
        $record->append_fields(
            MARC::Field->new( '245', '0', '0', a => 'Livro ficticio' ),
            MARC::Field->new( '952', ' ', ' ', a => $code, b => $code, y => $code, p => $barcode, @subfields )
        );
        my ($biblionumber) = AddBiblio( $record, '' );
        my ( $made, $errors ) = eval { AddItemBatchFromMarc( $record, $biblionumber, undef, '' ) };
        my $refused = $@;
        my $item    = Koha::Items->find( { barcode => $barcode } );
        return ( $item, $refused ? ( ref $refused || 'refused' ) : undef );
    };
    my $stored = sub {
        my ($item) = @_;
        $item = Koha::Items->find( $item->itemnumber );
        return map { $item->$_ } qw( price replacementprice replacementpricedate booksellerid uri );
    };

    for my $text ( '45,90', '45.90', 'R$ 45,90', '1.234,56', '1,234.56', '1234,56', '45,9', 'doacao' ) {
        my ( $item, $refused ) = $import->( g => $text, v => $text );
        $show->( 'prices imported', $text, $item ? $stored->($item) : ( $refused || 'no item' ) );
    }

    my $address = 'https://example.org/ficticio';
    my ($item) = $import->( e => 'Doacao de Fulana Ficticia', u => $address, v => '45.90', w => '2020-03-04', o => '869 F1' );
    $show->( 'the three imported', '$e $u $v $w', $stored->($item) );
    Koha::Items->find( $item->itemnumber )->set( { itemcallnumber => '869 F2' } )->store;
    $show->( 'the call number edited', '-', $stored->($item) );
    my $field = Item2Marc( Koha::Items->find( $item->itemnumber )->unblessed, $item->biblionumber )->field('952');
    $show->( 'exported', join( ' ', map { "\$$_=" . ( $field->subfield($_) // '' ) } qw( e u v w o ) ) );
    Koha::Items->find( $item->itemnumber )->set( { replacementprice => '50.00' } )->store;
    $show->( 'the replacement price edited', '50.00', $stored->($item) );
    my ($undated) = $import->( v => '10.00' );
    $show->( 'imported with no date', '10.00', $stored->($undated) );
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts each
# back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1") for qw(biblio biblioitems biblio_metadata items statistics action_logs);
die $failure if $failure;
