#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the day a hold in the queue ends, the one it ends once it waits to be picked up and
# the one it goes back to, under `DefaultHoldExpirationdate`, its period and its unit, with
# and without a day the patron asked for; and which holds the run for expired ones cancels
# (docs/specs/circulation/holds.md, items 9a and 18; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-hold-end-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written. A fictional branch, a patron category, an Item type,
# a patron, a record, an Item and holds are inserted inside one transaction that is undone at
# the end, and the next ids are put back. `CancelExpiredReserves` is given the day of each
# case as today, and sees only the fictional branch. The script prints one tab-separated line
# per case: `end`, whether there is a default, its period, its unit, the day the hold was
# placed, the day asked for, and the last day in the queue, waiting since 2026-12-10 with
# seven days to pick up, and back in the queue; or `cancel`, the state, whether waiting holds
# expire, the last day, the day asked for, today, and whether the hold was cancelled. No
# patron data. Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on
# its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Reserves;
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
local $ENV{OVERRIDE_SYSPREF_ExpireReservesOnHolidays}      = 1;
local $ENV{OVERRIDE_SYSPREF_ExcludeHolidaysFromMaxPickUpDelay} = 0;
local $ENV{OVERRIDE_SYSPREF_ExpireReservesMaxPickUpDelayCharge} = 0;
local $ENV{OVERRIDE_SYSPREF_ExpireReservesAutoFill}        = 0;

my $code   = 'FICTHOLD';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/hold_end.pl";
say "# end\tdefault\tperiod\tunit\tplaced\tasked\tin the queue\twaiting\tback";
say "# cancel\tstate\twaiting expire\tlast day\tasked\ttoday\tcancelled";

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

    for my $default (
        [ 0, 30,  'days' ],  [ 1, '', 'days' ],  [ 1, 0,  'days' ],   [ 1, 7, 'days' ], [ 1, 2,  '' ],
        [ 1, 3, 'weeks' ],   [ 1, 1,  'months' ], [ 1, 13, 'months' ], [ 1, 1, 'years' ], [ 1, 3, 'years' ]
      )
    {
        my ( $on, $period, $unit ) = @$default;
        local $ENV{OVERRIDE_SYSPREF_DefaultHoldExpirationdate}           = $on;
        local $ENV{OVERRIDE_SYSPREF_DefaultHoldExpirationdatePeriod}     = $period;
        local $ENV{OVERRIDE_SYSPREF_DefaultHoldExpirationdateUnitOfTime} = $unit;
        for my $placed (qw( 2026-12-01 2026-12-31 2027-01-29 2028-01-31 2028-02-29 )) {
            for my $asked ( undef, '2026-12-12', '2027-03-15' ) {
                my $hold = $place->( reservedate => $placed, patron_expiration_date => $asked );
                my @days = ( $hold->get_from_storage->expirationdate );
                $hold->waitingdate('2026-12-10');
                $hold->set_waiting;
                push @days, $hold->get_from_storage->expirationdate;
                $hold->revert_found;
                push @days, $hold->get_from_storage->expirationdate;
                say join "\t", 'end', $on, $period, $unit, $placed, map { $_ // '' } $asked, @days;
                $hold->delete;
            }
        }
    }

    local *Koha::Holds::search = sub {
        my ( $self, $params, @more ) = @_;
        return $real_search->( $self, { -and => [ $params // {}, { 'me.branchcode' => $code } ] }, @more );
    };
    for my $expires ( 0, 1 ) {
        local $ENV{OVERRIDE_SYSPREF_ExpireReservesMaxPickUpDelay} = $expires;
        for my $state ( undef, 'T', 'W' ) {
            for my $days (
                [ undef,        undef ],
                [ '2026-12-15', undef ],
                [ '2026-12-14', undef ],
                [ '2026-12-20', '2026-12-14' ],
                [ '2026-12-14', '2026-12-20' ],
                [ undef,        '2026-12-14' ]
              )
            {
                my ( $last, $asked ) = @$days;
                my $hold = $place->( found => $state, priority => $state ? 0 : 1 );
                my $id   = $hold->reserve_id;
                $dbh->do( 'UPDATE reserves SET expirationdate = ?, patron_expiration_date = ? WHERE reserve_id = ?',
                    {}, $last, $asked, $id );
                $today = '2026-12-15';
                C4::Reserves::CancelExpiredReserves();
                my $left = $dbh->selectrow_array( 'SELECT count(*) FROM reserves WHERE reserve_id = ?', {}, $id );
                say join "\t", 'cancel', $state // 'Q', $expires, map( { $_ // '' } $last, $asked ), $today,
                    $left ? 0 : 1;
                $dbh->do( 'DELETE FROM reserves WHERE reserve_id = ?', {}, $id );
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts each
# back after the highest one, and `reserves` goes past the cancelled holds, which share its
# ids.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items action_logs message_queue);
my ($next) = $dbh->selectrow_array(
    'SELECT GREATEST((SELECT COALESCE(MAX(reserve_id), 0) FROM reserves),
                     (SELECT COALESCE(MAX(reserve_id), 0) FROM old_reserves)) + 1'
);
$dbh->do("ALTER TABLE reserves AUTO_INCREMENT = $next");
die $failure if $failure;
