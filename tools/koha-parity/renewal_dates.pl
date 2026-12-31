#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the due dates Koha gives at a checkout and at a renewal where they fall in the past or
# give the patron nothing (docs/specs/circulation/checkout.md, item 34a;
# docs/specs/circulation/renewal.md, items 5a, 5b and 6b; automatic-renewal.md, item 5):
#
# - `checkout`: with a hard due date so many days from today and each way of comparing it, the
#   due date `CanBookBeIssued` finds and whether it asks to confirm it (`INVALID_DATE`);
# - `renewal`: a loan of 14 days due so many days ago, or to come, renewed by `AddRenewal` from
#   the due date or from now, for a renewal period and with or without a hard due date: the new
#   due date, the renewals counted, and the fines of the account;
# - `automatic`: `GetSoonestRenewDate` of an automatic renewal with and without "No automatic
#   renewal before", for both values of `NoRenewalBeforePrecision`;
# - `restriction`: whether the restriction of an overdue notice is there after the renewal of
#   the only late loan, for each value of `AutoRemoveOverduesRestrictions`.
#
# Dates are written as days from today and the time: `-3 23:59`. A line of the account is
# `amount/status`, and `-` is an account with no overdue fine. The fine is 1.00 a day with no
# grace, and no day is closed.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable, so
# none is written. Every row is inserted inside one transaction that is undone at the end, so the
# copy keeps none of them; only the next ids move on. No patron data, and nothing is sent: no
# notice, no background job. Run it on the disposable oracle only, feeding it to
# `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( AddIssue AddRenewal CanBookBeIssued GetSoonestRenewDate );
use C4::Context;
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

my $code   = 'FICTDATE';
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
    AutoRemoveOverduesRestrictions => 'no',
    CalculateFinesOnReturn         => 1,
    CircControl                    => 'ItemHomeLibrary',
    EnhancedMessagingPreferences   => 0,
    FinesIncludeGracePeriod        => 1,
    HomeOrHoldingBranch            => 'homebranch',
    ManualRenewalPeriodBase        => 'date_due',
    MaxFine                        => '',
    NoRenewalBeforePrecision       => 'exact_time',
    RealTimeHoldsQueue             => 0,
    RenewalSendNotice              => 0,
    ReturnBeforeExpiry             => 0,
    UnseenRenewals                 => 0,
    finesCalendar                  => 'noFinesWhenClosed',
    finesMode                      => 'production',
    useDaysMode                    => 'Calendar',
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;

