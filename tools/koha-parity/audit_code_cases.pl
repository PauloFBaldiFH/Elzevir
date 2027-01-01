#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records five cases the audit of the code asked for (2026-12-31), in
# `crates/elzevir-store/tests/data/koha-audit-code-cases.tsv`:
#
# - `held`: a hold set aside or on its way whose Item is then withdrawn or made not for loan, and
#   whether the return of another copy is offered to it;
# - `line`: which growing fine a return closes when an old one, of no loan, is on the same Item;
# - `refund`: a lost Item paid, partly given back, and then found, by the age of the payment;
# - `clock`: a loan of 2 hours on the eve of the change of the clocks, moved to the opening;
# - `restriction`: whether a return lifts the restriction for overdues while a late loan of a lost
#   Item is still open, by the preference and by who the branch has an overdue rule for.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable, so
# none is written. Every row is inserted inside one transaction that is undone at the end, notices
# included, so the copy keeps none of them; only the next ids move on. The patrons are fictional
# and have no address, no index is updated and no background job is queued. Run it on the
# disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( AddIssue AddRenewal AddReturn CanBookBeIssued CanBookBeRenewed );
use C4::Context;
use Koha::Biblios;
use Koha::Cache::Memory::Lite;
use Koha::Caches;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use Koha::Patrons;
use DateTime::Format::MySQL;
use DateTime::TimeZone;
use MARC::Record;
use C4::Overdues qw( UpdateFine );
use C4::Reserves qw( AddReserve ModReserveAffect );
use Koha::Account::Lines;
use Koha::Holds;
use Koha::Libraries;
use Koha::Patron::Debarments qw( AddUniqueDebarment DelUniqueDebarment );


my $code   = 'FICTAUDA';
my $away   = 'FICTAUDB';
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
    AllowReturnToBranch               => 'anywhere',
    AutomaticItemReturn               => 0,
    CalculateFinesOnReturn            => 1,
    CircControl                       => 'ItemHomeLibrary',
    ConsiderLibraryHoursInCirculation => 'ignore',
    EnhancedMessagingPreferences      => 0,
    FinesIncludeGracePeriod           => 1,
    HomeOrHoldingBranch               => 'homebranch',
    ManualRenewalPeriodBase           => 'date_due',
    MaxFine                           => '',
    RealTimeHoldsQueue                => 0,
    RenewalSendNotice                 => 0,
    ReturnBeforeExpiry                => 0,
    UnseenRenewals                    => 0,
    finesCalendar                     => 'noFinesWhenClosed',
    finesMode                         => 'production',
    'item-level_itypes'               => 1,
    useDaysMode                       => 'Calendar',
    UseRecalls                        => 0,
    AccountAutoReconcile              => 0,
    MarkLostItemsAsReturned           => '',
    NoRefundOnLostReturnedItemsAge    => '',
    OverdueNoticeCalendar             => 0,
    UpdateNotForLoanStatusOnCheckin   => '',
    WhenLostChargeReplacementFee      => 1,
    WhenLostForgiveFine               => 0,
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;

