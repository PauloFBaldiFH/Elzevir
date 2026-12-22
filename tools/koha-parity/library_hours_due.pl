#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records when Koha makes an hourly loan due around the opening hours of a library
# (evolution roadmap item W2-37; docs/specs/circulation/calendar.md, items 15 to 19, and
# docs/specs/circulation/due-date.md, items 5 to 7), in
# `crates/elzevir/tests/data/koha-library-hours-oracle.tsv`:
# `C4::Circulation::CalcDateDue` under every value of `ConsiderLibraryHoursInCirculation`
# and every `daysmode`, for loans that end before the closing, past it, after it, on a
# weekday without a row of hours or without one of its times, and around closed days.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written. A fictional branch with its hours and closed days (every Sunday and
# 2027-03-10), patron category, Item type and rules are inserted inside one transaction
# that is undone at the end, and the next ids are put back, so the copy keeps none of it.
# The patron is an object of the category that is never saved: no patron data. The script
# prints one tab-separated line per case. Run it on the disposable oracle only, feeding it
# to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Circulation qw( CalcDateDue );
use C4::Context;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Patron;

my $code   = 'FICTHOUR';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/library_hours_due.pl";
say "# ConsiderLibraryHoursInCirculation\tdaysmode\thours\tstart\tdue";

# Sunday has no row, and Thursday no closing time.
my @hours = (
    [ 1, '08:00:00', '18:00:00' ], [ 2, '08:00:00', '18:00:00' ], [ 3, '08:00:00', '18:00:00' ],
    [ 4, '08:00:00', undef ],      [ 5, '08:30:00', '17:45:00' ], [ 6, '09:00:00', '12:00:00' ],
);
my @starts = (
    '2027-03-01 10:00',    # Monday, ends before the closing
    '2027-03-01 15:00',    # Monday, ends as it closes
    '2027-03-01 16:30',    # Monday, past the closing
    '2027-03-01 19:00',    # Monday, after the closing
    '2027-03-03 16:30',    # Wednesday, before a day without a closing time
    '2027-03-04 16:30',    # Thursday, without a closing time
    '2027-03-05 16:30',    # Friday, before the short Saturday
    '2027-03-06 11:00',    # Saturday, before a day without hours
    '2027-03-07 10:00',    # Sunday, closed and without hours
    '2027-03-09 16:30',    # Tuesday, before a closed Wednesday
    '2027-03-10 16:30',    # a closed Wednesday with hours
);

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    $dbh->do( q{INSERT INTO library_hours (library_id, day, open_time, close_time) VALUES (?, ?, ?, ?)},
        {}, $code, "$_->[0]", $_->[1], $_->[2] )
        for @hours;
    $dbh->do(
        q{INSERT INTO repeatable_holidays (branchcode, weekday, title, description) VALUES (?, 0, 'Domingo', '')},
        {}, $code
    );
    $dbh->do(
        q{INSERT INTO special_holidays (branchcode, day, month, year, isexception, title, description)
          VALUES (?, 10, 3, 2027, 0, 'Fechado', '')}, {}, $code
    );
    my $patron = Koha::Patron->new( { categorycode => $code, branchcode => $code } );
    local $ENV{OVERRIDE_SYSPREF_ReturnBeforeExpiry} = 0;
    for my $mode (qw( Days Calendar Datedue Dayweek )) {
        for my $length ( 3, 30 ) {
            Koha::CirculationRules->set_rules(
                {
                    branchcode   => $code,
                    categorycode => $code,
                    itemtype     => $code,
                    rules        => { issuelength => $length, lengthunit => 'hours', daysmode => $mode },
                }
            );
            for my $consider (qw( ignore close open )) {
                local $ENV{OVERRIDE_SYSPREF_ConsiderLibraryHoursInCirculation} = $consider;
                for my $start (@starts) {
                    my $due = CalcDateDue( dt_from_string("$start:00"), $code, $code, $patron );
                    say join "\t", $consider, $mode, $length, $start, $due->strftime('%Y-%m-%d %H:%M');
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
