#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how old Koha takes a person to be on a given day, and which ages the preference
# `PatronAgeRestriction` refuses (evolution roadmap item W2-24;
# docs/specs/circulation/patrons.md, items 63 to 67), in
# `crates/elzevir/tests/data/koha-patron-age-oracle.tsv`: `Koha::Patron->get_age` around a
# birthday, for who was born on 29 February and on the day of birth. The comparison with the
# limit is the one of `members/memberentry.pl` and `opac/opac-memberentry.pl`, which keep it
# inline: `$age_restriction && $age > $age_restriction`.
#
# The day is given to this process only, in place of the clock `DateTime->now` reads. It
# builds patrons in memory, reads none and writes nothing. The script prints one
# tab-separated line per case. Run it on the disposable oracle only, feeding it to
# `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use DateTime;
use Koha::Patron;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/patron_age.pl";
say "# born\tday\tage\tlimits that refuse, among empty, 0, 12, 17 and 18";
for my $case (
    [ '2008-06-15', '2026-06-14' ], [ '2008-06-15', '2026-06-15' ], [ '2008-06-15', '2026-06-16' ],
    [ '2008-02-29', '2026-02-28' ], [ '2008-02-29', '2026-03-01' ], [ '2008-02-29', '2028-02-28' ],
    [ '2008-02-29', '2028-02-29' ], [ '2008-03-01', '2028-02-29' ], [ '2007-12-31', '2026-01-01' ],
    [ '2008-01-31', '2026-01-30' ], [ '2008-12-31', '2026-12-30' ], [ '2013-06-15', '2026-06-14' ],
    [ '2013-06-15', '2026-06-15' ], [ '2026-06-15', '2026-06-15' ], [ '1920-01-01', '2026-06-15' ],
    )
{
    my ( $born, $day ) = @$case;
    my ( $year, $month, $date ) = split /-/, $day;
    my $noon = DateTime->new(
        year      => $year, month => $month, day => $date, hour => 12,
        time_zone => C4::Context->tz
    )->epoch;
    no warnings 'redefine';
    local *DateTime::_core_time = sub { $noon };
    my $age     = Koha::Patron->new( { dateofbirth => $born } )->get_age;
    my @refused = grep { $_ && $age > $_ } ( '', 0, 12, 17, 18 );
    say join "\t", $born, $day, $age, join( ',', @refused );
}
