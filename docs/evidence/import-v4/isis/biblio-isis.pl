# SPDX-License-Identifier: GPL-3.0-or-later
# Prints the fields of a base as Biblio::Isis reads them, to compare with
# `oracle.py --fields`. perl -I Biblio-Isis-0.24/lib biblio-isis.pl BASE
use strict;
use warnings;
use Biblio::Isis;

my $isis = Biblio::Isis->new( isisdb => $ARGV[0] );
for my $mfn ( 1 .. $isis->count ) {
    my $record = $isis->fetch($mfn) or next;
    for my $tag ( sort { $a <=> $b } grep { /^\d+$/ && $_ > 0 } keys %$record ) {
        print "$mfn $tag ", unpack( 'H*', $_ ), "\n" for @{ $record->{$tag} };
    }
}
