#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records whether an Item with each "not for loan" status finds a hold when it is checked
# in, under `SkipHoldTrapOnNotForLoanValue` (docs/specs/circulation/holds.md, item 13;
# evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-status-hold-oracle.tsv`.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# item type, circulation rule, patron, record, Item and hold are inserted inside one
# transaction that is undone at the end. The script prints one tab-separated line per case:
# the statuses left out, the Item's status and whether `CheckReserves` finds the hold. No
# patron data. Run it on the disposable oracle only, feeding it to `koha-shell library` on
# its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Reserves qw( CheckReserves );
use Koha::Database;
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}       = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue} = 0;

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/status_hold.pl";
say "# left out\tstatus\thold found";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    $dbh->do(
        q{INSERT INTO circulation_rules (branchcode, categorycode, itemtype, rule_name, rule_value)
          VALUES (?, NULL, ?, 'holdallowed', 'from_any_library')}, {}, $code, $code
    );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $number = Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store->itemnumber;
    $dbh->do(
        q{INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority, suspend)
          VALUES (?, CURDATE(), ?, ?, 1, 0)}, {}, $patron->borrowernumber, $biblionumber, $code
    );
    for my $left ( '', '-1', '-2', '-2|-1', '-2|1' ) {
        for my $status ( -3 .. 2 ) {
            local $ENV{OVERRIDE_SYSPREF_SkipHoldTrapOnNotForLoanValue} = $left;
            $dbh->do( q{UPDATE items SET notforloan = ? WHERE itemnumber = ?}, {}, $status, $number );
            my ($found) = CheckReserves( Koha::Items->find($number) );
            say join "\t", $left eq '' ? 'none' : $left, $status, $found ? 'yes' : 'no';
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules action_logs);
# Koha archives holds under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE reserves AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(reserve_id), 0) FROM old_reserves") );
die $failure if $failure;
