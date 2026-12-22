#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha answers to a hold, and which hold an Item fills, for a damaged Item and
# for a title already on loan to the patron, under each value of `AllowHoldsOnDamagedItems`
# and `AllowHoldsOnPatronsPossessions` (docs/specs/circulation/holds.md, item 6a; evolution
# roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-hold-subjects-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# Item type, two patrons, record, two Items, loan and hold are inserted inside one
# transaction that is undone at the end, and the next ids are put back. The script prints
# one tab-separated line per case: the value for damaged Items, the value for own loans,
# whether the Item is damaged, whether the patron has another Item of the record on loan,
# whether the patron holds the Item already, what `CanBookBeReserved` and
# `CanItemBeReserved` answer, whether `IsAvailableForItemLevelRequest` offers the Item, and
# whether the Item fills the hold of another patron (`CheckReserves`). No patron data. Run
# it on the disposable oracle only, feeding it to `koha-shell library` on its standard
# input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Reserves qw( CanBookBeReserved CanItemBeReserved CheckReserves IsAvailableForItemLevelRequest );
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}       = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue} = 0;

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/hold_subjects.pl";
say "# damaged value\town loans value\tdamaged\tother copy on loan\talready held\trecord\titem\toffered\tfills";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        {
            branchcode   => $code,
            categorycode => $code,
            itemtype     => undef,
            rules        => {
                issuelength      => 14, maxissueqty => 5, lengthunit => 'days', reservesallowed => 5,
                holds_per_record => 5,
            },
        }
    );
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => $code, itemtype => $code,
            rules      => { onshelfholds => 1 },
        }
    );
    my ( $patron, $other ) = map {
        Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code$_",
                dateexpiry   => '2099-12-31',
            }
        )->store->get_from_storage
    } 1, 2;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my ( $item, $copy ) = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$_"
            }
        )->store->itemnumber
    } 1, 2;
    my $hold = q{INSERT INTO reserves (borrowernumber, biblionumber, itemnumber, branchcode, reservedate, priority)
                 VALUES (?, ?, ?, ?, NOW(), ?)};
    for my $on_damaged ( 1, 0 ) {
        local $ENV{OVERRIDE_SYSPREF_AllowHoldsOnDamagedItems} = $on_damaged;
        for my $on_own ( 1, 0 ) {
            local $ENV{OVERRIDE_SYSPREF_AllowHoldsOnPatronsPossessions} = $on_own;
            for my $number ( 0 .. 7 ) {
                my ( $damaged, $lent, $held ) = ( $number >> 2 & 1, $number >> 1 & 1, $number & 1 );
                $dbh->do( q{DELETE FROM issues WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
                $dbh->do( q{DELETE FROM reserves WHERE biblionumber = ?}, {}, $biblionumber );
                $dbh->do( q{UPDATE items SET damaged = ? WHERE itemnumber = ?}, {}, $damaged, $item );
                $dbh->do(
                    q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
                      VALUES (?, ?, ?, NOW(), ?)}, {}, $patron->borrowernumber, $copy, $code,
                    dt_from_string->add( days => 5 )->strftime('%F 23:59:00')
                ) if $lent;
                $dbh->do( $hold, {}, $other->borrowernumber, $biblionumber, undef, $code, 1 );
                my ( $filled, $found ) = CheckReserves( Koha::Items->find($item) );
                $dbh->do( $hold, {}, $patron->borrowernumber, $biblionumber, $item, $code, 2 ) if $held;
                Koha::Cache::Memory::Lite->get_instance->flush;
                my $record = CanBookBeReserved( $patron->borrowernumber, $biblionumber, $code )->{status};
                Koha::Cache::Memory::Lite->get_instance->flush;
                my $read   = Koha::Items->find($item);
                my $answer = CanItemBeReserved( $patron, $read, $code )->{status};
                my $offered = IsAvailableForItemLevelRequest( $read, $patron, $code ) ? 1 : 0;
                say join "\t", $on_damaged, $on_own, $damaged, $lent, $held, $record, $answer, $offered,
                    $filled ? 1 : 0;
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
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(issue_id), 0) FROM old_issues") );
$dbh->do( "ALTER TABLE reserves AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(reserve_id), 0) FROM old_reserves") );
die $failure if $failure;
