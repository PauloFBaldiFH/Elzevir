#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which lengths Koha takes for a card number under each form of the preference
# `CardnumberLength` (evolution roadmap item W2-24; docs/specs/circulation/patrons.md,
# items 53 and 57), in `crates/elzevir/tests/data/koha-card-length-oracle.tsv`:
# `Koha::Policy::Patrons::Cardnumber->get_valid_length` for no value, one number, two
# around a comma, with either left out, reversed or past the column, and other text.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call. It reads no patron and
# writes nothing. The script prints one tab-separated line per case. Run it on the
# disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use Koha::Policy::Patrons::Cardnumber;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/card_number_length.pl";
say "# CardnumberLength between bars\tshortest\tlongest";
local $ENV{OVERRIDE_SYSPREF_BorrowerMandatoryField} = 'surname|cardnumber';
for my $length (
    '', '0', '1', '8', '32', '33', '4,8', ',8', '4,', ',', '0,8', '4,0', '8,4', '33,40', '4,40',
    '4, 8', ' 4,8', 'x4,8y', '4,,8', '4-8', 'abc'
    )
{
    local $ENV{OVERRIDE_SYSPREF_CardnumberLength} = $length;
    say join "\t", "|$length|", Koha::Policy::Patrons::Cardnumber->get_valid_length;
}
