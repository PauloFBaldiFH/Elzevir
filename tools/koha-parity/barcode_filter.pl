#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's `C4::Circulation::barcodedecode` makes of a scanned barcode under each
# value of `itemBarcodeInputFilter` that Elzevir has (docs/specs/circulation/checkout.md, item
# 12a; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-barcode-filter-oracle.tsv`.
#
# The filter is given to the function, so no preference is read or written, and nothing is
# stored. The barcodes are invented. Run it on the disposable oracle only, feeding it to
# `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Circulation qw( barcodedecode );
use C4::Context;

C4::Context->interface('commandline');
binmode STDOUT, ':encoding(UTF-8)';
local $SIG{__WARN__} = sub { };    # Koha warns of what is not in the filter's form.

my @scanned = (
    '26002315',      ' 26002315 ',  "\t2600 2315",   '2600 23 15', 'Alpha Num 345', 'B-77',
    'T0031472',      't0031472',    'T32',           't912',       'T1234567890',   'T0',
    '0031472',       '7',           '123456789',     '892685001928', '892685001929', '695152',
    '9788535910667', '978853591066', '0',            '10',          '17',            'A12',
    '.C3nZC3nZC3nYD3b6ENnZCNnY.fHmc.C3D1Dxr2C3nZE3n7.',
    'q.C3nZC3nZC3nWDNzYDxf2CNnY.fHmc.C3DWC3nZCNjXD3nW.',
    '.C3nZC3nZC3nWCxjWE3D1C3nX.cGf2.ENr7C3v7D3T3ENj3C3zYDNnZ.',
    '.C3nZC3nZC3nYD3b6ENnZCNnY.fHmc.',
    '.C3nZC3nZC3nYD3b6ENnZCNnY.fHmcA.C3D1Dxr2C3nZE3n7.',
    '..fHmc.C3D1Dxr2C3nZE3n7.',
    '.C3nZ.fHmc.C3D1Dx.', '.C3nZ.fHmc.C3D1Dxr.', '.C3nZ.fHmc.C3D1.C3nZ.',
);
say join "\t", qw( filter scanned read );
for my $filter (qw( OFF whitespace cuecat T-prefix EAN13 )) {
    for my $scanned (@scanned) {
        my $read = barcodedecode( $scanned, $filter );
        say join "\t", $filter, map { s/\t/\\t/gr } $scanned, $read;
    }
}
