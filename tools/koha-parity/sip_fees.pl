#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's SIP2 server answers about the fee of a loan and of a renewal (messages
# `11` and `29`), by what the terminal says the patron accepted (`BO`), for the evolution
# roadmap item W2-33 (docs/specs/circulation/sip2.md, items 26a and 28b), in
# `crates/elzevir/tests/data/koha-sip2-fees-oracle.tsv`. It calls `C4::SIP::ILS::checkout` and
# `C4::SIP::ILS::renew`, as Koha's server does.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so no preference is written; the search engine and the holds queue are given too,
# so no job is queued outside the transaction. Two fictional branches, a patron category, an
# item type, patrons, a record and its Items are inserted inside one transaction that is
# undone at the end, and the next ids are put back. No patron data. Run it on the disposable
# oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( AddIssue );
use C4::Context;
use C4::SIP::ILS;
use Koha::Cache::Memory::Lite;
use Koha::Database;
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

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                   = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}             = 0;
local $ENV{OVERRIDE_SYSPREF_CircControl}                    = 'ItemHomeLibrary';
local $ENV{OVERRIDE_SYSPREF_HomeOrHoldingBranch}            = 'homebranch';
local $ENV{OVERRIDE_SYSPREF_IndependentBranches}            = 0;
local $ENV{OVERRIDE_SYSPREF_ManualRenewalPeriodBase}        = 'date_due';
local $ENV{OVERRIDE_SYSPREF_UnseenRenewals}                 = 0;
local $ENV{OVERRIDE_SYSPREF_RenewalSendNotice}              = 0;
local $ENV{OVERRIDE_SYSPREF_AllFinesNeedOverride}           = 0;
local $ENV{OVERRIDE_SYSPREF_noissuescharge}                 = 5;
local $ENV{OVERRIDE_SYSPREF_FineNoRenewals}                 = 100;
local $ENV{OVERRIDE_SYSPREF_RentalFeesCheckoutConfirmation} = 0;
local $ENV{OVERRIDE_SYSPREF_IssuingInProcess}               = 0;
local $ENV{OVERRIDE_SYSPREF_useDaysMode}                    = 'Days';

# The branch of the Items, whose rules lend them, and the branch of the terminal.
my ( $home, $desk ) = ( 'FICTSPF1', 'FICTSPF2' );
my $code   = 'FICTSPF';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/sip_fees.pl";
say "# message\tthe loan\tfixed\tdaily\tdiscount at the terminal\tRentalFeesCheckoutConfirmation\tBO\tmade\tBT\tBV\tAF\tdebits";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ )
        for $home, $desk;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    my $rule = sub {
        my ( $branch, $name, $value ) = @_;
        $dbh->do(
            q{DELETE FROM circulation_rules
              WHERE branchcode = ? AND categorycode = ? AND itemtype = ? AND rule_name = ?}, {}, $branch, $code,
            $code, $name
        );
        $dbh->do(
            q{INSERT INTO circulation_rules (branchcode, categorycode, itemtype, rule_name, rule_value)
              VALUES (?, ?, ?, ?, ?)}, {}, $branch, $code, $code, $name, $value
        ) if defined $value;
        # Koha keeps the rules it read for the rest of the process.
        Koha::Cache::Memory::Lite->flush;
    };
    $rule->( $home, $_->[0], $_->[1] )
        for [ issuelength => 5 ], [ lengthunit => 'days' ], [ renewalperiod => 3 ];
    C4::Context->interface('sip');
    my $terminal = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $desk, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store->borrowernumber;
    C4::Context->set_userenv( $terminal, 'oracle', $code, 'Oracle', 'Oracle', $desk, 'Ficticia', 0, '', '', '' );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $ils = C4::SIP::ILS->new( { id => $desk, implementation => 'ILS', policy => { checkout => 'true', renewal => 'true' } } );
    my $number = 0;

    # One case, with a patron and an Item of its own.
    my $case = sub {
        my ( $message, $loan, $fixed, $daily, $discount, $asks, $ack ) = @_;
        $number++;
        my $card   = "$code$number";
        my $patron = Koha::Patron->new(
            {
                categorycode => $code, branchcode => $home, surname => 'Ficticio', cardnumber => $card,
                dateexpiry   => '2099-12-31',
            }
        )->store->get_from_storage;
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $home, holdingbranch => $home, itype => $code,
                barcode      => $card,
            }
        )->store;
        $dbh->do( 'UPDATE itemtypes SET rentalcharge = 0, rentalcharge_daily = 0 WHERE itemtype = ?', {}, $code );
        $rule->( $home, 'maxissueqty', $loan eq 'too_many' ? 0 : 99 );
        $rule->( $home, 'renewalsallowed', $loan eq 'no_renewals' ? 0 : 5 );
        AddIssue( $patron, $card ) if $loan eq 'theirs' || $loan eq 'no_renewals';
        $dbh->do( 'UPDATE itemtypes SET rentalcharge = ?, rentalcharge_daily = ? WHERE itemtype = ?',
            {}, $fixed, $daily, $code );
        $rule->( $desk, 'rentaldiscount', $discount );
        local $ENV{OVERRIDE_SYSPREF_RentalFeesCheckoutConfirmation} = $asks;
        my $sent = $ack eq '-' ? undef : $ack;
        my $done = $message eq 'checkout'
            ? $ils->checkout( $card, $card, 'N', $sent, {} )
            : $ils->renew( $card, undef, $card, undef, 'N', undef, 'N', undef, $sent );
        my $made   = $message eq 'checkout' ? $done->ok : $done->renewal_ok;
        my $debits = $dbh->selectall_arrayref(
            'SELECT debit_type_code, amount, branchcode FROM accountlines WHERE borrowernumber = ? ORDER BY accountlines_id',
            {}, $patron->borrowernumber
        );
        say join "\t", $message, $loan, $fixed, $daily, $discount // 'none', $asks, $ack, $made ? 'yes' : 'no',
            $done->fee_amount ? ( $done->sip_fee_type, $done->fee_amount ) : ( '-', '-' ),
            $done->screen_msg || '-',
            join( ' ', map { "$_->[0]:" . ( $_->[1] + 0 ) . ( $_->[2] eq $desk ? ':desk' : ':other' ) } @$debits ) || '-';
    };
    for my $fixed ( 0, '2.00' ) {
        for my $daily ( 0, '0.30' ) {
            for my $asks ( 0, 1 ) {
                $case->( 'checkout', 'free', $fixed, $daily, undef, $asks, $_ ) for '-', 'N', 'Y', 'X';
            }
        }
    }
    for my $loan (qw( theirs no_renewals too_many )) {
        for my $asks ( 0, 1 ) {
            $case->( 'checkout', $loan, '2.00', 0, undef, $asks, $_ ) for 'N', 'Y';
        }
        $case->( 'checkout', $loan, 0, 0, undef, 0, 'N' );
    }
    for my $loan (qw( theirs no_renewals )) {
        for my $daily ( 0, '0.30' ) {
            $case->( 'renewal', $loan, '2.00', $daily, undef, 0, $_ ) for '-', 'N', 'Y', 'X';
        }
        $case->( 'renewal', $loan, 0, '0.30', undef, 1, 'N' );
    }
    for my $discount ( 50, 100 ) {
        $case->( 'checkout', 'free',   '2.25', 0, $discount, 0, $_ ) for 'N', 'Y';
        $case->( 'renewal',  'theirs', '2.25', 0, $discount, 0, $_ ) for 'N', 'Y';
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items accountlines account_offsets
    circulation_rules action_logs statistics message_queue);
die $failure if $failure;
