#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha's overdue notices count the days late around the days a branch is
# closed, for the group "Closed days" of the circulation choices (evolution roadmap item
# W1-8d, PR 3; docs/specs/circulation/notices.md), in
# `crates/elzevir-domain/tests/data/koha-notices-closed-days-oracle.tsv`: under both
# values of `OverdueNoticeCalendar`, the two tests `misc/cronjobs/overdue_notices.pl`
# makes, whether the branch is skipped on the day it runs (`is_holiday`) and the days a
# loan is late (`Koha::Calendar::days_between`, or `delta_days` without the calendar),
# written with the same expressions, because the script itself reads every overdue loan.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written. A fictional branch with its closed days (every Sunday, 2026-12-24, 2026-12-25,
# 2026-12-31 and 2027-01-01) is inserted inside one transaction that is undone at the
# end, and the next ids are put back, so the copy keeps none of it. The script prints one
# tab-separated line per case. No patron data. Run it on the disposable oracle only,
# feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use Koha::Calendar;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );

my $code   = 'FICTNOTC';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/notices_closed_days.pl";
say "# OverdueNoticeCalendar\tdue\trun\tsends\tdays_late";

my @cases = (
    [ '2026-12-18', '2026-12-19' ],    # one day
    [ '2026-12-18', '2026-12-23' ],    # one Sunday between
    [ '2026-12-22', '2026-12-26' ],    # two closed days in a row
    [ '2026-12-23', '2026-12-28' ],    # the 24th, 25th and a Sunday
    [ '2026-12-24', '2026-12-29' ],    # due on a closed day
    [ '2026-12-26', '2026-12-27' ],    # run on a Sunday
    [ '2026-12-30', '2027-01-04' ],    # the turn of the year
    [ '2026-12-10', '2027-01-10' ],    # a long one, run on a Sunday
);

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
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
    for my $notice_calendar ( 0, 1 ) {
        local $ENV{OVERRIDE_SYSPREF_OverdueNoticeCalendar} = $notice_calendar;
        for my $case (@cases) {
            my ( $due_day, $run_day ) = @$case;
            my $date_due    = "$due_day 23:59:00";
            my $date_to_run = dt_from_string("$run_day 12:00:00");
            # The two tests of misc/cronjobs/overdue_notices.pl, as it writes them.
            my ( $calendar, $sends ) = ( undef, 1 );
            if ( C4::Context->preference('OverdueNoticeCalendar') ) {
                $calendar = Koha::Calendar->new( branchcode => $code );
                $sends    = 0 if $calendar->is_holiday($date_to_run);
            }
            my $days_between;
            if ( C4::Context->preference('OverdueNoticeCalendar') ) {
                $days_between = $calendar->days_between( dt_from_string($date_due), $date_to_run );
            } else {
                $days_between = $date_to_run->delta_days( dt_from_string($date_due) );
            }
            say join "\t", $notice_calendar, $due_day, $run_day, $sends, $days_between->in_units('days');
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1") for qw(repeatable_holidays special_holidays);
die $failure if $failure;
