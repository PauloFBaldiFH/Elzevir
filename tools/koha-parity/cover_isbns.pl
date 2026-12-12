#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Copy check of covers (docs/specs/catalog/covers.md, section 4): prints, for every record
# of a Koha database, the ISBN Koha's OPAC sends to the cover sources, one
# `biblionumber<TAB>isbn` line each, empty when it sends none. Read only. Run it on the
# machine that holds the copy, and keep its output there:
#
#     sudo koha-shell INSTANCE -c 'perl cover_isbns.pl' > koha-isbns.tsv
use Modern::Perl;
use C4::Context;
use C4::Koha qw( GetNormalizedISBN );
use Koha::Biblios;

my $biblios = Koha::Biblios->search( {}, { order_by => 'biblionumber' } );
while ( my $biblio = $biblios->next ) {
    my $record = $biblio->metadata->record;

    # As opac-detail.pl does: GetNormalizedISBN( undef, $record, $marcflavour ).
    my $isbn = GetNormalizedISBN( undef, $record, 'MARC21' ) // '';
    say $biblio->biblionumber, "\t", $isbn;
}
