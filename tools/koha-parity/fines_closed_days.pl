#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha counts an overdue fine around the days a branch is closed, for the
# group "Closed days" of the circulation choices (evolution roadmap item W1-8d, PR 1;
# docs/specs/circulation/fines.md), in
# `crates/elzevir-domain/tests/data/koha-fines-closed-days-oracle.tsv`:
# `C4::Overdues::CalcFine` under both values of `finesCalendar` and of
# `FinesIncludeGracePeriod`, and the test by which `misc/cronjobs/fines.pl` charges a fine
# on the day it runs (`!$is_holiday || ChargeFinesOnClosedDays`), with the holiday read
# from `Koha::Calendar`, under both values of `ChargeFinesOnClosedDays`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written. `fines.pl` itself is not run: it reads every overdue loan of the library. A
# fictional branch with its closed days (every Sunday, 2026-12-24, 2026-12-25,
# 2026-12-31 and 2027-01-01), patron category, Item type and fine rule (1.00 a day, two
# days of grace, charged at the end of each day) are inserted inside one transaction that
# is undone at the end, and the next ids are put back, so the copy keeps none of it. The
# script prints one tab-separated line per case. No patron data. Run it on the
# disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Overdues qw( CalcFine );
use Koha::Calendar;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );

my $code   = 'FICTFINE';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/fines_closed_days.pl";
say "# finesCalendar\tFinesIncludeGracePeriod\tChargeFinesOnClosedDays\tdue\tend\tamount\tunits_minus_grace\tcharges_on_end";

my @cases = (
    [ '2026-12-18', '2026-12-19' ],    # inside the grace
    [ '2026-12-18', '2026-12-23' ],    # past the grace, one Sunday between
    [ '2026-12-22', '2026-12-26' ],    # two closed days in a row
    [ '2026-12-23', '2026-12-28' ],    # the 24th, 25th and a Sunday
    [ '2026-12-24', '2026-12-29' ],    # due on a closed day
    [ '2026-12-26', '2026-12-27' ],    # returned on a Sunday
    [ '2026-12-30', '2027-01-04' ],    # the turn of the year
    [ '2026-12-10', '2027-01-10' ],    # a long one
);

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    $dbh->do(
        q{INSERT INTO repeatable_holidays (branchcode, weekday, title, description) VALUES (?, 0, 'Domingo', '')},
        {}, $code
    );
    for my $day ( [ 24, 12, 2026 ], [ 25, 12, 2026 ], [ 31, 12, 2026 ], [ 1, 1, 2027 ] ) {
        $dbh->do(
            q{INSERT INTO special_holidays (branchcode, day, month, year, isexception, title, description)
              VALUES (?, ?, ?, ?, 0, 'Fechado', '')}, {}, $code, @$day
        );
    }
    Koha::CirculationRules->set_rules(
        {
            branchcode   => $code,
            categorycode => $code,
            itemtype     => $code,
            rules        => {
                fine => '1.00', chargeperiod => 1, chargeperiod_charge_at => 0, firstremind => 2,
                lengthunit => 'days', overduefinescap => undef, cap_fine_to_replacement_price => 0,
            },
        }
    );
    my $calendar = Koha::Calendar->new( branchcode => $code );
    my $item     = { itemnumber => 0, biblionumber => 0, itype => $code, itemtype => $code };
    for my $fines_calendar (qw( ignoreCalendar noFinesWhenClosed )) {
        for my $grace ( 0, 1 ) {
            for my $closed_days ( 0, 1 ) {
                local $ENV{OVERRIDE_SYSPREF_finesCalendar}           = $fines_calendar;
                local $ENV{OVERRIDE_SYSPREF_FinesIncludeGracePeriod} = $grace;
                local $ENV{OVERRIDE_SYSPREF_ChargeFinesOnClosedDays} = $closed_days;
                for my $case (@cases) {
                    my ( $due_day, $end_day ) = @$case;
                    my $due = dt_from_string("$due_day 23:59:00");
                    my $end = dt_from_string("$end_day 12:00:00");
                    my ( $amount, $units ) = CalcFine( $item, $code, $code, $due, $end );
                    # The test of misc/cronjobs/fines.pl, with its holiday read the same way.
                    my $charges = ( !$calendar->is_holiday($end)
                            || C4::Context->preference('ChargeFinesOnClosedDays') ) ? 1 : 0;
                    say join "\t", $fines_calendar, $grace, $closed_days, $due_day, $end_day,
                        sprintf( '%.2f', $amount ), $units, $charges;
                }
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1") for qw(circulation_rules repeatable_holidays special_holidays);
die $failure if $failure;
