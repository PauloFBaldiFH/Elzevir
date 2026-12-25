#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what a hold for a later day does before that day (docs/specs/circulation/holds.md,
# item 3b; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-future-holds-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written. A fictional branch, a patron category, an Item type,
# three patrons, a record, an Item, a loan and holds are inserted inside one transaction that
# is undone at the end, and the next ids are put back. Days are counted from the day of the
# run. The script prints one tab-separated line per case:
#
# - `find`: the days ahead `CheckReserves` is given, the state of the first hold (`Q`, `W`),
#   whether it is on the Item, the days until it starts, and which hold it answers: `first`,
#   `second` (a hold that starts today, next in the queue) or none;
# - `renew`: `ConfirmFutureHolds`, `FutureHoldsBlockRenewals`, whether the hold is on the
#   Item, the days until it starts, and what `CanBookBeRenewed` answers;
# - `fill`: `ConfirmFutureHolds`, the days until the patron's own hold starts, and whether
#   `MoveReserve`, called at a checkout, ends it;
# - `day`: the days until the patron's other hold starts, and what `CanItemBeReserved`
#   answers with one hold a day allowed.
#
# No patron data. Run it on the disposable oracle only, feeding it to `koha-shell <instance>`
# on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( CanBookBeRenewed );
use C4::Reserves    qw( CanItemBeReserved CheckReserves MoveReserve );
use Koha::Cache::Memory::Lite;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                  = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}            = 0;
local $ENV{OVERRIDE_SYSPREF_AllowHoldDateInFuture}         = 1;
local $ENV{OVERRIDE_SYSPREF_AllowHoldsOnDamagedItems}      = 1;
local $ENV{OVERRIDE_SYSPREF_AllowHoldsOnPatronsPossessions} = 0;
local $ENV{OVERRIDE_SYSPREF_AllowRenewalIfOtherItemsAvailable} = 0;
local $ENV{OVERRIDE_SYSPREF_LocalHoldsPriority}            = 'None';
local $ENV{OVERRIDE_SYSPREF_ReservesControlBranch}         = 'PatronLibrary';
local $ENV{OVERRIDE_SYSPREF_SkipHoldTrapOnNotForLoanValue} = '';
local $ENV{OVERRIDE_SYSPREF_UseRecalls}                    = 0;
local $ENV{OVERRIDE_SYSPREF_UnseenRenewals}                = 0;

