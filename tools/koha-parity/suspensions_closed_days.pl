#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha ends a suspension for lateness around the days a branch is closed, for
# the group "Closed days" of the circulation choices (evolution roadmap item W1-8d, PR 2;
# docs/specs/circulation/suspension.md), in
# `crates/elzevir-domain/tests/data/koha-suspensions-closed-days-oracle.tsv`:
# `C4::Circulation::_calculate_new_debar_dt` under both values of `finesCalendar` (which
# counts the days late), `SuspensionsCalendar` and `CumulativeRestrictionPeriods`, for a
# patron with no suspension and for one suspended until a closed day.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written. A fictional branch with its closed days (every Sunday, 2026-12-24, 2026-12-25,
# 2026-12-31 and 2027-01-01), patron category, Item type, suspension rule (2 days for
# each day late, one day of grace), two patrons, a record and an Item are inserted inside
# one transaction that is undone at the end, and the next ids are put back, so the copy
# keeps none of it. The current suspension must still be in force when the script runs
# (Koha reads `is_debarred` against today), so run it before 2026-12-31. The script
# prints one tab-separated line per case. No patron data. Run it on the disposable oracle
# only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use Koha::Patron::Debarments qw( AddDebarment );
use MARC::Record;

my $code   = 'FICTSUSP';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/suspensions_closed_days.pl";
say "# finesCalendar\tSuspensionsCalendar\tCumulativeRestrictionPeriods\tsuspended_until\tdue\treturned\tuntil";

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
                finedays => 2, firstremind => 1, lengthunit => 'days', maxsuspensiondays => undef,
                suspension_chargeperiod => 1,
            },
        }
    );
    my %patron;
    for my $suspended ( '', '2026-12-31' ) {
        my $patron = Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio',
                cardnumber   => $code . ( $suspended ? 'S' : 'N' ), dateexpiry => '2099-12-31',
            }
        )->store;
        AddDebarment(
            { borrowernumber => $patron->borrowernumber, expiration => $suspended, type => 'SUSPENSION' } )
            if $suspended;
        $patron{$suspended} = $patron;
    }
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store;
    local $ENV{OVERRIDE_SYSPREF_CircControl}         = 'ItemHomeLibrary';
    local $ENV{OVERRIDE_SYSPREF_HomeOrHoldingBranch} = 'homebranch';
    for my $fines_calendar (qw( ignoreCalendar noFinesWhenClosed )) {
        for my $suspensions_calendar (qw( ignoreCalendar noSuspensionsWhenClosed )) {
            for my $cumulative ( 0, 1 ) {
                local $ENV{OVERRIDE_SYSPREF_finesCalendar}                = $fines_calendar;
                local $ENV{OVERRIDE_SYSPREF_SuspensionsCalendar}          = $suspensions_calendar;
                local $ENV{OVERRIDE_SYSPREF_CumulativeRestrictionPeriods} = $cumulative;
                for my $suspended ( '', '2026-12-31' ) {
                    my $patron = $patron{$suspended}->get_from_storage;
                    for my $case (@cases) {
                        my ( $due_day, $returned_day ) = @$case;
                        my $due      = dt_from_string("$due_day 23:59:00");
                        my $returned = dt_from_string("$returned_day 12:00:00");
                        my $until = C4::Circulation::_calculate_new_debar_dt( $patron, $item, $due, $returned );
                        say join "\t", $fines_calendar, $suspensions_calendar, $cumulative,
                            $suspended || '-', $due_day, $returned_day, $until ? $until->ymd : '-';
                    }
                }
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers borrower_debarments biblio biblioitems biblio_metadata items circulation_rules
    repeatable_holidays special_holidays action_logs);
die $failure if $failure;
