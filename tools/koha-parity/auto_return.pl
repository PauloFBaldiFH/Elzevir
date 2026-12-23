#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does when an Item is lent while another patron, or nobody, still has it,
# under each value of `AutoReturnCheckedOutItems`: what `C4::Circulation::CanBookBeIssued`
# answers and what `AddIssue` leaves behind, for the block matrix row of an Item on loan to
# another patron (docs/specs/circulation/desk-exceptions.md, items 31 and 32; evolution
# roadmap item W2-28), in `crates/elzevir-domain/tests/data/koha-auto-return-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# Item type, two patrons, record and Item, and the loans, are inserted inside one transaction
# that is undone at the end, and the next ids are put back. The script prints one
# tab-separated line per case: the value, whether the Item was on loan to another patron,
# the reasons Koha refuses, asks about and warns of, and then, after `AddIssue`, whether the
# new patron has the loan, whether the other patron still has one, and how many loans of the
# other patron were closed. No patron data. Run it on the disposable oracle only, feeding it
# to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue CanBookBeIssued );
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}       = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue} = 0;

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/auto_return.pl";
say "# value\ton loan to another\timpossible\tconfirm\talerts\tlent\tother still has it\tother returned";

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
            rules        => { issuelength => 14, maxissueqty => 5, lengthunit => 'days' },
        }
    );
    my ( $patron, $other ) = map {
        Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code$_",
                dateexpiry   => '2099-12-31',
            }
        )->store
    } 1, 2;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        {
            biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
            barcode      => $code
        }
    )->store;
    my $number = $item->itemnumber;
    my $count  = sub {
        my ( $table, $who ) = @_;
        return $dbh->selectrow_array( "SELECT COUNT(*) FROM $table WHERE itemnumber = ? AND borrowernumber = ?",
            {}, $number, $who->borrowernumber );
    };
    for my $value ( 0, 1 ) {
        local $ENV{OVERRIDE_SYSPREF_AutoReturnCheckedOutItems} = $value;
        for my $on_loan ( 0, 1 ) {
            $dbh->do( q{DELETE FROM issues WHERE itemnumber = ?},     {}, $number );
            $dbh->do( q{DELETE FROM old_issues WHERE itemnumber = ?}, {}, $number );
            $dbh->do( q{UPDATE items SET onloan = NULL WHERE itemnumber = ?}, {}, $number );
            $dbh->do(
                q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
                  VALUES (?, ?, ?, NOW(), ?)}, {}, $other->borrowernumber, $number, $code,
                dt_from_string->add( days => 5 )->strftime('%F 23:59:00')
            ) if $on_loan;
            my @answers = CanBookBeIssued( $patron->get_from_storage, $code );
            my $keys    = sub { join( ',', sort grep { $_[0]->{$_} } keys %{ $_[0] || {} } ) || 'none' };
            my ( $impossible, $confirm, $alerts ) = ( $answers[0], $answers[1], $answers[2] );
            delete $confirm->{$_} for grep { /^issued_/ } keys %{ $confirm || {} };
            my @before = map { $keys->($_) } $impossible, $confirm, $alerts;
            AddIssue( $patron->get_from_storage, $code );
            say join "\t", $value, $on_loan, @before, $count->( 'issues', $patron ), $count->( 'issues', $other ),
                $count->( 'old_issues', $other );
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
