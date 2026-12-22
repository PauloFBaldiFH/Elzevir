#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what closed days do to a hold that waits to be picked up: its last day under each
# value of `ExcludeHolidaysFromMaxPickUpDelay` and each days mode, and whether it is cancelled
# on a given day under each value of `ExpireReservesOnHolidays`
# (docs/specs/circulation/holds.md, items 12a and 18a; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-hold-closed-days-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written. A fictional branch closed on Sundays, on 24, 25 and
# 31 December 2026 and on 1 January 2027, a patron category, an Item type, a patron, a record,
# an Item and holds are inserted inside one transaction that is undone at the end, and the
# next ids are put back. `CancelExpiredReserves` is given the day of each case as today, and
# sees only the fictional branch. The script prints one tab-separated line per case: `last`,
# the value, the days mode, the day it began to wait, the days, and the last day; or
# `cancel`, the value, the last day, today, and whether the hold was cancelled. No patron
# data. Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Reserves;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Hold;
use Koha::Holds;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                  = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}            = 0;
local $ENV{OVERRIDE_SYSPREF_ReservesMaxPickUpDelay}        = 7;
local $ENV{OVERRIDE_SYSPREF_ExpireReservesMaxPickUpDelay}  = 1;
local $ENV{OVERRIDE_SYSPREF_ExpireReservesMaxPickUpDelayCharge} = 0;
local $ENV{OVERRIDE_SYSPREF_ExpireReservesAutoFill}        = 0;

my $code   = 'FICTHOLD';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/hold_closed_days.pl";
say "# last\tskips closed days\tdays mode\twaiting since\tdays\tlast day";
say "# cancel\ton closed days\tlast day\ttoday\tcancelled";

my $today;
my $real_date   = \&C4::Reserves::dt_from_string;
my $real_search = Koha::Holds->can('search');    # inherited, so taken before it is given a new one
no warnings qw(redefine once);
local *C4::Reserves::dt_from_string = sub { return @_ ? $real_date->(@_) : $real_date->($today) };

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
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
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
    my $place = sub {
        return Koha::Hold->new(
            {
                borrowernumber => $patron->borrowernumber, biblionumber => $biblionumber,
                itemnumber     => $item->itemnumber,       branchcode   => $code,
                reservedate    => '2026-12-01',            priority     => 1, @_
            }
        )->store;
    };

    for my $mode (qw( Calendar Datedue Dayweek Days )) {
        for my $days ( 0, 1, 3, 7 ) {
            Koha::CirculationRules->set_rules(
                {
                    branchcode => $code, categorycode => $code, itemtype => $code,
                    rules      => { daysmode => $mode, holds_pickup_period => $days },
                }
            );
            for my $skips ( 0, 1 ) {
                local $ENV{OVERRIDE_SYSPREF_ExcludeHolidaysFromMaxPickUpDelay} = $skips;
                for my $since (qw( 2026-12-15 2026-12-20 2026-12-23 2026-12-24 2026-12-30 )) {
                    my $hold = $place->( waitingdate => $since );
                    $hold->set_waiting;
                    say join "\t", 'last', $skips, $mode, $since, $days, $hold->get_from_storage->expirationdate;
                    $hold->delete;
                }
            }
        }
    }

    local *Koha::Holds::search = sub {
        my ( $self, $params, @more ) = @_;
        return $real_search->( $self, { -and => [ $params // {}, { 'me.branchcode' => $code } ] }, @more );
    };
    for my $on_closed ( 0, 1 ) {
        local $ENV{OVERRIDE_SYSPREF_ExpireReservesOnHolidays} = $on_closed;
        for my $case (
            [ '2026-12-22', '2026-12-22' ],    # its last day is today
            [ '2026-12-22', '2026-12-23' ],    # today is open
            [ '2026-12-23', '2026-12-24' ],    # today is closed, the day after the last
            [ '2026-12-22', '2026-12-24' ],    # an open day went by
            [ '2026-12-24', '2026-12-25' ],    # both closed
            [ '2026-12-23', '2026-12-25' ],    # only a closed day went by
            [ '2026-12-24', '2026-12-26' ],    # today is open again
            [ '2026-12-26', '2026-12-27' ],    # a Sunday
            [ '2026-12-24', '2026-12-27' ],    # a Sunday, with an open Saturday missed
            [ '2026-12-30', '2027-01-01' ],    # the turn of the year
            [ '2026-12-30', '2027-01-02' ],
            [ '2026-12-30', '2027-01-03' ],    # a Sunday, with an open Saturday missed
          )
        {
            my ( $last, $day ) = @$case;
            my $hold = $place->( waitingdate => '2026-12-10', expirationdate => $last, found => 'W', priority => 0 );
            my $id   = $hold->reserve_id;
            $today = $day;
            C4::Reserves::CancelExpiredReserves();
            my $left = $dbh->selectrow_array( 'SELECT count(*) FROM reserves WHERE reserve_id = ?', {}, $id );
            say join "\t", 'cancel', $on_closed, $last, $day, $left ? 0 : 1;
            $dbh->do( 'DELETE FROM reserves WHERE reserve_id = ?', {}, $id );
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts each
# back after the highest one, and `reserves` goes past the cancelled holds, which share its
# ids.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules
    repeatable_holidays special_holidays action_logs message_queue);
my ($next) = $dbh->selectrow_array(
    'SELECT GREATEST((SELECT COALESCE(MAX(reserve_id), 0) FROM reserves),
                     (SELECT COALESCE(MAX(reserve_id), 0) FROM old_reserves)) + 1'
);
$dbh->do("ALTER TABLE reserves AUTO_INCREMENT = $next");
die $failure if $failure;
