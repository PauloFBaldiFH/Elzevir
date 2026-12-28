#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha leaves on a patron's account when a fine that was paid goes down below
# what was paid of it (`Koha::Account::Line::adjust`, docs/specs/circulation/account.md,
# item 5a), in `crates/elzevir-store/tests/data/koha-overpaid-fines-oracle.tsv`.
#
# Each case is a loan due on 2026-12-14 at 23:59 of a fictional patron, with 1.00 a day and
# Sundays closed, and the steps that follow it, in order:
#   fine <amount>    what the daily run brings the growing fine to (`UpdateFine`)
#   pay <amount>     a payment of the fine (`Koha::Account::pay`)
#   writeoff <amount>  a write-off of the fine
#   back <day>       the return, dated on that day of December 2026 at noon (`AddReturn`)
#   void <line>      the void of that line of the account
# The script prints one tab-separated line for each case: its name, its steps, and the lines
# of the account in the order they were made, each with its type, status, amount and what is
# outstanding, in cents.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so none is written. Every row is inserted inside one transaction that is undone
# at the end, so the copy keeps none of them; only the next ids move on. No patron data, and
# nothing is sent: no receipt, no notice, no background job. Run it on the disposable oracle
# only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddReturn );
use C4::Context;
use C4::Overdues qw( UpdateFine );
use Koha::Account::Lines;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTOVER';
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
    CalculateFinesOnBackdate     => 1,
    CalculateFinesOnReturn       => 1,
    CircControl                  => 'ItemHomeLibrary',
    EnhancedMessagingPreferences => 0,
    FinesIncludeGracePeriod      => 1,
    HomeOrHoldingBranch          => 'homebranch',
    MaxFine                      => '',
    RealTimeHoldsQueue           => 0,
    RecordLocalUseOnReturn       => 0,
    RenewAccruingItemWhenPaid    => 0,
    finesCalendar                => 'noFinesWhenClosed',
    finesMode                    => 'production',
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;

my @cases = (
    [ 'paid whole',                  'fine 6.00, pay 6.00, back 18' ],
    [ 'paid whole, not late',        'fine 6.00, pay 6.00, back 12' ],
    [ 'paid in part, still owes',    'fine 6.00, pay 3.00, back 18' ],
    [ 'paid in part, over',          'fine 6.00, pay 3.00, back 16' ],
    [ 'written off whole',           'fine 6.00, writeoff 6.00, back 12' ],
    [ 'written off and paid',        'fine 6.00, writeoff 4.00, pay 2.00, back 15' ],
    [ 'grows again after going down', 'fine 6.00, pay 6.00, fine 3.00, fine 5.00' ],
    [ 'goes down twice',             'fine 6.00, pay 6.00, fine 3.00, back 16' ],
    [ 'goes down twice, let go',     'fine 6.00, writeoff 2.00, pay 4.00, fine 3.00, back 16' ],
    [ 'payment voided afterwards',   'fine 6.00, pay 6.00, back 18, void 2' ],
);

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/overpaid_fines.pl";
say "# case\tsteps\tlines";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    $dbh->do(
        q{INSERT INTO repeatable_holidays (branchcode, weekday, title, description) VALUES (?, 0, 'Domingo', '')},
        {}, $code
    );
    Koha::CirculationRules->set_rules(
        {
            branchcode   => $code,
            categorycode => $code,
            itemtype     => $code,
            rules        => {
                maxissueqty                   => 50,
                issuelength                   => 14,
                lengthunit                    => 'days',
                fine                          => '1.00',
                chargeperiod                  => 1,
                firstremind                   => 0,
                overduefinescap               => undef,
                cap_fine_to_replacement_price => 0,
                finedays                      => 0,
            },
        }
    );
    # The staff member Koha writes beside each payment; it has to exist, so it is fictional too.
    my $staff = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio',
            cardnumber   => "${code}S", dateexpiry => '2099-12-31',
        }
    )->store;
    C4::Context->set_userenv(
        $staff->borrowernumber, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', ''
    );
    my $number = 0;
    for my $case (@cases) {
        my ( $name, $steps ) = @$case;
        $number++;
        my $patron = Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio',
                cardnumber   => "$code$number", dateexpiry => '2099-12-31',
            }
        )->store->get_from_storage;
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        my $item = Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code,
                itype        => $code,         barcode    => "$code$number",
            }
        )->store;
        my $due   = dt_from_string('2026-12-14 23:59:00');
        my $issue = AddIssue( $patron, $item->barcode, $due, undef, dt_from_string('2026-12-01 10:00:00') );
        my $lines = sub {
            Koha::Account::Lines->search(
                { borrowernumber => $patron->borrowernumber },
                { order_by       => 'accountlines_id' }
            )->as_list;
        };
        my $give = sub {
            my ( $type, $amount ) = @_;
            my ($fine) = $lines->();
            $patron->account->pay(
                {
                    amount     => $amount, type => $type, lines => [$fine],
                    library_id => $code,   interface => 'intranet',
                }
            );
        };
        my %step = (
            fine => sub {
                UpdateFine(
                    {
                        issue_id       => $issue->issue_id, itemnumber => $item->itemnumber,
                        borrowernumber => $patron->borrowernumber, amount => $_[0], due => $due,
                    }
                );
            },
            pay      => sub { $give->( 'PAYMENT',  $_[0] ) },
            writeoff => sub { $give->( 'WRITEOFF', $_[0] ) },
            back     => sub { AddReturn( $item->barcode, $code, 0, dt_from_string("2026-12-$_[0] 12:00:00") ) },
            void     => sub { ( $lines->() )[ $_[0] - 1 ]->void( { interface => 'commandline', branch => $code } ) },
        );
        for my $asked ( split /, /, $steps ) {
            my ( $what, $value ) = split / /, $asked;
            $step{$what}->($value);
        }
        say join "\t", $name, $steps, join ', ', map {
            join ' ', $_->debit_type_code // $_->credit_type_code, $_->status || '-',
                sprintf( '%.0f', $_->amount * 100 ), sprintf( '%.0f', $_->amountoutstanding * 100 )
        } $lines->();
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
