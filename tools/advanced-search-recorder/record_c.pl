#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha finds for each query of queries-c.tsv over the fictional catalog of
# fictional_c.py (task 9.10c8). Run it inside `koha-shell` on the oracle, since the `items`
# queries call Koha's item search directly:
#
#   koha-shell INSTANCE -c "perl record_c.pl http://127.0.0.1 FIRST_BIBLIONUMBER queries-c.tsv" \
#       > crates/elzevir/tests/data/koha-advanced-extras.tsv
#
# The 80 fictional records are imported with bulkmarcimport.pl into an empty stretch of
# biblionumbers, FIRST to FIRST + 79, in file order. Only hits in that stretch are kept, as
# their position in the file from 1, so the output says nothing about the rest of the Koha
# catalogue. `set`, `order` and `address` queries use the public OPAC (no login); `items`
# queries call `C4::Items::SearchItems` with the filters `catalogue/itemsearch.pl` builds,
# limited to the fictional branch `FICB`. Output is TSV: name, positions (comma-separated;
# in Koha's order for `order` queries, else ascending).
use strict;
use warnings;
use utf8;
use open qw(:std :encoding(UTF-8));
use Encode qw(encode);
use C4::Items qw(SearchItems);

sub escape { encode('UTF-8', shift) =~ s/([^A-Za-z0-9\-._~])/sprintf('%%%02X', ord $1)/ger }

my ($base, $first, $queries) = @ARGV;
die "usage: record_c.pl OPAC_BASE_URL FIRST_BIBLIONUMBER QUERIES_FILE\n" unless $base && $first && $queries;
$base =~ s{/*$}{};
my $last = $first + 79;

# The positions the OPAC lists for one search, in its order.
sub opac {
    my ($name, $search) = @_;
    my $parameters = join '&',
        map { my ($key, $value) = split /=/, $_, 2; "$key=" . escape($value // '') }
        split /&/, $search;
    my $url = "$base/cgi-bin/koha/opac-search.pl?format=rss&count=100&$parameters";
    my $rss = `curl -sS --fail --max-time 60 '$url'`;
    die "request failed for '$name'\n" if $? != 0;
    my ($total) = $rss =~ m{<opensearch:totalResults>(\d+)<} or die "no total for '$name'\n";
    die "more than one page for '$name'\n" if $total > 100;
    my (@positions, %seen);
    for my $number ($rss =~ m{<guid>[^<]*opac-detail\.pl\?biblionumber=(\d+)}g) {
        next if $number < $first || $number > $last || $seen{$number}++;
        push @positions, $number - $first + 1;
    }
    sleep 1;    # the oracle is a desktop PC; be gentle
    return @positions;
}

# The positions of the records with an Item in `FICB` that has the status `field`.
sub items {
    my ($field) = @_;
    my $status = $field eq 'onloan'
        ? { field => 'onloan', operator => 'is', query => 'not null' }
        : { field => $field, query => ['1'] };
    my ($found) = SearchItems({ conjunction => 'AND',
        filters => [{ field => 'homebranch', query => ['FICB'] }, $status] });
    return map { $_->{biblionumber} - $first + 1 }
        grep { $_->{biblionumber} >= $first && $_->{biblionumber} <= $last } @$found;
}

open my $in, '<:encoding(UTF-8)', $queries or die "$queries: $!\n";
for my $line (<$in>) {
    chomp $line;
    next if $line eq '' || $line =~ /^#/;
    my ($name, $kind, $koha) = split /\t/, $line;
    my @positions;
    if ($kind eq 'order') {
        @positions = opac($name, $koha);
    } else {
        my %found;
        for my $part (split / \| /, $koha) {
            $found{$_} = 1 for $kind eq 'items' ? items($part) : opac($name, $part);
        }
        @positions = sort { $a <=> $b } keys %found;
    }
    print join("\t", $name, join(',', @positions)), "\n";
}
