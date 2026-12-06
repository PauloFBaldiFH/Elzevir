#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's serial prediction (docs/specs/serials/prediction.md): the next 24 issues
# of a subscription for each of Koha's factory frequencies and a few more with several
# issues per unit, from three first issues (a mid-month day, February 29 and a month end),
# without irregular issues, with irregular issues, and with irregular issues that also
# skip their numbers (`skip_serialseq`). The numbers come from Koha's factory patterns, in
# turn. Each next issue is made as `C4::Serials::ModSerialStatus` makes it when the
# expected issue arrives: `GetNextDate` from the issue's date, then `GetNextSeq` with the
# issue's date. It also records `_delta_units` for pairs of dates.
#
# Nothing is read from or written to the database: the frequencies, patterns and
# subscriptions are hashes built here, with Koha's English factory values
# (`installer/data/mysql/en/mandatory/sample_frequencies.yml` and
# `sample_numberpatterns.yml`). Run it on the disposable oracle with
# `koha-shell library -c 'perl serials_prediction.pl' > koha-prediction-oracle.tsv`.
use Modern::Perl;
use Date::Calc qw( check_date );
use C4::Serials qw( GetNextDate GetNextSeq GetSeq );

my $issues = 24;

# unit, issues per unit, units per issue: Koha's 12 regular factory frequencies, then more
# with several issues per unit or several units per issue, from Koha's tests.
my @frequencies = (
    [ 'day', 2, 1 ], [ 'day', 1, 1 ], [ 'week', 3, 1 ], [ 'week', 1, 1 ],
    [ 'week', 1, 2 ], [ 'week', 1, 3 ], [ 'month', 1, 1 ], [ 'month', 1, 2 ],
    [ 'month', 1, 3 ], [ 'month', 1, 6 ], [ 'year', 1, 1 ], [ 'year', 1, 2 ],
    [ 'month', 2, 1 ], [ 'month', 4, 1 ], [ 'year', 9, 1 ], [ 'week', 6, 1 ],
    [ 'day', 1, 12 ], [ 'year', 2, 1 ],
);

my %patterns = (
    number => {
        numberingmethod => 'No. {X}',
        add1            => 1, every1 => 1, whenmorethan1 => 99999, setto1 => 1, numbering1 => undef,
    },
    'volume-number-issue' => {
        numberingmethod => 'Vol. {X}, Number {Y}, Issue {Z}',
        add1            => 1, every1 => 48, whenmorethan1 => 99999, setto1 => 1, numbering1 => undef,
        add2            => 1, every2 => 4,  whenmorethan2 => 12,    setto2 => 1, numbering2 => undef,
        add3            => 1, every3 => 1,  whenmorethan3 => 4,     setto3 => 1, numbering3 => undef,
    },
    'volume-number' => {
        numberingmethod => 'Vol. {X}, No. {Y}',
        add1            => 1, every1 => 12, whenmorethan1 => 99999, setto1 => 1, numbering1 => undef,
        add2            => 1, every2 => 1,  whenmorethan2 => 12,    setto2 => 1, numbering2 => undef,
    },
    seasonal => {
        numberingmethod => '{X} {Y}',
        add1            => 1, every1 => 1, whenmorethan1 => 3,     setto1 => 0, numbering1 => 'season',
        add2            => 1, every2 => 4, whenmorethan2 => 99999, setto2 => 1, numbering2 => undef,
    },
);
my @pattern_order = ( 'number', 'volume-number-issue', 'volume-number', 'seasonal' );

my @first_issues = ( '2027-01-15', '2028-02-29', '2027-01-31' );

# irregular issues and whether their numbers are skipped too
my @irregularities = ( [ '', 0 ], [ '2;3;7', 0 ], [ '2;3;7', 1 ] );

my $scenario = 0;
for my $frequency (@frequencies) {
    my ( $unit, $per_unit, $units ) = @$frequency;
    my %frequency = ( unit => $unit, issuesperunit => $per_unit, unitsperissue => $units );
    for my $first (@first_issues) {
        for my $irregularity (@irregularities) {
            my ( $irregular, $skip ) = @$irregularity;
            my $key     = $pattern_order[ $scenario++ % @pattern_order ];
            my $pattern = $patterns{$key};
            my %subscription = (
                firstacquidate     => $first,
                irregularity       => $irregular,
                skip_serialseq     => $skip,
                countissuesperunit => 1,
                locale             => 'en',
                map { ( "lastvalue$_" => $pattern->{"setto$_"} // 0, "innerloop$_" => 0 ) } 1 .. 3,
            );
            my $date = $first;
            my @line = (
                'scenario', $unit, $per_unit, $units, $first, ( $irregular || '-' ), $skip, $key,
                join '|', $date, $subscription{countissuesperunit}, GetSeq( \%subscription, $pattern )
            );
            for ( 2 .. $issues ) {
                my $next = GetNextDate( \%subscription, $date, \%frequency );
                my ( $number, @counters ) = GetNextSeq( \%subscription, $pattern, \%frequency, $date, $next );
                @subscription{qw( lastvalue1 lastvalue2 lastvalue3 innerloop1 innerloop2 innerloop3 )} = @counters;
                $date = $next;
                push @line, join '|', $date, $subscription{countissuesperunit}, $number;
            }
            say join "\t", @line;
        }
    }
}

# _delta_units for fixed pairs: month ends, leap days, both directions, and a seeded
# spread of other dates.
my @pairs = (
    [ '1972-02-22', '1972-03-22' ], [ '1972-02-29', '1973-02-28' ], [ '1972-02-29', '1973-03-01' ],
    [ '1972-01-31', '1972-02-29' ], [ '1972-01-31', '1972-03-01' ], [ '1972-03-31', '1972-04-30' ],
    [ '2027-01-31', '2027-02-28' ], [ '2027-12-31', '2028-02-29' ], [ '2028-02-29', '2032-02-29' ],
    [ '2027-03-15', '2027-01-15' ], [ '2028-03-01', '2027-02-28' ], [ '2027-05-31', '2027-04-30' ],
);
srand 20261206;
for ( 1 .. 120 ) {
    my @a = ( 2020 + int( rand 12 ), 1 + int( rand 12 ), 1 + int( rand 31 ) );
    my @b = ( 2020 + int( rand 12 ), 1 + int( rand 12 ), 1 + int( rand 31 ) );
    next unless check_date(@a) && check_date(@b);
    push @pairs, [ sprintf( '%04d-%02d-%02d', @a ), sprintf( '%04d-%02d-%02d', @b ) ];
}
for my $pair (@pairs) {
    my @from = split /-/, $pair->[0];
    my @to   = split /-/, $pair->[1];
    say join "\t", 'delta', @$pair, map { C4::Serials::_delta_units( \@from, \@to, $_ ) } qw( day week month year );
}