my $today = dt_from_string();
# A moment as days from today and the hour: `-3 23:59`.
my $told = sub {
    my ($date) = @_;
    return '-' unless $date;
    my $moment = ref $date ? $date->clone : dt_from_string($date);
    my ( $day, $now ) = map { $_->clone->truncate( to => 'day' ) } $moment, $today;
    my $days = $day->delta_days($now)->in_units('days') * ( $day < $now ? -1 : 1 );
    return "$days " . $moment->strftime('%H:%M');
};
my $day = sub {
    my ( $days, $hour, $minute ) = @_;
    return $today->clone->add( days => $days )->set( hour => $hour // 23, minute => $minute // 59, second => 0 );
};
my $fresh = sub { Koha::Cache::Memory::Lite->get_instance->flush };

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/audit_code_cases.pl";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ )
        for $code, $away;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    my $rule = sub {
        my %changed = @_;
        for my $branch ( $code, $away ) {
            Koha::CirculationRules->set_rules(
                { branchcode => $branch, categorycode => $code, itemtype => $code, rules => {%changed} } );
        }
        $fresh->();
    };
    $rule->(
        maxissueqty => 99, issuelength => 14, lengthunit => 'days', renewalsallowed => 5, renewalperiod => 14,
        reservesallowed => 99, holds_per_record => 99, fine => '1.00', chargeperiod => 1,
        chargeperiod_charge_at => 0, firstremind => 0, finedays => 0, overduefinescap => undef,
        cap_fine_to_replacement_price => 0,
    );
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
    my $record = sub { return ( AddBiblio( MARC::Record->new, '' ) )[0] };
    my $item   = sub {
        my ( $biblionumber, %changed ) = @_;
        $number++;
        return Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$number", %changed,
            }
        )->store->get_from_storage;
    };
    my $desk = sub {
        my ($branch) = @_;
        C4::Context->set_userenv(
            $_[1], 'oracle', 0, 'Oracle', 'Oracle', $branch, 'Ficticia', 0, '', '', ''
        );
    };
    my $staff = $patron->()->borrowernumber;
    $desk->( $code, $staff );
    # A loan of 14 days that ends on the day given.
    my $lend = sub {
        my ( $reader, $lent, $due ) = @_;
        AddIssue( $reader, $lent->barcode, $due, undef, $due->clone->subtract( days => 14 ) );
        return Koha::Checkouts->find( { itemnumber => $lent->itemnumber } );
    };

    my $attempt = sub {
        my ( $name, $case ) = @_;
        eval { $case->(); 1 } or do { my $why = $@; $why =~ s/\s+/ /g; say "error\t$name\t" . substr $why, 0, 300 };
    };

    # 1. A hold whose Item leaves circulation.
    say "# held\tstate\tchanged to\tfound\tpriority\tItem\tasked for\treturn of the other copy";
    for my $state (qw( W T )) {
        for my $change ( [ withdrawn => 1 ], [ notforloan => 1 ], [ withdrawn => 0 ] ) {
            my ( $field, $value ) = @$change;
            $attempt->(
                "held $state $field $value",
                sub {
                    my ( $holder, $borrower ) = ( $patron->(), $patron->() );
                    my $biblionumber = $record->();
                    my ( $aside, $second ) = ( $item->($biblionumber), $item->($biblionumber) );
                    my $pickup  = $state eq 'W' ? $code : $away;
                    my $reserve = AddReserve(
                        {
                            branchcode   => $pickup, borrowernumber => $holder->borrowernumber,
                            biblionumber => $biblionumber, priority => 1,
                        }
                    );
                    ModReserveAffect( $aside->itemnumber, $holder->borrowernumber, $state eq 'T', $reserve );
                    if ( $state eq 'T' ) {
                        Koha::Items->find( $aside->itemnumber )
                            ->request_transfer( { to => Koha::Libraries->find($away), reason => 'Reserve' } )->transit;
                    }
                    $lend->( $borrower, $second, $day->(5) );
                    Koha::Items->find( $aside->itemnumber )->set( { $field => $value } )->store;
                    my $told_hold = sub {
                        my $hold = Koha::Holds->find($reserve) or return ( 'gone', '-', '-' );
                        return (
                            $hold->found // 'NULL', $hold->priority,
                            !$hold->itemnumber                           ? 'NULL'
                            : $hold->itemnumber == $aside->itemnumber ? 'first'
                            :                                              'second'
                        );
                    };
                    my @before = $told_hold->();
                    my ( undef, $messages ) = AddReturn( $second->barcode, $code );
                    my $found = $messages->{ResFound};
                    say join "\t", 'held', $state, "$field=$value", @before,
                        $found ? "offered to hold ${\( $found->{reserve_id} == $reserve ? 'this' : 'another' )}" : 'not offered',
                        join( ' ', $told_hold->() ), join( ',', sort keys %$messages ) || '-';
                }
            );
        }
    }

    # 2. The fine a return closes. The old line has no loan; it is older, or newer, than the other.
    say "# line\told line\tbefore the return\tafter it (number, loan of, status, amount, outstanding, in cents)";
    for my $order (qw( older newer none )) {
        $attempt->(
            "line $order",
            sub {
                my $holder = $patron->();
                my $copy   = $item->( $record->() );
                my $old    = sub {
                    $holder->account->add_debit(
                        {
                            amount => 7, type => 'OVERDUE', interface => 'cron', library_id => $code,
                            item_id => $copy->itemnumber,
                        }
                    )->status('UNRETURNED')->store;
                };
                $old->() if $order eq 'older';
                my $loan = $lend->( $holder, $copy, $day->(-4) );
                UpdateFine(
                    {
                        issue_id => $loan->issue_id, itemnumber => $copy->itemnumber,
                        borrowernumber => $holder->borrowernumber, amount => 4, due => $loan->date_due,
                    }
                );
                $old->() if $order eq 'newer';
                my $lines = sub {
                    my @lines = Koha::Account::Lines->search( { borrowernumber => $holder->borrowernumber },
                        { order_by => 'accountlines_id' } )->as_list;
                    my $place = 0;
                    return join ', ', map {
                        join ' ', ++$place, $_->issue_id || $_->old_issue_id ? 'loan' : 'none', $_->status || '-',
                            sprintf( '%.0f', 100 * $_->amount ), sprintf( '%.0f', 100 * $_->amountoutstanding )
                    } @lines;
                };
                my $before = $lines->();
                AddReturn( $copy->barcode, $code );
                say join "\t", 'line', $order, $before, $lines->();
            }
        );
    }

    # 3. A loss paid 80 days ago and, in one case, partly given back 30 days ago.
    say "# refund\tpaid days ago\tgiven back\tgiven back days ago\tlines before it is found\tlines after";
    for my $case ( [ 80, 0, 0 ], [ 80, 20, 30 ], [ 80, 20, 70 ], [ 50, 0, 0 ], [ 50, 20, 30 ] ) {
        my ( $paid_ago, $back, $back_ago ) = @$case;
        for my $settled ( $back ? ( 0, 1 ) : 0 ) {
            $attempt->(
                "refund @$case $settled",
                sub {
                    local $ENV{OVERRIDE_SYSPREF_NoRefundOnLostFinesPaidAge} = 60;
                    Koha::CirculationRules->set_rules( { branchcode => $code, rules => { lostreturn => 'refund' } } );
                    my $holder = $patron->();
                    my $copy   = $item->( $record->(), replacementprice => 45 );
                    $lend->( $holder, $copy, $day->(5) );
                    Koha::Items->find( $copy->itemnumber )->itemlost(1)->store;
                    C4::Circulation::LostItem( $copy->itemnumber, 'moredetail' );
                    my $charge = Koha::Account::Lines->search(
                        { itemnumber => $copy->itemnumber, debit_type_code => 'LOST' } )->next;
                    my $aged = sub {
                        my ( $since, $days ) = @_;
                        $dbh->do(
                            q{UPDATE account_offsets SET created_on = DATE_SUB(created_on, INTERVAL ? DAY)
                              WHERE id > ? AND (debit_id = ? OR credit_id IN
                                (SELECT credit_id FROM (SELECT credit_id FROM account_offsets WHERE debit_id = ?) AS paid))},
                            {}, $days, $since, $charge->accountlines_id, $charge->accountlines_id
                        );
                    };
                    my $last = sub { $dbh->selectrow_array('SELECT COALESCE(MAX(id), 0) FROM account_offsets') };
                    my $since = $last->();
                    $holder->account->pay(
                        { amount => 45, lines => [$charge], library_id => $code, interface => 'intranet' } );
                    $aged->( $since, $paid_ago );
                    if ($back) {
                        $since = $last->();
                        my $payment = Koha::Account::Lines->search(
                            { borrowernumber => $holder->borrowernumber, credit_type_code => 'PAYMENT' } )->next;
                        # The part of the charge given back to the patron, as the page of the account does it.
                        $charge->discard_changes;
                        $charge->reduce(
                            {
                                reduction_type => 'REFUND', amount => $back, staff_id => $staff, interface => 'intranet',
                                branch         => $code,
                            }
                        );
                        if ($settled) {
                            # The money handed over: the credit left of the reduction is paid out.
                            my $credit = Koha::Account::Lines->search(
                                { borrowernumber => $holder->borrowernumber, credit_type_code => 'REFUND' } )->next;
                            $credit->payout(
                                {
                                    payout_type => 'CASH', amount => $back, staff_id => $staff, interface => 'intranet',
                                    branch      => $code,
                                }
                            ) if $credit && $credit->amountoutstanding < 0;
                        }
                        $aged->( $since, $back_ago );
                    }
                    my $lines = sub {
                        my @lines = Koha::Account::Lines->search( { borrowernumber => $holder->borrowernumber },
                            { order_by => 'accountlines_id' } )->as_list;
                        return join ', ', map {
                            join ' ', $_->debit_type_code || $_->credit_type_code, $_->status || '-',
                                sprintf( '%.0f', 100 * $_->amount ), sprintf( '%.0f', 100 * $_->amountoutstanding )
                        } @lines;
                    };
                    my $before = $lines->();
                    $dbh->do( q{UPDATE items SET itemlost_on = DATE_SUB(itemlost_on, INTERVAL ? DAY) WHERE itemnumber = ?},
                        {}, $paid_ago, $copy->itemnumber );
                    Koha::Items->find( $copy->itemnumber )->itemlost(0)->store;
                    say join "\t", 'refund', $paid_ago, $back . ( $settled ? ' paid out' : '' ), $back_ago, $before,
                        $lines->();
                }
            );
        }
    }

    # 4. The clocks. Closed at 17:00 and open at 09:00 every day.
    $dbh->do( q{INSERT INTO library_hours (library_id, day, open_time, close_time) VALUES (?, ?, '09:00', '17:00')},
        {}, $code, $_ )
        for 0 .. 6;
    say "# clock\ttime zone\tuseDaysMode\tlibrary hours\tlent\thours\tdue\tzone of the due date";
    my $reader = $patron->();
    for my $zone ( 'configured', 'America/Sao_Paulo' ) {
        # The zone of this process only: `C4::Context->tz` keeps the one it read first.
        my $named = $zone eq 'configured' ? C4::Context->tz : DateTime::TimeZone->new( name => $zone );
        no warnings 'once';
        local $C4::Context::context->{tz} = $named;
        for my $mode (qw( Calendar Days Datedue Dayweek )) {
            for my $consider (qw( ignore close open )) {
                for my $moment ( '2018-02-17 16:00:00', '2018-11-03 16:00:00', '2018-03-10 16:00:00' ) {
                    $attempt->(
                        "clock $zone $mode $consider $moment",
                        sub {
                            local $ENV{OVERRIDE_SYSPREF_useDaysMode}                       = $mode;
                            local $ENV{OVERRIDE_SYSPREF_ConsiderLibraryHoursInCirculation} = $consider;
                            $rule->( lengthunit => 'hours', issuelength => 2, renewalperiod => 2 );
                            my $start = DateTime::Format::MySQL->parse_datetime($moment);
                            $start->set_time_zone($named);
                            my $due = C4::Circulation::CalcDateDue( $start, $code, $code, $reader );
                            say join "\t", 'clock', $named->name, $mode, $consider,
                                $moment, 2, $due->strftime('%Y-%m-%d %H:%M'), $due->time_zone->name . $due->strftime(' %z');
                        }
                    );
                }
            }
        }
    }

    # 5. The restriction of who had two late loans, one of a lost Item, and returns the other.
    $rule->( lengthunit => 'days', issuelength => 14, renewalperiod => 14 );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $away
    );
    say "# restriction\tpreference\toverdue rules\tother loan\tdays late\trestriction after the return";
    my %rules = (
        'branch restricts at 5'                             => [ [ $code, $code, 5, 1 ] ],
        'default restricts at 5'                            => [ [ q{}, $code, 5, 1 ] ],
        'default restricts at 5, branch only for another'   => [ [ q{}, $code, 5, 1 ], [ $code, $away, 5, 0 ] ],
        'default restricts at 5, branch warns at 5'         => [ [ q{}, $code, 5, 1 ], [ $code, $code, 5, 0 ] ],
        'none restricts'                                    => [ [ $code, $code, 5, 0 ] ],
    );
    for my $removal (qw( when_no_overdue_causing_debarment when_no_overdue )) {
        for my $kind ( sort keys %rules ) {
            for my $other ( 'late', 'late and lost', 'none' ) {
                for my $late ( 3, 8 ) {
                    next if $other eq 'none' && $late == 3;
                    $attempt->(
                        "restriction $removal $kind $other $late",
                        sub {
                            local $ENV{OVERRIDE_SYSPREF_AutoRemoveOverduesRestrictions} = $removal;
                            $dbh->do( q{DELETE FROM overduerules WHERE categorycode IN (?, ?)}, {}, $code, $away );
                            $dbh->do(
                                q{INSERT INTO overduerules (branchcode, categorycode, delay1, debarred1) VALUES (?, ?, ?, ?)},
                                {}, @$_ )
                                for @{ $rules{$kind} };
                            my $holder = $patron->();
                            my ( $back, $kept ) = map { $item->( $record->() ) } 1, 2;
                            $lend->( $holder, $back, $day->(-8) );
                            if ( $other ne 'none' ) {
                                $lend->( $holder, $kept, $day->( -$late ) );
                                # As a claim of return leaves it: lost, with the loan still open.
                                Koha::Items->find( $kept->itemnumber )->itemlost(1)->store if $other eq 'late and lost';
                            }
                            AddUniqueDebarment(
                                { borrowernumber => $holder->borrowernumber, type => 'OVERDUES', comment => 'Ficticio' } );
                            AddReturn( $back->barcode, $code );
                            my $left = Koha::Patrons->find( $holder->borrowernumber )
                                ->restrictions->search( { type => 'OVERDUES' } )->count;
                            my $open = Koha::Checkouts->search( { borrowernumber => $holder->borrowernumber } )->count;
                            say join "\t", 'restriction', $removal, $kind, $other, $other eq 'none' ? '-' : $late,
                                ( $left ? 'stays' : 'lifted' ), "loans still open: $open";
                        }
                    );
                }
            }
        }
    }
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
