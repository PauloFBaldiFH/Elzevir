#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's `C4::Circulation::AddReturn` does with a withdrawn Item and with a
# lost one, on loan and not, under each value of `BlockReturnOfWithdrawnItems` and
# `BlockReturnOfLostItems`, for the check-in rows of the block matrix
# (docs/specs/circulation/desk-exceptions.md, items 25 to 27; evolution roadmap item
# W2-28), in `crates/elzevir-domain/tests/data/koha-checkin-blocks-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# Item type, patron, record and Item, and one loan, are inserted inside one transaction
# that is undone at the end, and the next ids are put back. The script prints one
# tab-separated line per case: the preference, its value, the status the Item has, whether
# it was on loan, whether the return went through, the messages among `withdrawn`, `WasLost`
# and `NotIssued`, and then whether the Item is still lost and still on loan. No patron
# data. Run it on the disposable oracle only, feeding it to `koha-shell library` on its
# standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddReturn );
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/checkin_blocks.pl";
say "# preference\tvalue\tstatus\ton loan\treturned\tmessages\tstill lost\tstill on loan";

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
            rules        => { issuelength => 14, maxissueqty => 1, lengthunit => 'days' },
        }
    );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        {
            biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
            barcode      => $code
        }
    )->store;
    my $number = $item->itemnumber;
    my $record = sub {
        my ( $preference, $value, $column, $status, $on_loan ) = @_;
        $dbh->do( q{DELETE FROM issues WHERE itemnumber = ?}, {}, $number );
        $dbh->do( q{UPDATE items SET withdrawn = 0, itemlost = 0, onloan = NULL WHERE itemnumber = ?}, {}, $number );
        $dbh->do( "UPDATE items SET $column = ? WHERE itemnumber = ?", {}, $status, $number );
        $dbh->do(
            q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
              VALUES (?, ?, ?, NOW(), ?)}, {}, $patron->borrowernumber, $number, $code,
            dt_from_string->add( days => 5 )->strftime('%F 23:59:00')
        ) if $on_loan;
        local $ENV{"OVERRIDE_SYSPREF_$preference"} = $value;
        my ( $returned, $messages ) = AddReturn( $code, $code );
        my @said = grep { $messages->{$_} } qw( withdrawn WasLost NotIssued );
        my $lost = $dbh->selectrow_array( q{SELECT itemlost FROM items WHERE itemnumber = ?}, {}, $number );
        my $kept = $dbh->selectrow_array( q{SELECT COUNT(*) FROM issues WHERE itemnumber = ?}, {}, $number );
        say join "\t", $preference, $value, $status, $on_loan, $returned ? 1 : 0, join( ',', @said ) || 'none',
            $lost ? 1 : 0, $kept;
    };
    for my $case ( [ 'BlockReturnOfWithdrawnItems', 'withdrawn' ], [ 'BlockReturnOfLostItems', 'itemlost' ] ) {
        my ( $preference, $column ) = @$case;
        for my $value ( 0, 1 ) {
            for my $status ( 0, 1 ) {
                $record->( $preference, $value, $column, $status, $_ ) for 0, 1;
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
die $failure if $failure;
