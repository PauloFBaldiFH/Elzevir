#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what the Koha OPAC's advanced search finds for each query of queries.tsv over the
# fictional catalog of fictional.py (task 9.10a4).
#
#   perl tools/advanced-search-recorder/record.pl http://127.0.0.1 FIRST_BIBLIONUMBER \
#       tools/advanced-search-recorder/queries.tsv \
#       > crates/elzevir/tests/data/koha-advanced-search.tsv
#
# The fictional records are imported with bulkmarcimport.pl into an empty stretch of
# biblionumbers, FIRST to FIRST + 159, in file order. Only hits in that stretch are kept,
# as their position in the file from 1, so the output says nothing about the rest of the
# Koha catalogue. Only the public OPAC is used: no login, no patron data. Output is TSV:
# name, positions (comma-separated).
use strict;
use warnings;
use utf8;
use open qw(:std :encoding(UTF-8));
use Encode qw(encode);

sub escape { encode('UTF-8', shift) =~ s/([^A-Za-z0-9\-._~])/sprintf('%%%02X', ord $1)/ger }

my ($base, $first, $queries) = @ARGV;
die "usage: record.pl OPAC_BASE_URL FIRST_BIBLIONUMBER QUERIES_FILE\n" unless $base && $first && $queries;
$base =~ s{/*$}{};
my $last = $first + 159;

open my $in, '<:encoding(UTF-8)', $queries or die "$queries: $!\n";
for my $line (<$in>) {
    chomp $line;
    next if $line eq '' || $line =~ /^#/;
    my ($name, $koha) = split /\t/, $line;
    my %found;
    # ` | ` joins the hits of several searches (Zebra ANDs two values of one limit).
    for my $search (split / \| /, $koha) {
        my $parameters = join '&',
            map { my ($key, $value) = split /=/, $_, 2; "$key=" . escape($value // '') }
            split /&/, $search;
        my $total;
        for (my $offset = 0; !defined $total || $offset < $total; $offset += 100) {
            my $url = "$base/cgi-bin/koha/opac-search.pl?format=rss&count=100&offset=$offset&$parameters";
            my $rss = `curl -sS --fail --max-time 60 '$url'`;
            die "request failed for '$name' at offset $offset\n" if $? != 0;
            ($total) = $rss =~ m{<opensearch:totalResults>(\d+)<} or die "no total for '$name'\n";
            my @numbers = $rss =~ m{<guid>[^<]*opac-detail\.pl\?biblionumber=(\d+)}g;
            last unless @numbers;
            $found{ $_ - $first + 1 } = 1 for grep { $_ >= $first && $_ <= $last } @numbers;
            sleep 1;    # the oracle is a desktop PC; be gentle
        }
    }
    print join("\t", $name, join(',', sort { $a <=> $b } keys %found)), "\n";
}
