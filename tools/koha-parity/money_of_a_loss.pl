#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha gives back when a lost Item is found after its charge was paid, voided,
# discounted or refunded, and what it charges twice around a loss or at the cap on fines
# (docs/specs/circulation/lost-items.md, items 4, 11, 13 and 16; account.md, item 6), in
# `crates/elzevir-store/tests/data/koha-loss-money-oracle.tsv`.
#
# Each case is a loan of a fictional patron, ten days late, of an Item of 45.00 with a
# processing fee of 3.00 and a fine of 1.00 a day, under the settings of the case, and the
# steps that follow, all now:
#   grow <amount>    what the daily run had brought the growing fine to (`UpdateFine`)
#   claim            the patron says it was returned, and is charged (`claim_returned`)
#   lose             the Item is marked lost (`Koha::Item::store` and `LostItem`)
#   pay <amount> <type>, writeoff, discount, refund   of the charge of that type
#   void             the void of the newest payment
#   wait <days>      the Item was lost that many days before
#   shelf            the Item, back on the shelf, is lost again with nobody to charge
#   find             the check-in, with no date given (`AddReturn`)
#   early            the check-in, dated the day before the due date
# The settings are `rule=` for `lostreturn`, `price=`, `cap=` for `MaxFine`, `forgive=` for
# `WhenLostForgiveFine` and `term=` for `NoRefundOnLostReturnedItemsAge`.
# The script prints one tab-separated line for each case: its name, its settings, its steps,
# and the lines of the account in the order they were made, each with its type, status, amount
# and what is outstanding, in cents; `-` is an account with no line, and the status of a
# credit is given only when it is void.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so none is written. Every row is inserted inside one transaction that is undone
# at the end, so the copy keeps none of them; only the next ids move on. No patron data, and
# nothing is sent: no receipt, no notice, no background job. Run it on the disposable oracle
# only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddReturn LostItem );
use C4::Context;
use C4::Overdues qw( UpdateFine );
use Koha::Account::Lines;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTLOSS';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    require Koha::BackgroundJob;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

