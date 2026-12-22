#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what three Koha preferences decide beside the circulation rules, for the switch
# (evolution roadmap item W3-01; docs/specs/migration/koha-cutover.md, item 7c), in
# `crates/elzevir-app/tests/data/koha-rules-by-preference-oracle.tsv`:
# - `useDaysMode` through `Koha::CirculationRules->get_effective_daysmode` and
#   `ReservesMaxPickUpDelay` through `Koha::Hold->set_waiting`, with the general rule and
#   the rule of the branch missing, blank or with a value;
# - `finesMode` through `C4::Circulation::_CalculateAndUpdateFine` (the fine posted) and
#   `_calculate_new_debar_dt` (the days of suspension), for a loan four days late.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written. A fictional branch, patron category, Item type, patron, record, Item, loan and
# hold and the rules are written inside one transaction that is undone at the end, and the
# next ids are put back, so the copy keeps none of it. The script prints one tab-separated
# line per case; `-` is a missing rule and `blank` an empty one. No patron data. Run it on
# the disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation;
use Koha::Account::Lines;
use Koha::Checkout;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Hold;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTPREF';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

# Sets or removes the rule of a scope; `blank` is an empty value.
sub rule {
    my ( $name, $scope, $value ) = @_;
    Koha::CirculationRules->search( { %$scope, rule_name => $name } )->delete;
    return if $value eq '-';
    Koha::CirculationRule->new( { %$scope, rule_name => $name, rule_value => $value eq 'blank' ? '' : $value } )->store;
}

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/rules_by_preference.pl";
say "# preference\tvalue\tgeneral_rule\tbranch_rule\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio',
            cardnumber   => $code, dateexpiry => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store;
    my $everyone = { branchcode => undef, categorycode => undef, itemtype => undef };
    my $branch   = { %$everyone, branchcode => $code };
    my $at       = { branchcode => $code, categorycode => $code, itemtype => $code };
    my @absences = ( [ '-', '-' ], [ 'blank', '-' ], [ '-', 'blank' ], [ 'V', '-' ], [ 'V', 'blank' ], [ 'blank', 'V' ] );

    for my $case (@absences) {
        my ( $general, $own ) = map { $_ eq 'V' ? 'Datedue' : $_ } @$case;
        rule( 'daysmode', $everyone, $general );
        rule( 'daysmode', $branch,   $own );
        for my $value (qw( Calendar Days Dayweek )) {
            local $ENV{OVERRIDE_SYSPREF_useDaysMode} = $value;
            say join "\t", 'useDaysMode', $value, $general, $own,
                Koha::CirculationRules->get_effective_daysmode($at);
        }
    }

    for my $case (@absences) {
        my ( $general, $own ) = map { $_ eq 'V' ? '5' : $_ } @$case;
        rule( 'holds_pickup_period', $everyone, $general );
        rule( 'holds_pickup_period', $branch,   $own );
        for my $value (qw( 7 3 )) {
            local $ENV{OVERRIDE_SYSPREF_ReservesMaxPickUpDelay}            = $value;
            local $ENV{OVERRIDE_SYSPREF_ExcludeHolidaysFromMaxPickUpDelay} = 0;
            my $hold = Koha::Hold->new(
                {
                    borrowernumber => $patron->borrowernumber, biblionumber => $biblionumber,
                    itemnumber     => $item->itemnumber, branchcode => $code, priority => 1,
                    reservedate    => '2026-12-01', waitingdate => '2026-12-01',
                }
            )->store;
            $hold->set_waiting;
            my $days = dt_from_string( $hold->get_from_storage->expirationdate )
                ->delta_days( dt_from_string('2026-12-01') )->in_units('days');
            say join "\t", 'ReservesMaxPickUpDelay', $value, $general, $own, $days;
            $hold->delete;
        }
    }

    Koha::CirculationRules->set_rules(
        {
            %$at, rules => { fine => '0.50', chargeperiod => 1, firstremind => 0, lengthunit => 'days', finedays => 2 },
        }
    );
    my $due   = dt_from_string('2026-12-07 23:59:00');
    my $back  = dt_from_string('2026-12-11 12:00:00');
    my $issue = Koha::Checkout->new(
        {
            borrowernumber => $patron->borrowernumber, itemnumber => $item->itemnumber,
            branchcode     => $code, date_due => $due, issuedate => dt_from_string('2026-12-01 10:00:00'),
        }
    )->store;
    local $ENV{OVERRIDE_SYSPREF_finesCalendar}                = 'ignoreCalendar';
    local $ENV{OVERRIDE_SYSPREF_SuspensionsCalendar}          = 'ignoreCalendar';
    local $ENV{OVERRIDE_SYSPREF_CumulativeRestrictionPeriods} = 0;
    local $ENV{OVERRIDE_SYSPREF_maxoutstanding}               = 5;
    for my $mode (qw( off test production )) {
        local $ENV{OVERRIDE_SYSPREF_finesMode} = $mode;
        C4::Circulation::_CalculateAndUpdateFine(
            { borrower => $patron->unblessed, item => $item->unblessed, issue => $issue, return_date => $back } );
        my $lines = Koha::Account::Lines->search( { borrowernumber => $patron->borrowernumber } );
        say join "\t", 'finesMode', $mode, '-', '0.50', sprintf '%.2f', $lines->count ? $lines->next->amount : 0;
        $lines->delete;
        my $until = C4::Circulation::_calculate_new_debar_dt( $patron, $item, $due, $back );
        say join "\t", 'finesMode', $mode, '-', 'finedays 2',
            $until ? $until->delta_days($back)->in_units('days') : '-';
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules issues reserves accountlines
    account_offsets action_logs);
die $failure if $failure;
