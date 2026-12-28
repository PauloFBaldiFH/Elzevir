#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with a fine the daily run had grown when the delay is worth less, or
# nothing, later on: closed days recorded after the fact, a longer grace period, a rule with
# no fine (docs/specs/circulation/account.md, items 5 and 5b), in
# `crates/elzevir-store/tests/data/koha-fines-worth-nothing-oracle.tsv`.
#
# Each case is a loan of a fictional patron, due at 23:59 so many days ago, with 1.00 a day
# and one day of grace unless a step says otherwise, and the steps that follow, all now:
#   run              the daily run: `CalcFine`, and `UpdateFine` when it is above zero, as
#                    `misc/cronjobs/fines.pl` does, which is not run itself because it reads
#                    every overdue loan of the library
#   close <days>     that many days after the due date are recorded as closed
#   week             the fine is for each week from now on, with no grace
#   grace <days>     the grace period of the rule from now on
#   fine <amount>    the fine of the rule from now on
#   pay <amount>, writeoff <amount>  a payment and a write-off of the fine
#   back             the return, with no date given (`AddReturn`)
#   renew            the renewal (`AddRenewal`)
# The script prints one tab-separated line for each case: its name, the days late, its steps,
# and the lines of the account in the order they were made, each with its type, status, amount
# and what is outstanding, in cents; `-` is an account with no line.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so none is written. Every row is inserted inside one transaction that is undone
# at the end, so the copy keeps none of them; only the next ids move on. The closed days
# Koha keeps in its cache are those of the fictional branches, and are cleared at the end. No
# patron data, and nothing is sent: no receipt, no notice, no background job. Run it on the
# disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddRenewal AddReturn );
use C4::Context;
use C4::Overdues qw( CalcFine UpdateFine );
use Koha::Account::Lines;
use Koha::Caches;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTZERO';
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
    ManualRenewalPeriodBase      => 'now',
    MaxFine                      => '',
    RealTimeHoldsQueue           => 0,
    RecordLocalUseOnReturn       => 0,
    RenewAccruingItemWhenPaid    => 0,
    RenewalSendNotice            => 0,
    UnseenRenewals               => 0,
    finesCalendar                => 'noFinesWhenClosed',
    finesMode                    => 'production',
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;

my @cases = (
    [ 'closed days, nothing left',        4, 'run, close 3, back' ],
    [ 'closed days, something left',      4, 'run, close 2, back' ],
    [ 'by the week, closed days',         8, 'week, run, close 2, back' ],
    [ 'longer grace',                     4, 'run, grace 5, back' ],
    [ 'no fine in the rule any more',     4, 'run, fine 0, back' ],
    [ 'paid whole',                       4, 'run, pay 4.00, close 3, back' ],
    [ 'paid in part',                     4, 'run, pay 1.00, close 3, back' ],
    [ 'written off',                      4, 'run, writeoff 4.00, close 3, back' ],
    [ 'nothing had grown',                4, 'close 3, back' ],
    [ 'the daily run again',              4, 'run, close 3, run' ],
    [ 'the daily run again, and back',    4, 'run, close 3, run, back' ],
    [ 'the daily run again, something left', 4, 'run, close 2, run' ],
    [ 'the daily run again, paid',        4, 'run, pay 4.00, close 3, run' ],
    [ 'renewed, nothing left',            4, 'run, close 3, renew' ],
    [ 'renewed, something left',          4, 'run, close 2, renew' ],
    [ 'renewed, paid',                    4, 'run, pay 4.00, close 3, renew' ],
);

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/fines_worth_nothing.pl";
say "# case\tdays late\tsteps\tlines";