my %preference = (
    AccountAutoReconcile         => 0,
    AllowReturnToBranch          => 'anywhere',
    AutomaticEmailReceipts       => 0,
    BlockReturnOfLostItems       => 0,
    CalculateFinesOnBackdate     => 1,
    CalculateFinesOnReturn       => 1,
    CircControl                  => 'ItemHomeLibrary',
    ClaimReturnedChargeFee       => 'charge',
    ClaimReturnedLostValue       => 4,
    EnhancedMessagingPreferences => 0,
    FinesIncludeGracePeriod      => 1,
    HomeOrHoldingBranch          => 'homebranch',
    LostChargesControl           => 'ItemHomeLibrary',
    MarkLostItemsAsReturned      => 'moredetail',
    NoRefundOnLostFinesPaidAge   => '',
    RealTimeHoldsQueue           => 0,
    RecordLocalUseOnReturn       => 0,
    RefundLostOnReturnControl    => 'CheckinLibrary',
    RenewAccruingItemWhenPaid    => 0,
    SearchEngine                 => 'Zebra',
    UpdateItemLostStatusWhenPaid     => 0,
    UpdateItemLostStatusWhenWriteoff => 0,
    WhenLostChargeReplacementFee => 1,
    finesCalendar                => 'noFinesWhenClosed',
    finesMode                    => 'production',
    useDefaultReplacementCost    => 0,
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;

my @cases = (
    [ 'paid',                               '',          'lose, pay 45.00 LOST, find' ],
    [ 'paid, void and paid again',          '',          'lose, pay 45.00 LOST, void, pay 45.00 LOST, find' ],
    [ 'paid, void and written off',         '',          'lose, pay 45.00 LOST, void, writeoff 45.00 LOST, find' ],
    [ 'fee paid, void and paid again',      '',          'lose, pay 3.00 PROCESSING, void, pay 3.00 PROCESSING, find' ],
    [ 'discounted whole',                   '',          'lose, discount 45.00 LOST, find' ],
    [ 'discounted in part and paid',        '',          'lose, discount 20.00 LOST, pay 25.00 LOST, find' ],
    [ 'paid and refunded before',           '',          'lose, pay 45.00 LOST, refund 45.00 LOST, find' ],
    [ 'paid and refunded in part',          '',          'lose, pay 45.00 LOST, refund 10.00 LOST, find' ],
    [ 'no price, claimed and then lost',    'price=0',   'claim, lose' ],
    [ 'fine at the cap, back in time',      'cap=5.00',  'grow 5.00, early' ],
    [ 'fine charged when found',            'rule=charge', 'grow 8.00, lose, find' ],
    [ 'fine charged when found, paid',      'rule=charge', 'grow 8.00, lose, pay 8.00 OVERDUE, find' ],
    [ 'fine charged when found, forgiven',  'rule=charge forgive=1', 'grow 8.00, lose, find' ],
    [ 'back after the term, lost again',    'term=30',   'lose, wait 72, find, shelf, wait 2, find' ],
    [ 'no refund by the rule, lost again',  'rule=0',    'lose, find, rule refund, shelf, find' ],
);

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/money_of_a_loss.pl";
say "# case\tsettings\tsteps\tlines";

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
            branchcode => $code, categorycode => $code, itemtype => $code,
            rules      => {
                maxissueqty => 50, issuelength => 14, lengthunit => 'days', fine => '1.00', chargeperiod => 1,
                chargeperiod_charge_at => 0, firstremind => 0, finedays => 0, overduefinescap => undef,
                cap_fine_to_replacement_price => 0,
            },
        }
    );
    Koha::CirculationRules->set_rules(
        { branchcode => $code, itemtype => $code, rules => { lost_item_processing_fee => 3 } } );
    my $rule = sub {
        Koha::CirculationRules->set_rules( { branchcode => $code, rules => { lostreturn => $_[0] } } );
    };
    my $number = 0;
    my $person = sub {
        $number++;
        return Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio',
                cardnumber   => "$code$number", dateexpiry => '2099-12-31',
            }
        )->store->get_from_storage;
    };
    # The staff member Koha writes beside each payment has to exist, so it is fictional too.
    my $staff = $person->()->borrowernumber;
    C4::Context->set_userenv( $staff, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    for my $case (@cases) {
        my ( $name, $settings, $steps ) = @$case;
        my %set = ( rule => 'refund', price => 45, cap => '', forgive => 0, term => '', map { split /=/ } split / /, $settings );
        local $ENV{OVERRIDE_SYSPREF_MaxFine}                        = $set{cap};
        local $ENV{OVERRIDE_SYSPREF_WhenLostForgiveFine}            = $set{forgive};
        local $ENV{OVERRIDE_SYSPREF_NoRefundOnLostReturnedItemsAge} = $set{term};
        $rule->( $set{rule} );
        my $patron = $person->();
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        my $itemnumber = Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$number", replacementprice => $set{price} || undef,
            }
        )->store->itemnumber;
        my $barcode = "$code$number";
        my $now     = dt_from_string();
        my $due     = $now->clone->subtract( days => 10 )->set( hour => 23, minute => 59, second => 0 );
        my $issue   = AddIssue( $patron, $barcode, $due, undef, $now->clone->subtract( days => 24 ) );
        my $lines   = sub {
            Koha::Account::Lines->search(
                { borrowernumber => $patron->borrowernumber },
                { order_by       => 'accountlines_id' }
            )->as_list;
        };
        my $charge = sub {
            my ($type) = @_;
            return ( grep { ( $_->debit_type_code // '' ) eq $type } $lines->() )[-1];
        };
        my $give = sub {
            my ( $type, $amount, $of ) = @_;
            $patron->account->pay(
                {
                    amount     => $amount, type => $type, lines => [ $charge->($of) ],
                    library_id => $code,   interface => 'intranet',
                }
            );
        };
        my $reduce = sub {
            my ( $type, $amount, $of ) = @_;
            $charge->($of)->reduce(
                {
                    reduction_type => $type,  amount => $amount, staff_id => $staff,
                    interface      => 'intranet', branch => $code,
                }
            );
        };
        my %step = (
            grow => sub {
                UpdateFine(
                    {
                        issue_id       => $issue->issue_id, itemnumber => $itemnumber,
                        borrowernumber => $patron->borrowernumber, amount => $_[0], due => $due,
                    }
                );
            },
            claim => sub {
                Koha::Checkouts->find( $issue->issue_id )->claim_returned( { created_by => $staff } );
            },
            lose => sub {
                Koha::Items->find($itemnumber)->itemlost(1)->store;
                LostItem( $itemnumber, 'moredetail' );
            },
            shelf    => sub { Koha::Items->find($itemnumber)->itemlost(1)->store },
            pay      => sub { $give->( 'PAYMENT',  @_ ) },
            writeoff => sub { $give->( 'WRITEOFF', @_ ) },
            discount => sub { $reduce->( 'DISCOUNT', @_ ) },
            refund   => sub { $reduce->( 'REFUND',   @_ ) },
            void     => sub {
                my @paid = grep { ( $_->credit_type_code // '' ) eq 'PAYMENT' } $lines->();
                $paid[-1]->void( { interface => 'intranet', staff_id => $staff, branch => $code } );
            },
            wait => sub {
                $dbh->do( q{UPDATE items SET itemlost_on = DATE_SUB(itemlost_on, INTERVAL ? DAY) WHERE itemnumber = ?},
                    {}, $_[0], $itemnumber );
            },
            rule  => $rule,
            find  => sub { AddReturn( $barcode, $code ) },
            early => sub { AddReturn( $barcode, $code, 0, $due->clone->subtract( days => 1 ) ) },
        );
        for my $asked ( split /, /, $steps ) {
            my ( $what, @values ) = split / /, $asked;
            $step{$what}->(@values);
        }
        say join "\t", $name, $settings || '-', $steps, join( ', ', map {
            my $status = $_->status || '-';
            $status = '-' if $_->credit_type_code && $status ne 'VOID';
            join ' ', $_->debit_type_code // $_->credit_type_code, $status,
                sprintf( '%.0f', $_->amount * 100 ), sprintf( '%.0f', $_->amountoutstanding * 100 )
        } $lines->() ) || '-';
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
