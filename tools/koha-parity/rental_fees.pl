#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha charges for a loan and for its renewal, under the rental charges of the
# item type, the rule `rentaldiscount` and the calendar, and what `IssuingInProcess` and
# `RentalFeesCheckoutConfirmation` change (docs/specs/circulation/rental-fees.md; evolution
# roadmap item W2-33), in `crates/elzevir-store/tests/data/koha-rental-fees-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so no preference is written; the search engine and the holds queue are given too,
# so no job is queued outside the transaction. Two fictional branches, a patron category, an
# item type, a patron, a record and its Items are inserted inside one transaction that is
# undone at the end, and the next ids are put back. No patron data. Run it on the disposable
# oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( AddIssue AddRenewal CanBookBeIssued GetIssuingCharges );
use C4::Context;
use Koha::Cache::Memory::Lite;
use Koha::Charges::Fees;
use Koha::Checkouts;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use Koha::Libraries;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                      = sub { return };
}

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                   = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}             = 0;
local $ENV{OVERRIDE_SYSPREF_CircControl}                    = 'ItemHomeLibrary';
local $ENV{OVERRIDE_SYSPREF_HomeOrHoldingBranch}            = 'homebranch';
local $ENV{OVERRIDE_SYSPREF_AllowReturnToBranch}            = 'anywhere';
local $ENV{OVERRIDE_SYSPREF_IndependentBranches}            = 0;
local $ENV{OVERRIDE_SYSPREF_ManualRenewalPeriodBase}        = 'date_due';
local $ENV{OVERRIDE_SYSPREF_UnseenRenewals}                 = 0;
local $ENV{OVERRIDE_SYSPREF_RenewalSendNotice}              = 0;
local $ENV{OVERRIDE_SYSPREF_AllFinesNeedOverride}           = 0;
local $ENV{OVERRIDE_SYSPREF_AllowFineOverride}              = 0;
local $ENV{OVERRIDE_SYSPREF_noissuescharge}                 = 5;
local $ENV{OVERRIDE_SYSPREF_RentalsInNoissuesCharge}        = 1;
local $ENV{OVERRIDE_SYSPREF_RentalFeesCheckoutConfirmation} = 0;
local $ENV{OVERRIDE_SYSPREF_IssuingInProcess}               = 0;
local $ENV{OVERRIDE_SYSPREF_useDaysMode}                    = 'Days';

