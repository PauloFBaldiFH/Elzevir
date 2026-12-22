#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what renewing an overdue loan does to its fine and to the restriction an overdue
# notice made, in `crates/elzevir-store/tests/data/koha-renewal-fine-oracle.tsv`
# (docs/specs/circulation/account.md, item 5a, and docs/specs/circulation/renewal.md, item 4a):
#
# - `fine`: the account after `C4::Circulation::AddRenewal`, by the days the loan is late, the
#   fine the daily run had grown, what the patron had paid of it, `CalculateFinesOnReturn` and
#   `MaxFine`; then the account after the loan is late again and the daily run charges 1.00;
# - `restriction`: whether the restriction of type `OVERDUES` is still there after the
#   renewal, by whether the renewed loan was late and whether another loan of the patron is.
#
# A line of the account is `amount/outstanding/status`, and `-` is an account with no overdue
# fine. The fine is 1.00 a day with no grace and no closed days, and a renewal counts from
# now, so the renewed loan is never late. Each preference is given to this process only,
# through Koha's `OVERRIDE_SYSPREF_` variable, so no preference is written. The fictional
# branch, patron category, Item type, patrons, records, Items and rule are inserted inside one
# transaction that is undone at the end, and the next ids are put back. No patron data. Run
# it on the disposable oracle only, feeding it to `koha-shell <instance>` on its standard
# input.
use Modern::Perl;
use C4::Context;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( AddRenewal );
use C4::Overdues    qw( UpdateFine );
use Koha::Account::Lines;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use Koha::Patron::Debarments qw( AddUniqueDebarment );
use Koha::Patrons;
use MARC::Record;

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                      = sub { return };
}

local $ENV{OVERRIDE_SYSPREF_SearchEngine}            = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}      = 0;
local $ENV{OVERRIDE_SYSPREF_CircControl}             = 'ItemHomeLibrary';
local $ENV{OVERRIDE_SYSPREF_HomeOrHoldingBranch}     = 'holdingbranch';
local $ENV{OVERRIDE_SYSPREF_finesMode}               = 'production';
local $ENV{OVERRIDE_SYSPREF_finesCalendar}           = 'noFinesWhenClosed';
local $ENV{OVERRIDE_SYSPREF_FinesIncludeGracePeriod} = 1;
local $ENV{OVERRIDE_SYSPREF_ManualRenewalPeriodBase} = 'now';
local $ENV{OVERRIDE_SYSPREF_UnseenRenewals}          = 0;
local $ENV{OVERRIDE_SYSPREF_RenewalSendNotice}       = 0;

my $code   = 'FICTRENF';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/renewal_closes_fine.pl";
say "# fine\tdays late\tgrown\tpaid\tCalculateFinesOnReturn\tMaxFine\tafter the renewal\tafter 1.00 more";
say "# restriction\tlate\tanother late\tstays";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    Koha::CirculationRules->set_rules(
        {
            branchcode   => $code,
            categorycode => $code,
            itemtype     => undef,
            rules        => {
                issuelength => 14, maxissueqty => 9, lengthunit => 'days', renewalsallowed => 5,
                renewalperiod => 14, fine => '1.00', chargeperiod => 1, firstremind => 0,
                chargeperiod_charge_at => 0, overduefinescap => undef, cap_fine_to_replacement_price => 0,
            },
        }
    );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $number = 0;
    my $patron = sub {
        $number++;
        return Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code$number",
                dateexpiry   => '2099-12-31',
            }
        )->store->borrowernumber;
    };
    # A renewal keeps who made it, so the staff account is a patron of the transaction too.
    C4::Context->set_userenv( $patron->(), 'oracle', $code, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $lend = sub {
        my ( $borrower, $late ) = @_;
        $number++;
        my $item = Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$number"
            }
        )->store->itemnumber;
        $dbh->do(
            q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
              VALUES (?, ?, ?, ?, ?)}, {}, $borrower, $item, $code,
            dt_from_string->subtract( days => 20 )->strftime('%F 10:00:00'),
            dt_from_string->subtract( days => $late )->strftime('%F 23:59:00')
        );
        return $item;
    };
    my $account = sub {
        my ($borrower) = @_;
        my @lines = map { sprintf '%.2f/%.2f/%s', $_->amount, $_->amountoutstanding, $_->status // '' }
            Koha::Account::Lines->search(
            { borrowernumber => $borrower, debit_type_code => 'OVERDUE' },
            { order_by       => 'accountlines_id' }
        )->as_list;
        return @lines ? join( ';', @lines ) : '-';
    };
    my $charge = sub {
        my ( $borrower, $item, $amount ) = @_;
        my $issue = Koha::Checkouts->find( { itemnumber => $item } );
        UpdateFine(
            {
                issue_id => $issue->issue_id, itemnumber => $item, borrowernumber => $borrower,
                amount   => $amount, due => dt_from_string( $issue->date_due ),
            }
        );
    };
    for my $max ( '', '2.00' ) {
        local $ENV{OVERRIDE_SYSPREF_MaxFine} = $max;
        for my $on_return ( 1, 0 ) {
            local $ENV{OVERRIDE_SYSPREF_CalculateFinesOnReturn} = $on_return;
            for my $late ( -1, 1, 3 ) {
                for my $grown ( 0, 1, 3 ) {
                    for my $paid ( 0, 0.5, 1, 3 ) {
                        next if $paid > $grown || ( $max && $grown > $max );
                        my $borrower = $patron->();
                        my $item     = $lend->( $borrower, $late );
                        $charge->( $borrower, $item, $grown ) if $grown;
                        Koha::Patrons->find($borrower)->account->pay(
                            { amount => $paid, library_id => $code, interface => 'intranet' } )
                            if $paid;
                        AddRenewal( { borrowernumber => $borrower, itemnumber => $item, branch => $code } );
                        my $after = $account->($borrower);
                        $charge->( $borrower, $item, 1 );
                        say join "\t", 'fine', $late, $grown, $paid, $on_return, $max || '-', $after,
                            $account->($borrower);
                    }
                }
            }
        }
    }
    local $ENV{OVERRIDE_SYSPREF_CalculateFinesOnReturn} = 1;
    for my $late ( 0, 1 ) {
        for my $other ( 0, 1 ) {
            my $borrower = $patron->();
            my $item     = $lend->( $borrower, $late  ? 3 : -3 );
            $lend->( $borrower, $other ? 3 : -3 );
            AddUniqueDebarment( { borrowernumber => $borrower, type => 'OVERDUES', comment => 'Ficticia' } );
            AddRenewal( { borrowernumber => $borrower, itemnumber => $item, branch => $code } );
            say join "\t", 'restriction', $late, $other,
                Koha::Patrons->find($borrower)->restrictions->search( { type => 'OVERDUES' } )->count;
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers borrower_debarments biblio biblioitems biblio_metadata items circulation_rules accountlines
    account_offsets statistics action_logs message_queue checkout_renewals);
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + GREATEST((SELECT COALESCE(MAX(issue_id), 0) FROM old_issues),
                                                    (SELECT COALESCE(MAX(issue_id), 0) FROM issues))") );
die $failure if $failure;
