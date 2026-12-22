#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the date Koha's book drop mode gives a check-in
# (`Koha::Checkouts::calculate_dropbox_date`), for the evolution roadmap item W2-14
# (docs/specs/circulation/check-in.md, item 23), in
# `crates/elzevir-domain/tests/data/koha-return-box-oracle.tsv`.
#
# A fictional branch closed every Sunday, on 2026-12-24 and on 2026-12-25 is inserted in
# one transaction that is undone at the end, and the next ids are put back, so the copy
# keeps none of it. Its `daysmode` rule takes each value in turn, and "today" is given to
# Koha's function in place of the clock. The script prints one tab-separated line per case:
# the mode, today, and the date Koha gives. No patron data. Run it on the disposable
# oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use Koha::Caches;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );

my $code   = 'FICTBOX';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my $today;
{
    no warnings qw( redefine once );
    *Koha::Checkouts::dt_from_string = sub { return $today->clone };
}

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/return_box.pl";
say "# daysmode\ttoday\treturn_box";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO repeatable_holidays (branchcode, weekday, title, description) VALUES (?, 0, 'Domingo', '')},
        {}, $code
    );
    for my $day ( [ 24, 12, 2026 ], [ 25, 12, 2026 ] ) {
        $dbh->do(
            q{INSERT INTO special_holidays (branchcode, day, month, year, isexception, title, description)
              VALUES (?, ?, ?, ?, 0, 'Fechado', '')}, {}, $code, @$day
        );
    }
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    for my $mode (qw( Calendar Days Datedue Dayweek )) {
        Koha::CirculationRules->set_rules(
            { branchcode => $code, categorycode => undef, itemtype => undef, rules => { daysmode => $mode } } );
        for my $day (qw( 2026-12-21 2026-12-22 2026-12-25 2026-12-26 2026-12-28 )) {
            $today = dt_from_string("$day 10:30:00");
            say join "\t", $mode, $day, Koha::Checkouts::calculate_dropbox_date()->strftime('%Y-%m-%d %H:%M');
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
Koha::Caches->get_instance->clear_from_cache("${code}_holidays");
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1") for qw(circulation_rules repeatable_holidays special_holidays);
die $failure if $failure;
