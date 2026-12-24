#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records whether Koha's `C4::Circulation::CanBookBeRenewed` renews a loan whose record has
# holds, under each value of `AllowRenewalIfOtherItemsAvailable`, by the other Items of the
# record, by who waits and by `onshelfholds` (docs/specs/circulation/renewal.md, item 2a;
# evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-renewal-other-copies-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written. A fictional branch, patron category, Item type,
# patrons, record, Items, rules, loans and holds are inserted inside one transaction that is
# undone at the end, and the next ids are put back. No patron data. Run it on the disposable
# oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( CanBookBeRenewed );
use Koha::Cache::Memory::Lite;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                  = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}            = 0;
local $ENV{OVERRIDE_SYSPREF_AllowHoldsOnDamagedItems}      = 1;
local $ENV{OVERRIDE_SYSPREF_AllowHoldsOnPatronsPossessions} = 0;
local $ENV{OVERRIDE_SYSPREF_LocalHoldsPriority}            = 'None';
local $ENV{OVERRIDE_SYSPREF_ReservesControlBranch}         = 'PatronLibrary';
local $ENV{OVERRIDE_SYSPREF_FutureHoldsBlockRenewals}      = 0;
local $ENV{OVERRIDE_SYSPREF_SkipHoldTrapOnNotForLoanValue} = '';
local $ENV{OVERRIDE_SYSPREF_UseRecalls}                    = 0;
local $ENV{OVERRIDE_SYSPREF_UnseenRenewals}                = 0;

my $code   = 'FICTCOPY';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha "
    . C4::Context->preference('Version')
    . " on the oracle: tools/koha-parity/renewal_other_copies.pl";
say "# preference\tonshelfholds\tother Items\twho waits\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my ( $borrower, @waiting ) = map {
        Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code$_",
                dateexpiry   => '2099-12-31',
            }
        )->store->borrowernumber
    } 1 .. 3;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my ( $lent, @others ) = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$_"
            }
        )->store->itemnumber
    } 1 .. 3;
    my $lend = sub {
        my ( $item, $patron ) = @_;
        $dbh->do(
            q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
              VALUES (?, ?, ?, NOW(), ?)}, {}, $patron, $item, $code,
            dt_from_string->add( days => 5 )->strftime('%F 23:59:00')
        );
        $dbh->do( q{UPDATE items SET onloan = CURDATE() WHERE itemnumber = ?}, {}, $item );
    };
    my $hold = sub {
        my ( $patron, $priority, %more ) = @_;
        $dbh->do(
            q{INSERT INTO reserves
                  (borrowernumber, reservedate, biblionumber, branchcode, priority, found, itemnumber, suspend)
              VALUES (?, CURDATE(), ?, ?, ?, ?, ?, ?)}, {}, $patron, $biblionumber, $code, $priority,
            $more{found}, $more{item}, $more{suspended} // 0
        );
    };

    # What the other Items are, by letter: on the shelf, on loan, lost, withdrawn, damaged,
    # on order (a negative "not for loan"), not for loan, or set aside for someone.
    # Only `onshelfholds` 1 ("Yes") can serve anyone, so the other values get fewer cases.
    my @situations = qw( - s ss l ls x w d o n a as );
    my @fewer      = qw( - s ss ls o );
    my %column     = ( x => 'itemlost', w => 'withdrawn', d => 'damaged', n => 'notforloan' );

    for my $onshelf ( 0, 1, 2 ) {
        Koha::CirculationRules->set_rules(
            {
                branchcode   => $code,
                categorycode => $code,
                itemtype     => $code,
                rules        => {
                    issuelength => 14, maxissueqty => 9, lengthunit => 'days', renewalsallowed => 5,
                    renewalperiod => 14, onshelfholds => $onshelf, reservesallowed => 9, holds_per_record => 9,
                },
            }
        );
        for my $situation ( $onshelf == 1 ? @situations : @fewer ) {
            # Who waits: one, two, one suspended, one with another copy on loan (which is the
            # borrower), one on the Item to renew, one on the first of the others.
            for my $waits (qw( 1 2 suspended borrower this other )) {
                next if $waits eq 'other' && $situation eq '-';
                $dbh->do( q{DELETE FROM reserves WHERE biblionumber = ?}, {}, $biblionumber );
                $dbh->do( q{DELETE FROM issues WHERE branchcode = ?},     {}, $code );
                $dbh->do(
                    q{UPDATE items SET onloan = NULL, itemlost = 0, withdrawn = 0, damaged = 0, notforloan = 0
                      WHERE biblionumber = ?}, {}, $biblionumber
                );
                $lend->( $lent, $borrower );
                my @letters = $situation eq '-' ? () : split //, $situation;
                # The Items not in use are away from the record: lost and not for loan.
                $dbh->do( q{UPDATE items SET notforloan = 9 WHERE itemnumber = ?}, {}, $_ )
                    for @others[ scalar @letters .. $#others ];
                for my $index ( 0 .. $#letters ) {
                    my ( $letter, $item ) = ( $letters[$index], $others[$index] );
                    if    ( $letter eq 'l' ) { $lend->( $item, $borrower ); }
                    elsif ( $letter eq 'a' ) { $hold->( $borrower, 0, found => 'W', item => $item ); }
                    elsif ( $letter eq 'o' ) {
                        $dbh->do( q{UPDATE items SET notforloan = -1 WHERE itemnumber = ?}, {}, $item );
                    } elsif ( $column{$letter} ) {
                        $dbh->do( "UPDATE items SET $column{$letter} = 1 WHERE itemnumber = ?", {}, $item );
                    }
                }
                $hold->( $waiting[0], 1 ) if $waits eq '1' || $waits eq '2';
                $hold->( $waiting[1], 2 ) if $waits eq '2';
                $hold->( $waiting[0], 1, suspended => 1 )          if $waits eq 'suspended';
                $hold->( $borrower,   1 )                          if $waits eq 'borrower';
                $hold->( $waiting[0], 1, item => $lent )           if $waits eq 'this';
                $hold->( $waiting[0], 1, item => $others[0] )      if $waits eq 'other';
                for my $value ( 0, 1 ) {
                    local $ENV{OVERRIDE_SYSPREF_AllowRenewalIfOtherItemsAvailable} = $value;
                    Koha::Cache::Memory::Lite->flush;
                    my $patron = Koha::Patrons->find($borrower);
                    my $issue  = Koha::Checkouts->find( { itemnumber => $lent } );
                    my ( $ok, $error ) = CanBookBeRenewed( $patron, $issue );
                    say join "\t", $value, $onshelf, $situation, $waits, $ok ? 'ok' : $error;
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
