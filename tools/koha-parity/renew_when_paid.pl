#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which loans Koha renews when their overdue fine is paid (`RenewAccruingItemWhenPaid`;
# evolution roadmap item W2-28), in `crates/elzevir-store/tests/data/koha-renew-when-paid-oracle.tsv`
# (docs/specs/circulation/renewal.md, item 6c).
#
# Each case is one patron with one or two loans two days late, `a` and `b`, whose fines the
# daily run brought to 2.00 each, or to 1.00 when the run of today is still missing. The
# columns are: the preference, `FineNoRenewals`, `FineNoRenewalsIncludeCredits`, the fine of
# each loan before (`-` for no such loan), the kind of credit, its amount, which debits it
# names, and what stops the renewal (`hold` on the Item of `a`, `count` for no renewals
# left, `closed` for a fine of `a` already closed by a return state). Then what Koha did:
# the outcome of each renewal in order (`a:ok`, `a:<refusal>`), and the account, line by
# line, as `loan:amount/outstanding/status`.
#
# The fine is 1.00 a day with no grace and no closed days, and a renewal counts from now.
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable,
# so no preference is written. The fictional branch, patron category, Item type, patrons,
# records, Items and rule are inserted inside one transaction that is undone at the end, and
# the next ids are put back. No patron data. Run it on the disposable oracle only, feeding it
# to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio      qw( AddBiblio );
use C4::Overdues    qw( UpdateFine );
use Koha::Account::Lines;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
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
local $ENV{OVERRIDE_SYSPREF_CalculateFinesOnReturn}  = 1;
local $ENV{OVERRIDE_SYSPREF_MaxFine}                 = '';
local $ENV{OVERRIDE_SYSPREF_OverduesBlockRenewing}   = 'allow';
local $ENV{OVERRIDE_SYSPREF_RestrictionBlockRenewing} = 0;
local $ENV{OVERRIDE_SYSPREF_AutomaticEmailReceipts}  = 0;
local $ENV{OVERRIDE_SYSPREF_RequirePaymentType}      = 0;
local $ENV{OVERRIDE_SYSPREF_UseRecalls}              = 0;
local $ENV{OVERRIDE_SYSPREF_RenewAccruingItemInOpac} = 0;

my $code   = 'FICTPAID';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/renew_when_paid.pl";
say "# when paid\tlimit\tcredits count\ta\tb\tkind\tamount\tnamed\tstopped by\toutcomes\taccount";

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
    my $rules = sub {
        my ($allowed) = @_;
        Koha::CirculationRules->set_rules(
            {
                branchcode => $code, categorycode => $code, itemtype => undef,
                rules      => { renewalsallowed => $allowed },
            }
        );
    };
    my $case = sub {
        my ( $on, $limit, $credits, $fine_a, $fine_b, $kind, $amount, $named, $stopped ) = @_;
        local $ENV{OVERRIDE_SYSPREF_RenewAccruingItemWhenPaid}    = $on;
        local $ENV{OVERRIDE_SYSPREF_FineNoRenewals}               = $limit;
        local $ENV{OVERRIDE_SYSPREF_FineNoRenewalsIncludeCredits} = $credits;
        $rules->( $stopped eq 'count' ? 0 : 5 );
        my $borrower = $patron->();
        my %item;
        for ( [ a => $fine_a ], [ b => $fine_b ] ) {
            my ( $name, $fine ) = @$_;
            next if $fine eq '-';
            $item{$name} = $lend->( $borrower, 2 );
            $charge->( $borrower, $item{$name}, $fine );
        }
        my %name = reverse %item;
        if ( $stopped eq 'hold' ) {
            my $other = $patron->();
            $dbh->do(
                q{INSERT INTO reserves (borrowernumber, reservedate, biblionumber, itemnumber, branchcode, priority, item_level_hold)
                  VALUES (?, ?, ?, ?, ?, 1, 1)}, {}, $other, dt_from_string->subtract( days => 1 )->ymd,
                $biblionumber, $item{a}, $code
            );
        }
        $dbh->do( q{UPDATE accountlines SET status = 'RETURNED' WHERE borrowernumber = ? AND itemnumber = ?},
            {}, $borrower, $item{a} )
            if $stopped eq 'closed';
        my $account = Koha::Patrons->find($borrower)->account;
        my @named   = map { Koha::Account::Lines->search( { borrowernumber => $borrower, itemnumber => $item{$_} } )->next }
            $named eq '-' ? () : split //, $named;
        my @outcomes;
        if ( $kind eq 'RECONCILE' ) {
            $account->add_credit( { amount => $amount, type => 'CREDIT', interface => 'intranet', library_id => $code } );
            $account->reconcile_balance;
        } else {
            my $paid = $account->pay(
                {
                    amount => $amount, type => $kind, library_id => $code, interface => 'intranet',
                    ( @named ? ( lines => \@named ) : () ),
                }
            );
            @outcomes = map { $name{ $_->{itemnumber} } . ':' . ( $_->{success} ? 'ok' : $_->{error} ) }
                @{ $paid->{renew_result} };
        }
        my @lines = map {
            sprintf '%s:%.2f/%.2f/%s', $_->itemnumber ? $name{ $_->itemnumber } : 'credit', $_->amount,
                $_->amountoutstanding, $_->status // ''
        } Koha::Account::Lines->search( { borrowernumber => $borrower }, { order_by => 'accountlines_id' } )->as_list;
        say join "\t", $on, $limit, $credits, $fine_a, $fine_b, $kind, $amount, $named, $stopped,
            $kind eq 'RECONCILE' ? '?' : join( ';', @outcomes ) || '-', join( ';', @lines );
        $dbh->do( q{DELETE FROM reserves WHERE biblionumber = ?}, {}, $biblionumber );
    };
    for my $on ( 0, 1 ) {
        for my $kind (qw( PAYMENT WRITEOFF RECONCILE )) {
            $case->( $on, 100, 1, 2, '-', $kind, 2, '-', '-' );
            $case->( $on, 100, 1, 2, '-', $kind, 1, '-', '-' );
            $case->( $on, 100, 1, 1, '-', $kind, 1, '-', '-' );
            $case->( $on, 100, 1, 2, 2,   $kind, 4, '-', '-' );
            $case->( $on, 100, 1, 2, 2,   $kind, 3, '-', '-' );
        }
    }
    for my $credits ( 1, 0 ) {
        for my $limit ( 1, 3 ) {
            for my $kind (qw( PAYMENT WRITEOFF RECONCILE )) {
                $case->( 1, $limit, $credits, 2, 2, $kind, 4, '-', '-' );
                $case->( 1, $limit, $credits, 2, 2, $kind, 2, '-', '-' );
            }
            $case->( 1, $limit, $credits, 2, 2, 'PAYMENT', 2, 'b',  '-' );
            $case->( 1, $limit, $credits, 2, 2, 'PAYMENT', 4, 'ba', '-' );
        }
    }
    $case->( 1, 100, 1, 2, 2, 'PAYMENT', 4, '-', $_ ) for qw( hold count closed );
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers borrower_debarments biblio biblioitems biblio_metadata items circulation_rules accountlines
    account_offsets statistics action_logs message_queue checkout_renewals);
$dbh->do( "ALTER TABLE reserves AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + GREATEST((SELECT COALESCE(MAX(reserve_id), 0) FROM old_reserves),
                                                    (SELECT COALESCE(MAX(reserve_id), 0) FROM reserves))") );
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + GREATEST((SELECT COALESCE(MAX(issue_id), 0) FROM old_issues),
                                                    (SELECT COALESCE(MAX(issue_id), 0) FROM issues))") );
die $failure if $failure;