# The branch of the Items, whose rules lend them, and the branch of the desk.
my ( $home, $desk ) = ( 'FICTRNT1', 'FICTRNT2' );
my $code   = 'FICTRNT';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/rental_fees.pl";
say "# fixed: the charge\tdiscount at the desk\tcharged";
say "# time: units\tthe daily or hourly charge\tskips closed days\tfrom\tto\tcharged";
say "# loan: units\tfixed\tdaily\thourly\tdiscount at the desk\tdiscount at the Item's branch\tat the checkout\tat the renewal";
say "# debt: owed\tnot the first of the list\tIssuingInProcess\twhat the checkout says";
say "# asked: RentalFeesCheckoutConfirmation\tfixed\tdaily\twhat the checkout asks to confirm";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ )
        for $home, $desk;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    my $rule = sub {
        my ( $branch, $name, $value ) = @_;
        $dbh->do(
            q{DELETE FROM circulation_rules
              WHERE branchcode = ? AND categorycode = ? AND itemtype = ? AND rule_name = ?}, {}, $branch, $code,
            $code, $name
        );
        $dbh->do(
            q{INSERT INTO circulation_rules (branchcode, categorycode, itemtype, rule_name, rule_value)
              VALUES (?, ?, ?, ?, ?)}, {}, $branch, $code, $code, $name, $value
        ) if defined $value;
        # Koha keeps the rules it read for the rest of the process.
        Koha::Cache::Memory::Lite->flush;
    };
    my $type = sub {
        my (%set) = @_;
        for my $column ( sort keys %set ) {
            $dbh->do( "UPDATE itemtypes SET $column = ? WHERE itemtype = ?", {}, $set{$column}, $code );
        }
        Koha::Cache::Memory::Lite->flush;
    };
    $rule->( $home, $_->[0], $_->[1] )
        for [ issuelength => 5 ], [ maxissueqty => 99 ], [ lengthunit => 'days' ], [ renewalsallowed => 5 ],
        [ renewalperiod => 3 ];
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $home, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    $patron = Koha::Patrons->find( $patron->borrowernumber );
    C4::Context->interface('intranet');
    C4::Context->set_userenv(
        $patron->borrowernumber, 'oracle', $code, 'Oracle', 'Oracle', $desk, 'Ficticia', 0, '',
        '', ''
    );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $number         = 0;
    my $new_item       = sub {
        $number++;
        my $item = Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $home, holdingbranch => $home, itype => $code,
                barcode      => "$code$number",
            }
        )->store;
        return Koha::Items->find( $item->itemnumber );
    };
    my $item = $new_item->();

    # The fixed charge and its discount, by the rule of the desk's branch.
    for my $charge (qw(0 0.05 0.25 1.25 2.00 2.25 2.35 33.33)) {
        for my $discount ( undef, qw(0 10 12.5 15 33 50 100 110) ) {
            $type->( rentalcharge => $charge );
            $rule->( $desk, 'rentaldiscount', $discount );
            my ($charged) = GetIssuingCharges( $item->itemnumber, $patron->borrowernumber );
            say join "\t", 'fixed', $charge, $discount // 'none', $charged;
        }
    }
    $type->( rentalcharge => 0 );
    $rule->( $desk, 'rentaldiscount', undef );

    # The charge by day or by hour. Sundays are closed, and so is Wednesday 2026-12-09.
    $dbh->do( q{INSERT INTO repeatable_holidays (branchcode, weekday, title, description) VALUES (?, 0, 'x', 'x')},
        {}, $home );
    $dbh->do(
        q{INSERT INTO special_holidays (branchcode, day, month, year, isexception, title, description)
          VALUES (?, 9, 12, 2026, 0, 'x', 'x')}, {}, $home
    );
    my $library = Koha::Libraries->find($home);
    my @spans   = (
        [ '2026-12-07 10:00', '2026-12-07 23:59' ], [ '2026-12-07 10:00', '2026-12-08 23:59' ],
        [ '2026-12-07 10:00', '2026-12-10 23:59' ], [ '2026-12-07 10:00', '2026-12-14 23:59' ],
        [ '2026-12-06 10:00', '2026-12-06 23:59' ], [ '2026-12-05 10:00', '2026-12-06 23:59' ],
        [ '2026-12-10 23:59', '2026-12-07 23:59' ], [ '2026-12-07 10:00', '2026-12-07 10:59' ],
        [ '2026-12-07 10:00', '2026-12-07 11:00' ], [ '2026-12-07 10:30', '2026-12-07 13:15' ],
        [ '2026-12-07 22:00', '2026-12-08 03:00' ], [ '2026-12-08 22:00', '2026-12-10 03:00' ],
        [ '2026-12-09 10:00', '2026-12-09 15:00' ],
    );
    for my $units (qw(days hours)) {
        $rule->( $home, 'lengthunit', $units );
        for my $charge (qw(0 0.30 1.25)) {
            for my $skips ( 1, 0 ) {
                next if $charge eq '0' && !$skips;
                $type->(
                    rentalcharge_daily           => $units eq 'days' ? $charge : '9',
                    rentalcharge_hourly          => $units eq 'hours' ? $charge : '9',
                    rentalcharge_daily_calendar  => $units eq 'days' ? $skips : 1 - $skips,
                    rentalcharge_hourly_calendar => $units eq 'hours' ? $skips : 1 - $skips,
                );
                for my $span (@spans) {
                    my $fees = Koha::Charges::Fees->new(
                        {
                            patron    => $patron, library => $library, item => $item,
                            from_date => dt_from_string( "$span->[0]:00", 'sql' ),
                            to_date   => dt_from_string( "$span->[1]:00", 'sql' ),
                        }
                    );
                    say join "\t", 'time', $units, $charge, $skips ? 'yes' : 'no', @$span,
                        $fees->accumulate_rentalcharge;
                }
            }
        }
    }
    $dbh->do( "DELETE FROM $_ WHERE branchcode = ?", {}, $home ) for qw(repeatable_holidays special_holidays);

    # A loan and its renewal, at a desk of another branch.
    my $lines = sub {
        my $found = $dbh->selectall_arrayref(
            q{SELECT debit_type_code, amount, branchcode FROM accountlines WHERE borrowernumber = ?
              ORDER BY accountlines_id}, {}, $patron->borrowernumber
        );
        $dbh->do( 'DELETE FROM accountlines WHERE borrowernumber = ?', {}, $patron->borrowernumber );
        return
            join( ' ', map { sprintf '%s:%s:%s', $_->[0], $_->[1], $_->[2] eq $desk ? 'desk' : 'item' } @$found )
            || '-';
    };
    for my $case (
        [ 'days', '2.00', 0,      0,      undef, undef ], [ 'days',  '2.00', 0, 0, '10',  '50' ],
        [ 'days', '2.00', 0,      0,      undef, '50' ],  [ 'days',  '2.00', 0, 0, '100', undef ],
        [ 'days', 0,      '0.30', '0.01', undef, undef ], [ 'hours', 0, '0.30', '0.01', undef, undef ],
        [ 'days', '2.00', '0.30', 0,      '50',  undef ], [ 'days',  0, 0, 0, '10', undef ],
        )
    {
        my ( $units, $fixed, $daily, $hourly, $at_desk, $at_item ) = @$case;
        $rule->( $home, 'lengthunit', $units );
        $type->(
            rentalcharge                 => $fixed, rentalcharge_daily => $daily, rentalcharge_hourly => $hourly,
            rentalcharge_daily_calendar  => 1,
            rentalcharge_hourly_calendar => 1,
        );
        $rule->( $desk, 'rentaldiscount', $at_desk );
        $rule->( $home, 'rentaldiscount', $at_item );
        my $lent = $new_item->();
        AddIssue( $patron, $lent->barcode );
        my $charged = $lines->();
        AddRenewal(
            {
                borrowernumber => $patron->borrowernumber, itemnumber => $lent->itemnumber, branch => $home,
            }
        );
        say join "\t", 'loan', $units, $fixed, $daily, $hourly, map( { $_ // 'none' } $at_desk, $at_item ), $charged,
            $lines->();
    }
    $rule->( $_, 'rentaldiscount', undef ) for $home, $desk;
    $rule->( $home, 'lengthunit', 'days' );

    # What the checkout says of a patron who owes rental fees, and of the fee itself.
    my $says = sub {
        my ( $inprocess, $key ) = @_;
        my ( $impossible, $confirm ) = CanBookBeIssued( $patron, $item->barcode, undef, $inprocess, undef, {} );
        return
              defined $impossible->{$key} ? "refuses $impossible->{$key}"
            : defined $confirm->{$key}    ? "asks $confirm->{$key}"
            :                               '-';
    };
    $type->( rentalcharge => 0, rentalcharge_daily => 0, rentalcharge_hourly => 0 );
    for my $owed (qw(5.00 6.00)) {
        $dbh->do(
            q{INSERT INTO accountlines (borrowernumber, date, amount, amountoutstanding, debit_type_code, interface)
              VALUES (?, NOW(), ?, ?, 'RENT', 'intranet')}, {}, $patron->borrowernumber, $owed, $owed
        );
        for my $preference ( 0, 1 ) {
            local $ENV{OVERRIDE_SYSPREF_IssuingInProcess} = $preference;
            say join "\t", 'debt', $owed, $_ ? 'yes' : 'no', $preference, $says->( $_, 'DEBT' ) for 0, 1;
        }
        $lines->();
    }
    for my $preference ( 0, 1 ) {
        local $ENV{OVERRIDE_SYSPREF_RentalFeesCheckoutConfirmation} = $preference;
        for my $fees ( [ 0, 0 ], [ '2.00', 0 ], [ 0, '0.30' ], [ '2.00', '0.30' ] ) {
            $type->( rentalcharge => $fees->[0], rentalcharge_daily => $fees->[1] );
            say join "\t", 'asked', $preference, @$fees, $says->( 0, 'RENTALCHARGE' );
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one. Those of the loans stay: Koha archives them under the
# same ids.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules action_logs
    accountlines account_offsets message_queue repeatable_holidays special_holidays);
die $failure if $failure;