my @branches;
$schema->storage->txn_begin;
eval {
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    my $number = 0;
    for my $case (@cases) {
        my ( $name, $late, $steps ) = @$case;
        $number++;
        # A branch for each case, so that the closed days and the rule of one touch no other.
        my $branch = sprintf 'FICTZ%02d', $number;
        push @branches, $branch;
        $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $branch );
        my $rule = sub {
            my %changed = @_;
            Koha::CirculationRules->set_rules(
                { branchcode => $branch, categorycode => $code, itemtype => $code, rules => \%changed } );
        };
        $rule->(
            maxissueqty => 50, issuelength => 14, lengthunit => 'days', renewalsallowed => 5, renewalperiod => 14,
            fine => '1.00', chargeperiod => 1, chargeperiod_charge_at => 0, firstremind => 1, finedays => 0,
            overduefinescap => undef, cap_fine_to_replacement_price => 0,
        );
        my $patron = sub {
            return Koha::Patron->new(
                {
                    categorycode => $code, branchcode => $branch, surname => 'Ficticio',
                    cardnumber   => "$branch$_[0]", dateexpiry => '2099-12-31',
                }
            )->store->get_from_storage;
        };
        # The staff member Koha writes beside each payment has to exist, so it is fictional too.
        C4::Context->set_userenv(
            $patron->('S')->borrowernumber, 'oracle', 0, 'Oracle', 'Oracle', $branch, 'Ficticia', 0, '', '', ''
        );
        my $reader = $patron->('R');
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        my $item = Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $branch, holdingbranch => $branch,
                itype        => $code,         barcode    => $branch,
            }
        )->store;
        my $now   = dt_from_string();
        my $due   = $now->clone->subtract( days => $late )->set( hour => 23, minute => 59, second => 0 );
        my $lent  = $now->clone->subtract( days => $late + 14 );
        my $issue = AddIssue( $reader, $item->barcode, $due, undef, $lent );
        my $lines = sub {
            Koha::Account::Lines->search(
                { borrowernumber => $reader->borrowernumber },
                { order_by       => 'accountlines_id' }
            )->as_list;
        };
        my $give = sub {
            my ( $type, $amount ) = @_;
            my ($fine) = $lines->();
            $reader->account->pay(
                {
                    amount     => $amount, type => $type, lines => [$fine],
                    library_id => $branch, interface => 'intranet',
                }
            );
        };
        my %step = (
            run => sub {
                my ($amount) = CalcFine( $item->unblessed, $code, $branch, $due, dt_from_string() );
                return unless $amount && $amount > 0;
                UpdateFine(
                    {
                        issue_id       => $issue->issue_id, itemnumber => $item->itemnumber,
                        borrowernumber => $reader->borrowernumber, amount => $amount, due => $due,
                    }
                );
            },
            close => sub {
                for my $after ( 1 .. $_[0] ) {
                    my $day = $due->clone->add( days => $after );
                    $dbh->do(
                        q{INSERT INTO special_holidays (branchcode, day, month, year, isexception, title, description)
                          VALUES (?, ?, ?, ?, 0, 'Fechado', '')}, {}, $branch, $day->day, $day->month, $day->year
                    );
                }
                # As C4::Calendar does after a change.
                Koha::Caches->get_instance->clear_from_cache("${branch}_holidays");
            },
            week     => sub { $rule->( chargeperiod => 7, firstremind => 0 ) },
            grace    => sub { $rule->( firstremind  => $_[0] ) },
            fine     => sub { $rule->( fine         => $_[0] ) },
            pay      => sub { $give->( 'PAYMENT',  $_[0] ) },
            writeoff => sub { $give->( 'WRITEOFF', $_[0] ) },
            back     => sub { AddReturn( $item->barcode, $branch ) },
            renew    => sub {
                AddRenewal(
                    {
                        borrowernumber => $reader->borrowernumber, itemnumber => $item->itemnumber, branch => $branch
                    }
                );
            },
        );
        for my $asked ( split /, /, $steps ) {
            my ( $what, $value ) = split / /, $asked;
            $step{$what}->($value);
        }
        say join "\t", $name, $late, $steps, join( ', ', map {
            join ' ', $_->debit_type_code // $_->credit_type_code, $_->status || '-',
                sprintf( '%.0f', $_->amount * 100 ), sprintf( '%.0f', $_->amountoutstanding * 100 )
        } $lines->() ) || '-';
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
Koha::Caches->get_instance->clear_from_cache("${_}_holidays") for @branches;
die $failure if $failure;
