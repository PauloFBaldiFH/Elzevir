#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's label creator computes for barcodes and format strings
# (docs/specs/catalog/labels.md, item 53), with fictional values only. It reads nothing
# from the catalog and writes nothing: `_get_barcode_data` reads only the column names of
# biblio, biblioitems, items and branches, and is given an empty Item and an empty MARC
# record, so only fixed texts can print. Output is tab-separated, one line per case:
#   check     code_39|siret  data  completed        (Algorithm::CheckDigits complete)
#   code39    data  pattern                         (GD::Barcode::Code39 of "*data*")
#   ean13     data  pattern                         (GD::Barcode::EAN13, G for guard bars)
#   fields    format_string  field|field|...        (C4::Labels::Label::_get_text_fields)
#   static    field  text                           (C4::Labels::Label::_get_barcode_data)
# A pattern is GD's string of 1 (bar module) and 0 (space module). Run it on the oracle with
# `koha-shell library -c 'perl label_symbols.pl' > koha-label-symbols-oracle.tsv`.
use Modern::Perl;
use Algorithm::CheckDigits;
use C4::Labels::Label;
use GD::Barcode::Code39;
use GD::Barcode::EAN13;
use MARC::Record;

binmode STDOUT, ':encoding(UTF-8)';

# Shown as \t, \n and \\ so a field never breaks the line.
sub cell {
    my ($text) = @_;
    $text //= '';
    $text =~ s/\\/\\\\/g;
    $text =~ s/\t/\\t/g;
    $text =~ s/\n/\\n/g;
    return $text;
}

sub line { say join "\t", map { cell($_) } @_ }

# Modulo 43: every character Code 39 carries, then fictional barcodes.
my @code39 = (
    ( map { chr } ( 48 .. 57, 65 .. 90 ) ), ' ', '-', '.', '$', '/', '+', '%',
    'CODE39', '000123', 'LV-0901', 'FICT 0042', 'A.B/C+D', '$12%', '9780143007234',
);
my $mod43 = CheckDigits('code_39');
line( 'check', 'code_39', $_, $mod43->complete($_) ) for @code39;

# Modulo 10: 0 to 2,000, longer numbers, spaces, and data that is not digits.
my @mod10 = (
    ( 0 .. 2000 ),
    qw(4444 12345 55555 0000123 999 1234567 7777777 00123456 73282932000074 99999999999999),
    '44 44', ' 12', '12 ', '1 2 3 4', '', 'LV01', '12a', '-12', '1.5',
);
my $siret = CheckDigits('siret');
line( 'check', 'siret', $_, $siret->complete($_) ) for @mod10;

# Bars of Code 39, with and without check characters.
for my $data ( @code39, map { $mod43->complete($_) } qw(CODE39 000123 LV-0901) ) {
    line( 'code39', $data, GD::Barcode::Code39->new("*$data*")->barcode() );
}

# Bars of EAN-13 with a right check digit.
for my $data (qw(9780143007234 9788535914849 0000000000000 4006381333931 5901234123457)) {
    line( 'ean13', $data, GD::Barcode::EAN13->new($data)->barcode() );
}

# Format strings as layouts hold them, and Koha's fields.
my @formats = (
    'barcode',
    'title, author, isbn, issn, itemtype, barcode, itemcallnumber',
    ' title , "author, title" ,barcode',
    '"a ""b"""',
    'callnumber',
    'title,,barcode',
    q{'Sala 2', itemcallnumber},
    '"title, author',
    '"closed" after',
    '245a 100a, 952o',
);
for my $format (@formats) {
    my $fields = C4::Labels::Label::_get_text_fields($format);
    line( 'fields', $format, join '|', map { $_->{code} // '' } @$fields );
}

# Fixed texts: what follows the last quote is dropped, and a column name read first
# makes every later word a column name.
my @static =
    ( q{'Sala 2'}, q{'Sala 2' isbn}, q{'a' 'b'}, q{'Biblioteca Ficticia'}, q{245a 'x'}, q{title 'x'} );
for my $field (@static) {
    line( 'static', $field, C4::Labels::Label::_get_barcode_data( $field, {}, MARC::Record->new ) );
}
