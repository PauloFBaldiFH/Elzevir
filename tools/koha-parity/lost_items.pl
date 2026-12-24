#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha writes on a patron's account when an Item on loan to them is lost and
# then found, under `WhenLostChargeReplacementFee`, `WhenLostForgiveFine`,
# `NoRefundOnLostReturnedItemsAge`, `NoRefundOnLostFinesPaidAge` and `AccountAutoReconcile`
# (docs/specs/circulation/lost-items.md, items 4, 12 and 16, and account.md, item 40;
# evolution roadmap item W2-28),
# in `crates/elzevir-store/tests/data/koha-lost-items-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# Item type, patron, record and Item, the loans and the account lines are inserted inside
# one transaction that is undone at the end, and the next ids are put back. The loss goes
# through `C4::Circulation::LostItem` and the finding through `Koha::Item::store`, as at the
# Item page; the days are made by moving the moment of the loss, or of the payment, back.
# The script prints one tab-separated line per case: the five values, the rule `lostreturn`,
# how many days the Item was lost, how much of the replacement was paid and how many days
# ago, and the account lines (type, status, amount and what is still owed) after the loss
# and after the finding. No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( LostItem );
use Koha::Account::Lines;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}         = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}   = 0;
local $ENV{OVERRIDE_SYSPREF_MarkLostItemsAsReturned} = 'moredetail';

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/lost_items.pl";
say "# charge\tforgive\treturn term\tpaid term\tuse credits\tlostreturn\tdays lost\tpaid\tdays paid\tafter the loss\tafter the finding";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        { branchcode => $code, itemtype => $code, rules => { lost_item_processing_fee => 3 } } );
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
            barcode      => $code, replacementprice => 45,
        }
    )->store;
    my $number = $item->itemnumber;
    my $lines  = sub {
        my @lines = Koha::Account::Lines->search( { borrowernumber => $patron->borrowernumber },
            { order_by => 'accountlines_id' } )->as_list;
        return join(
            ', ',
            map {
                join ' ', $_->debit_type_code || $_->credit_type_code, $_->status || '-',
                    sprintf( '%.0f', 100 * $_->amount ), sprintf( '%.0f', 100 * $_->amountoutstanding )
            } @lines
        ) || 'none';
    };
    my $record = sub {
        my (%case) = @_;
        my ( $charge, $forgive, $term, $paid_term, $credits, $rule, $days, $paid, $paid_days ) =
            map { $case{$_} // 0 } qw( charge forgive term paid_term credits rule days paid paid_days );
        $rule ||= 'refund';
        local $ENV{OVERRIDE_SYSPREF_WhenLostChargeReplacementFee}   = $charge;
        local $ENV{OVERRIDE_SYSPREF_WhenLostForgiveFine}            = $forgive;
        local $ENV{OVERRIDE_SYSPREF_NoRefundOnLostReturnedItemsAge} = $term      || '';
        local $ENV{OVERRIDE_SYSPREF_NoRefundOnLostFinesPaidAge}     = $paid_term || '';
        local $ENV{OVERRIDE_SYSPREF_AccountAutoReconcile}           = $credits;
        Koha::CirculationRules->set_rules( { branchcode => $code, rules => { lostreturn => $rule } } );
        $dbh->do( q{DELETE FROM accountlines WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
        $dbh->do( q{DELETE FROM old_issues WHERE itemnumber = ?},       {}, $number );
        $dbh->do(
            q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
              VALUES (?, ?, ?, NOW(), ?)}, {}, $patron->borrowernumber, $number, $code,
            dt_from_string->subtract( days => 2 )->strftime('%F 23:59:00')
        );
        my $issue = $dbh->last_insert_id( undef, undef, 'issues', undef );
        $patron->account->add_debit(
            {
                amount => 1, type => 'OVERDUE', interface => 'cron', library_id => $code, item_id => $number,
                issue_id => $issue,
            }
        )->status('UNRETURNED')->store;
        Koha::Items->find($number)->itemlost(1)->store;
        LostItem( $number, 'moredetail' );
        my $after_loss = $lines->();
        if ($paid) {
            my $lost = Koha::Account::Lines->search( { itemnumber => $number, debit_type_code => 'LOST' } )->next;
            $patron->account->pay( { amount => $paid / 100, lines => [$lost], library_id => $code, interface => 'intranet' } );
            $dbh->do(
                q{UPDATE account_offsets SET created_on = DATE_SUB(created_on, INTERVAL ? DAY)
                  WHERE debit_id = ? AND type = 'APPLY'}, {}, $paid_days, $lost->accountlines_id
            );
        }
        $dbh->do( q{UPDATE items SET itemlost_on = DATE_SUB(itemlost_on, INTERVAL ? DAY) WHERE itemnumber = ?},
            {}, $days, $number );
        Koha::Items->find($number)->itemlost(0)->store;
        say join "\t", $charge, $forgive, $term, $paid_term, $credits, $rule, $days, $paid, $paid_days, $after_loss, $lines->();
    };
    for my $charge ( 0, 1 ) {
        for my $forgive ( 0, 1 ) {
            $record->( charge => $charge, forgive => $forgive, rule => $_ ) for qw( refund restore );
        }
    }
    $record->( charge => 1, forgive => 1, term => 30, days => $_, rule => 'restore' ) for 29, 30, 31;
    for my $paid ( 4500, 4400 ) {
        $record->( charge => 1, paid_term => 30, days => 40, paid => $paid, paid_days => $_ ) for 30, 31;
    }
    $record->( charge => 1, paid_term => 30, days => 40, paid => 4500, paid_days => 31, rule => 'refund_unpaid' );
    for my $rule (qw( refund restore refund_unpaid )) {
        for my $paid ( 0, 4400, 4500 ) {
            $record->( charge => 1, forgive => $_, credits => 1, rule => $rule, paid => $paid ) for 0, 1;
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules statistics action_logs accountlines
    account_offsets);
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(issue_id), 0) FROM old_issues") );
die $failure if $failure;