my $code   = 'FICTLATE';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/future_holds.pl";
say "# find\tdays ahead\tstate\ton the Item\tstarts in\thold";
say "# renew\tdays ahead\tblock renewals\ton the Item\tstarts in\tanswer";
say "# fill\tdays ahead\tstarts in\tended";
say "# day\tstarts in\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my @patrons = map {
        Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code$_",
                dateexpiry   => '2099-12-31',
            }
        )->store->borrowernumber
    } 1 .. 3;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $itemnumber = Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store->itemnumber;
    my $rules = sub {
        Koha::CirculationRules->set_rules(
            {
                branchcode => $code, categorycode => $code, itemtype => $code,
                rules      => {
                    issuelength => 14, maxissueqty => 9, lengthunit => 'days', renewalsallowed => 5,
                    renewalperiod => 14, onshelfholds => 1, reservesallowed => 9, holds_per_record => 9, @_
                },
            }
        );
        $dbh->do( q{DELETE FROM reserves WHERE biblionumber = ?}, {}, $biblionumber );
        Koha::Cache::Memory::Lite->flush;
    };
    my $hold = sub {
        my ( $patron, $priority, $starts, $on_item, $found ) = @_;
        $dbh->do(
            q{INSERT INTO reserves
                  (borrowernumber, reservedate, biblionumber, branchcode, priority, found, itemnumber,
                   item_level_hold, waitingdate, suspend)
              VALUES (?, DATE_ADD(CURDATE(), INTERVAL ? DAY), ?, ?, ?, ?, ?, ?, IF(? = 'W', CURDATE(), NULL), 0)},
            {}, $patron, $starts, $biblionumber, $code, $priority, $found,
            ( $on_item || $found ) ? $itemnumber : undef, $on_item, $found // ''
        );
        return $dbh->last_insert_id( undef, undef, 'reserves', undef );
    };
    my @starts = ( -1, 0, 1, 2, 3, 5 );

    for my $ahead ( 0, 2, 3 ) {
        for my $found ( undef, 'W' ) {
            for my $on_item ( 0, 1 ) {
                for my $starts (@starts) {
                    $rules->();
                    my $first  = $hold->( $patrons[1], $found ? 0 : 1, $starts, $on_item, $found );
                    my $second = $hold->( $patrons[2], $found ? 1 : 2, 0, 0 );
                    my ( $status, $answered ) = CheckReserves( Koha::Items->find($itemnumber), $ahead );
                    my $which =
                        !$answered ? 'none' : $answered->{reserve_id} == $first ? 'first' : 'second';
                    say join "\t", 'find', $ahead, $found // 'Q', $on_item, $starts, $which;
                }
            }
        }
    }

    for my $starts (@starts) {
        $rules->( holds_per_day => 1 );
        $hold->( $patrons[0], 1, $starts, 0 );
        my $answer = CanItemBeReserved( Koha::Patrons->find( $patrons[0] ), Koha::Items->find($itemnumber), $code );
        say join "\t", 'day', $starts, $answer->{status};
    }

    for my $ahead ( 0, 2 ) {
        local $ENV{OVERRIDE_SYSPREF_ConfirmFutureHolds} = $ahead;
        for my $starts (@starts) {
            $rules->();
            my $own = $hold->( $patrons[0], 1, $starts, 0 );
            MoveReserve( Koha::Items->find($itemnumber), Koha::Patrons->find( $patrons[0] ) );
            my $left = $dbh->selectrow_array( 'SELECT count(*) FROM reserves WHERE reserve_id = ?', {}, $own );
            say join "\t", 'fill', $ahead, $starts, $left ? 0 : 1;
        }
    }

    $dbh->do(
        q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
          VALUES (?, ?, ?, NOW(), ?)}, {}, $patrons[0], $itemnumber, $code,
        dt_from_string->add( days => 5 )->strftime('%F 23:59:00')
    );
    $dbh->do( q{UPDATE items SET onloan = CURDATE() WHERE itemnumber = ?}, {}, $itemnumber );
    for my $ahead ( 0, 2 ) {
        for my $block ( 0, 1 ) {
            local $ENV{OVERRIDE_SYSPREF_ConfirmFutureHolds}       = $ahead;
            local $ENV{OVERRIDE_SYSPREF_FutureHoldsBlockRenewals} = $block;
            for my $on_item ( 0, 1 ) {
                for my $starts (@starts) {
                    $rules->();
                    $hold->( $patrons[1], 1, $starts, $on_item );
                    my ( $ok, $error ) = CanBookBeRenewed(
                        Koha::Patrons->find( $patrons[0] ),
                        Koha::Checkouts->find( { itemnumber => $itemnumber } )
                    );
                    say join "\t", 'renew', $ahead, $block, $on_item, $starts, $ok ? 'ok' : $error;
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
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules statistics action_logs);
# Koha archives issues and reserves under the same ids, so the next ones go past the
# archived ones too.
for ( [qw( issues issue_id )], [qw( reserves reserve_id )] ) {
    my ( $table, $id ) = @$_;
    $dbh->do( "ALTER TABLE $table AUTO_INCREMENT = "
            . $dbh->selectrow_array("SELECT 1 + GREATEST((SELECT COALESCE(MAX($id), 0) FROM old_$table),
                                                        (SELECT COALESCE(MAX($id), 0) FROM $table))") );
}
die $failure if $failure;
