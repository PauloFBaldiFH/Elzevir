#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which subfields of the Items (`952`) Koha itself sends outside: the record as its
# Zebra index has it, which is what the Z39.50 and SRU servers send, and the record as the
# OPAC's downloads write it, through `ViewPolicy` (docs/specs/catalog/opac-visibility.md,
# item 11a; DEV-0032), in `crates/elzevir-app/tests/data/koha-public-items-oracle.tsv`.
#
# It reads three records with an Item that has a staff note and two without, and prints one
# tab-separated line per way out: `z3950_note` and `z3950`, the index for each group, and
# `opac_download`, the OPAC for all; then the codes of the subfields found, in order. Only
# codes are printed, never a value. It writes nothing and reads no patron data. Run it on
# the disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use MARC::Record;
use MARC::File::XML;
use Koha::Biblios;
use Koha::RecordProcessor;

my $dbh = C4::Context->dbh;
my $noted = "itemnotes_nonpublic IS NOT NULL AND itemnotes_nonpublic <> ''";
my %groups = (
    z3950_note => $dbh->selectcol_arrayref(
        "SELECT DISTINCT biblionumber FROM items WHERE $noted ORDER BY biblionumber LIMIT 3"),
    z3950 => $dbh->selectcol_arrayref(
        "SELECT biblionumber FROM items WHERE booksellerid <> '' GROUP BY biblionumber
         HAVING SUM($noted) = 0 ORDER BY biblionumber LIMIT 2"),
);

my %found;

sub note_codes {
    my ( $way, $record ) = @_;
    for my $item ( $record->field('952') ) {
        $found{$way}{ $_->[0] } = 1 for $item->subfields;
    }
}

for my $way ( sort keys %groups ) {
    for my $id ( @{ $groups{$way} } ) {
        my $set = C4::Context->Zconn( 'biblioserver', 0 )->search_pqf("\@attr 1=Local-number $id");
        die "record not in the index\n" unless $set->size;
        note_codes( $way, MARC::Record->new_from_xml( $set->record(0)->raw, 'UTF-8', 'MARC21' ) );

        my $biblio = Koha::Biblios->find($id);
        my $record = $biblio->metadata->record( { embed_items => 1, opac => 1 } );
        Koha::RecordProcessor->new(
            {
                filters => ['ViewPolicy'],
                options => { interface => 'opac', frameworkcode => $biblio->frameworkcode },
            }
        )->process($record);
        note_codes( 'opac_download', $record );
    }
}

say "# Koha 26.05.06, by tools/koha-parity/public_items.pl: way out, subfields of 952";
say join "\t", $_, join( '', sort keys %{ $found{$_} } ) for sort keys %found;
