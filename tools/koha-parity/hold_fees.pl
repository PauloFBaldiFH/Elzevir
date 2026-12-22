#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha charges for a hold when it is placed and when it is collected, under
# `HoldFeeMode`, `TitleHoldFeeStrategy` and the rule `hold_fee`, and what it charges when a
# waiting hold expires, under `expire_reserves_charge` and
# `ExpireReservesMaxPickUpDelayCharge` (docs/specs/circulation/hold-fees.md; evolution roadmap
# item W2-33), in `crates/elzevir-store/tests/data/koha-hold-fees-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so no preference is written; the search engine and the holds queue are given too,
# so no job is queued outside the transaction. A fictional branch, a patron category, three
# item types, two patrons, a record and four Items are inserted inside one transaction that is
# undone at the end, and the next ids are put back. The script prints one tab-separated line
# per case, with the amounts charged. No patron data. Run it on the disposable oracle only,
# feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Reserves qw( AddReserve );
use Koha::Cache::Memory::Lite;
use Koha::Database;
use Koha::Holds;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                   = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}             = 0;
local $ENV{OVERRIDE_SYSPREF_ReservesControlBranch}          = 'PatronLibrary';
local $ENV{OVERRIDE_SYSPREF_ReservesNeedReturns}            = 1;
local $ENV{OVERRIDE_SYSPREF_emailLibrarianWhenHoldIsPlaced} = 0;
local $ENV{OVERRIDE_SYSPREF_AllowHoldsOnDamagedItems}       = 1;