my $today = dt_from_string();
my $told  = sub {
    my ($date) = @_;
    return '-' unless $date;
    my $moment = ref $date ? $date->clone : dt_from_string($date);
    my $days   = $moment->clone->truncate( to => 'day' )->delta_days( $today->clone->truncate( to => 'day' ) )
        ->in_units('days');
    $days = -$days if DateTime->compare( $moment->clone->truncate( to => 'day' ), $today->clone->truncate( to => 'day' ) ) < 0;
    return "$days " . $moment->strftime('%H:%M');
};
my $day = sub { return $today->clone->add( days => $_[0] ) };

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/renewal_dates.pl";
say "# checkout\thard due date\tcompare\tdue\tasks";
say "# renewal\tdue\tbase\tperiod\thard due date\tnew due\trenewals\tfines";
say "# automatic\tnoautorenewalbefore\tNoRenewalBeforePrecision\tsoonest";
say "# restriction\tAutoRemoveOverduesRestrictions\tstays";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    my $rule = sub {
        my %changed = @_;
        Koha::CirculationRules->set_rules(
            { branchcode => $code, categorycode => $code, itemtype => $code, rules => \%changed } );
    };
    $rule->(
        maxissueqty => 99, issuelength => 14, lengthunit => 'days', renewalsallowed => 5, renewalperiod => 14,
        fine => '1.00', chargeperiod => 1, chargeperiod_charge_at => 0, firstremind => 0, finedays => 0,
        overduefinescap => undef, cap_fine_to_replacement_price => 0,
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
        )->store->get_from_storage;
    };
    # A renewal keeps who made it, so the staff account is a patron of the transaction too.
    C4::Context->set_userenv(
        $patron->()->borrowernumber, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', ''
    );
    my $item = sub {
        $number++;
        return Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$number",
            }
        )->store->get_from_storage;
    };
    my $hard = sub {
        my ( $days, $compare ) = @_;
        $rule->(
            hardduedate        => defined $days ? $day->($days)->ymd : undef,
            hardduedatecompare => defined $days ? $compare           : undef,
        );
    };
    # A loan made 14 days before the day it is due, and that renews itself when asked to.
    my $lend = sub {
        my ( $reader, $due, $automatic ) = @_;
        my $lent = $item->();
        my $date = $day->($due)->set( hour => 23, minute => 59, second => 0 );
        AddIssue(
            $reader, $lent->barcode, $date, undef, $date->clone->subtract( days => 14 ), undef,
            { auto_renew => $automatic }
        );
        return $lent;
    };
    my $renew = sub {
        my ( $reader, $lent ) = @_;
        AddRenewal(
            { borrowernumber => $reader->borrowernumber, itemnumber => $lent->itemnumber, branch => $code } );
        return Koha::Checkouts->find( { itemnumber => $lent->itemnumber } );
    };

    for my $case ( [ -30, 0 ], [ -30, -1 ], [ -30, 1 ], [ 5, 0 ], [ 5, -1 ] ) {
        my ( $days, $compare ) = @$case;
        $hard->( $days, $compare );
        my ( $impossible, $confirm, $alerts, $messages ) =
            CanBookBeIssued( $patron->(), $item->()->barcode, undef, undef, undef, {} );
        my $asks = $confirm->{INVALID_DATE} // $impossible->{INVALID_DATE};
        say join "\t", 'checkout', $days, $compare, $told->($asks), $asks ? 'yes' : 'no';
    }

    for my $case (
        [ -19, 'date_due', 7,     undef ],
        [ -3,  'date_due', 7,     undef ],
        [ -19, 'now',      7,     undef ],
        [ 6,   'now',      3,     undef ],
        [ 6,   'date_due', undef, undef ],
        [ 6,   'date_due', 7,     6 ],
        [ -10, 'date_due', 7,     -10 ],
        )
    {
        my ( $due, $base, $period, $until ) = @$case;
        local $ENV{OVERRIDE_SYSPREF_ManualRenewalPeriodBase} = $base;
        $rule->( renewalperiod => $period );
        $hard->();
        my $reader = $patron->();
        my $lent   = $lend->( $reader, $due );
        $hard->( $until, -1 ) if defined $until;
        my $loan  = $renew->( $reader, $lent );
        my @lines = map { sprintf '%.2f/%s', $_->amount, $_->status // '' } Koha::Account::Lines->search(
            { borrowernumber => $reader->borrowernumber, debit_type_code => 'OVERDUE' },
            { order_by       => 'accountlines_id' }
        )->as_list;
        say join "\t", 'renewal', $due, $base, $period // '-', $until // '-', $told->( $loan->date_due ),
            $loan->renewals_count, @lines ? join( ';', @lines ) : '-';
    }
    $hard->();
    $rule->( renewalperiod => 7 );

    for my $before ( undef, 0, 3 ) {
        for my $precision (qw( exact_time date )) {
            local $ENV{OVERRIDE_SYSPREF_NoRenewalBeforePrecision} = $precision;
            $rule->( noautorenewalbefore => $before );
            my $reader = $patron->();
            my $lent   = $lend->( $reader, 6, 1 );
            my $loan   = Koha::Checkouts->find( { itemnumber => $lent->itemnumber } );
            say join "\t", 'automatic', $before // '-', $precision, $told->( GetSoonestRenewDate( $reader, $loan, 1 ) );
        }
    }

    for my $end (qw( no when_no_overdue when_no_overdue_causing_debarment )) {
        local $ENV{OVERRIDE_SYSPREF_AutoRemoveOverduesRestrictions} = $end;
        local $ENV{OVERRIDE_SYSPREF_ManualRenewalPeriodBase}        = 'now';
        my $reader = $patron->();
        my $lent   = $lend->( $reader, -2 );
        AddUniqueDebarment( { borrowernumber => $reader->borrowernumber, type => 'OVERDUES', comment => 'Ficticio' } );
        $renew->( $reader, $lent );
        my $stays = Koha::Patrons->find( $reader->borrowernumber )
            ->restrictions->search( { type => 'OVERDUES' } )->count;
        say join "\t", 'restriction', $end, $stays ? 'yes' : 'no';
    }
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