my $code   = 'FICTBLCK';
my @types  = ( 'FICTFEE1', 'FICTFEE3', 'FICTFREE' );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/hold_fees.pl";
say "# placed: mode\tof Items that differ\thold on\tItems\tother holds\tper record\tin all\tat the hold\tat the checkout";
say "# expired: the rule\tthe preference\tcharged";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $_ ) for @types;
    my $rule = sub {
        my ( $type, $name, $value ) = @_;
        $dbh->do(
            q{DELETE FROM circulation_rules
              WHERE branchcode = ? AND categorycode = ? AND itemtype <=> ? AND rule_name = ?}, {}, $code, $code,
            $type, $name
        );
        $dbh->do(
            q{INSERT INTO circulation_rules (branchcode, categorycode, itemtype, rule_name, rule_value)
              VALUES (?, ?, ?, ?, ?)}, {}, $code, $code, $type, $name, $value
        ) if defined $value;
        # Koha keeps the rules it read for the rest of the process.
        Koha::Cache::Memory::Lite->flush;
    };
    $rule->( undef,     'reservesallowed', 10 );
    $rule->( $types[0], 'hold_fee',        '1.00' );
    $rule->( $types[1], 'hold_fee',        '3.00' );
    my ( $patron, $other ) = map {
        Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code$_",
                dateexpiry   => '2099-12-31',
            }
        )->store->borrowernumber
    } ( 1, 2 );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    # Two at 1.00, one at 3.00 and one with no rule.
    my $number = 0;
    my @items  = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $_,
                barcode      => $code . ++$number
            }
        )->store->itemnumber
    } ( @types[ 0, 0, 1, 2 ] );
    my ($today) = $dbh->selectrow_array('SELECT CURDATE()');
    C4::Context->interface('intranet');
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $charged = sub {
        my ($type) = @_;
        my ($sum) = $dbh->selectrow_array(
            q{SELECT SUM(amount) FROM accountlines WHERE borrowernumber = ? AND debit_type_code = ?}, {}, $patron,
            $type
        );
        return defined $sum ? sprintf( '%.2f', $sum ) : '-';
    };
    my $place = sub {
        my ( $borrower, $item ) = @_;
        return AddReserve(
            {
                branchcode       => $code,  borrowernumber => $borrower, biblionumber => $biblionumber, priority => 1,
                reservation_date => $today, itemnumber     => $item,
            }
        );
    };
    my %items = (
        'on the shelf'      => sub { },
        'one on the shelf'  => sub { $dbh->do( 'UPDATE items SET onloan = ? WHERE itemnumber IN (?, ?, ?)', {}, $today, @items[ 0 .. 2 ] ) },
        'on loan'           => sub { $dbh->do( 'UPDATE items SET onloan = ? WHERE biblionumber = ?', {}, $today, $biblionumber ) },
        'on loan, 3 is for reference' => sub {
            $dbh->do( 'UPDATE items SET onloan = ? WHERE biblionumber = ?', {}, $today, $biblionumber );
            $dbh->do( 'UPDATE items SET notforloan = 1 WHERE itemnumber = ?', {}, $items[2] );
        },
        'on loan, 3 is on order' => sub {
            $dbh->do( 'UPDATE items SET onloan = ? WHERE biblionumber = ?', {}, $today, $biblionumber );
            $dbh->do( 'UPDATE items SET notforloan = -1 WHERE itemnumber = ?', {}, $items[2] );
        },
        'on loan, 3 is lost' => sub {
            $dbh->do( 'UPDATE items SET onloan = ? WHERE biblionumber = ?', {}, $today, $biblionumber );
            $dbh->do( 'UPDATE items SET itemlost = 1 WHERE itemnumber = ?', {}, $items[2] );
        },
    );
    my %one     = ( 'the record' => undef, 'Item 1' => $items[0], 'Item 3' => $items[2], 'Item 4' => $items[3] );
    my $collect = sub {
        my ( $mode, $strategy, $on, $state, $others, $per_record, $allowed ) = @_;
        $schema->storage->svp_begin('oracle');
        local $ENV{OVERRIDE_SYSPREF_HoldFeeMode}          = $mode;
        local $ENV{OVERRIDE_SYSPREF_TitleHoldFeeStrategy} = $strategy;
        $rule->( undef, 'holds_per_record', $per_record );
        $rule->( undef, 'reservesallowed',  $allowed ) if $allowed;
        $items{$state}->();
        $place->( $other, undef ) if $others;
        my $hold   = $place->( $patron, $one{$on} );
        my $placed = $charged->('RESERVE');
        $dbh->do( 'DELETE FROM accountlines WHERE borrowernumber = ?', {}, $patron );
        Koha::Holds->find($hold)->fill( { item_id => $one{$on} // $items[0] } );
        say join "\t", 'placed', $mode, $strategy, $on, $state, $others ? 'one' : 'none',
            defined $per_record ? $per_record eq '' ? 'no limit' : $per_record : 'no rule', $allowed // 10, $placed,
            $charged->('RESERVE');
        $schema->storage->svp_rollback('oracle');
    };
    for my $mode (qw(not_always any_time_is_placed any_time_is_collected)) {
        for my $on ( sort keys %one ) {
            for my $state ( 'on the shelf', 'one on the shelf', 'on loan' ) {
                $collect->( $mode, 'highest', $on, $state, $_, 5 ) for 0, 1;
            }
        }
    }
    for my $strategy (qw(highest lowest most_common)) {
        $collect->( 'any_time_is_placed', $strategy, 'the record', $_, 0, 5 ) for sort keys %items;
    }
    # How many holds a patron may have on one record.
    for my $per_record ( undef, '', 1, 2 ) {
        $collect->( $_, 'highest', 'the record', 'on loan', 1, $per_record )
            for qw(not_always any_time_is_placed any_time_is_collected);
        $collect->( 'any_time_is_placed', 'highest', 'Item 3', 'on loan', 1, $per_record );
    }
    # How many holds a patron may have in all.
    $collect->( 'any_time_is_placed', 'highest', $_, 'on loan', 1, 5, 1 ) for 'the record', 'Item 3';
    # A waiting hold past its last day.
    for my $value ( undef, '', '0', '2.50' ) {
        for my $preference ( '', '0', '4.00' ) {
            $schema->storage->svp_begin('oracle');
            local $ENV{OVERRIDE_SYSPREF_ExpireReservesMaxPickUpDelayCharge} = $preference;
            $rule->( $types[0], 'expire_reserves_charge', $value );
            $dbh->do(
                q{INSERT INTO reserves (borrowernumber, biblionumber, itemnumber, branchcode, reservedate, waitingdate,
                                        expirationdate, priority, found)
                  VALUES (?, ?, ?, ?, ?, ?, ? - INTERVAL 1 DAY, 0, 'W')}, {}, $patron, $biblionumber, $items[0], $code,
                $today, $today, $today
            );
            my $hold = Koha::Holds->search( { borrowernumber => $patron } )->next;
            $hold->cancel( { charge_cancel_fee => 1 } );
            say join "\t", 'expired', defined $value ? $value eq '' ? 'blank' : $value : 'none',
                $preference eq '' ? 'blank' : $preference, $charged->('RESERVE_EXPIRED');
            $schema->storage->svp_rollback('oracle');
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules action_logs
    accountlines account_offsets message_queue);
# Koha archives holds under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE reserves AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(reserve_id), 0) FROM old_reserves") );
die $failure if $failure;
