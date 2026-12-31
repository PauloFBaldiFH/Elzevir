#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with a recall (`Koha::Recalls`; ADR 0042; evolution roadmap item H-01a):
#
# - `due`: the due date of the loan after `add_recall`, for the interval of the rule, the due date
#   before it and the branch the recall is collected at;
# - `allowed`: whether `can_be_recalled` answers yes, in each condition;
# - `queue`: who a returned Item is found for when a hold came first and a recall after it;
# - `renewal`: what `CanBookBeRenewed` answers to the patron who has the Item;
# - `checkout`: what `CanBookBeIssued` says to who recalled and to another patron;
# - `cancelled`: the due date and the renewal once the recall is cancelled;
# - `overdue`: when a recall is seen as late, and `fine`: what a late loan of 4 days is charged,
#   by the state of the recall, the fine of the rule and the cap;
# - `shelf`: the last day to collect it, by the rule and by the preference.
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
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;
use C4::Overdues qw( CalcFine );
use C4::Reserves qw( AddReserve CheckReserves );
use Koha::Recalls;

my $code   = 'FICTRECL';
my $away   = 'FICTRECB';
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
    RecallsLog            => 0,
    RecallsMaxPickUpDelay => 7,
    UseRecalls            => 1,
    CalculateFinesOnReturn => 0,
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/recalls.pl";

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

    my $free = sub {
        $rule->(
            recalls_allowed          => 10,    recalls_per_record  => 5,     on_shelf_recalls  => 'any',
            recall_due_date_interval => undef, recall_overdue_fine => undef, recall_shelf_time => undef,
        );
    };
    $free->();
    my $recall = sub {
        my ( $reader, $recalled, %changed ) = @_;
        my ( $made, $interval, $date ) = Koha::Recalls->add_recall(
            {
                patron => $reader, biblio => Koha::Biblios->find( $recalled->biblionumber ), branchcode => $code,
                item   => $recalled, interface => 'INTRANET', %changed,
            }
        );
        return $made;
    };
    my $loan = sub { return Koha::Checkouts->find( { itemnumber => $_[0]->itemnumber } ) };
    my $found = sub {
        my ( $value, %names ) = @_;
        return 'none' unless $value;
        return $names{$value} // 'other';
    };

    say "# due\tinterval of the rule\tdue before\tcollected at\tinterval at the other branch\tdue after\trenewals";
    for my $case (
        [ undef, 12, 23, 59, $code, undef ], [ 0,  12, 23, 59, $code, undef ], [ 3, 12, 23, 59, $code, undef ],
        [ 3,     12, 14, 30, $code, undef ], [ 3,  3,  23, 59, $code, undef ], [ 3, 2,  23, 59, $code, undef ],
        [ 3,     3,  0,  1,  $code, undef ], [ 20, 12, 23, 59, $code, undef ], [ 3, -2, 23, 59, $code, undef ],
        [ 3,     12, 23, 59, $away, 6 ],
        )
    {
        my ( $interval, $days, $hour, $minute, $branch, $other ) = @$case;
        $rule->( recall_due_date_interval => $interval );
        Koha::CirculationRules->set_rule(
            {
                branchcode => $away, categorycode => $code, itemtype => $code,
                rule_name  => 'recall_due_date_interval', rule_value => $other
            }
        ) if defined $other;
        $fresh->();
        my $lent   = $item->( $record->() );
        my $before = $day->( $days, $hour, $minute );
        $lend->( $patron->(), $lent, $before );
        $recall->( $patron->(), $lent, branchcode => $branch );
        my $after = $loan->($lent);
        say join "\t", 'due', $interval // '-', $told->($before), $branch eq $code ? 'home' : 'other', $other // '-',
            $told->( $after->date_due ), $after->renewals_count;
    }
    $free->();
    {
        # Two copies of one record out, recalled by the record: which loan is shortened?
        $rule->( recall_due_date_interval => 3 );
        my $title = $record->();
        my @both  = map { $item->($title) } 1 .. 2;
        $lend->( $patron->(), $both[0], $day->(12) );
        $lend->( $patron->(), $both[1], $day->(9) );
        for my $times ( 1, 2 ) {
            $recall->( $patron->(), $both[0], item => undef );
            say join "\t", 'due of two copies, any copy', "recalls $times",
                map { $told->( $loan->($_)->date_due ) } @both;
        }
        $free->();
    }

    say "# allowed\tcase\tthis Item\tany of the record";
    my $allowed = sub {
        my ( $case, $changed, $setup ) = @_;
        $free->();
        $rule->(%$changed);
        my $title  = $record->();
        my $lent   = $item->($title);
        my $reader = $patron->();
        my $holder = $patron->();
        $lend->( $holder, $lent, $day->(12) ) unless $case eq 'on the shelf';
        my $asks = $setup ? $setup->( $reader, $holder, $lent, $title ) || $reader : $reader;
        $fresh->();
        my @answers = map { $_ ? 'yes' : 'no' } (
            scalar( Koha::Items->find( $lent->itemnumber )->can_be_recalled( { patron => $asks } ) ),
            scalar( Koha::Biblios->find($title)->can_be_recalled( { patron => $asks } ) )
        );
        say join "\t", 'allowed', $case, @answers;
    };
    $allowed->( 'on loan', {} );
    $allowed->( 'on the shelf', {} );
    $allowed->( 'no rule of recalls', { recalls_allowed => undef } );
    $allowed->( 'recalls allowed 0', { recalls_allowed => 0 } );
    $allowed->( 'no rule per record', { recalls_per_record => undef } );
    $allowed->( 'another copy on the shelf, any', {}, sub { $item->( $_[3] ); 0 } );
    $allowed->( 'another copy on the shelf, all', { on_shelf_recalls => 'all' }, sub { $item->( $_[3] ); 0 } );
    $allowed->( 'every copy out, all', { on_shelf_recalls => 'all' } );
    $allowed->( 'own loan', {}, sub { $_[1] } );
    $allowed->( 'already recalled by the same patron', {}, sub { $recall->( $_[0], $_[2] ); 0 } );
    $allowed->( 'already recalled by another patron', {}, sub { $recall->( $patron->(), $_[2] ); 0 } );
    $allowed->(
        'already held by the same patron', {},
        sub {
            AddReserve(
                {
                    branchcode   => $code, borrowernumber => $_[0]->borrowernumber, biblionumber => $_[3],
                    priority     => 1,     itemnumber     => $_[2]->itemnumber,
                }
            );
            0;
        }
    );
    $allowed->(
        'limit of the patron reached', { recalls_allowed => 1 },
        sub {
            my $other = $item->( $record->() );
            $lend->( $patron->(), $other, $day->(12) );
            $recall->( $_[0], $other );
            0;
        }
    );
    $allowed->( 'lost', {}, sub { $_[2]->itemlost(1)->store( { skip_record_index => 1 } ); 0 } );
    $allowed->( 'not for loan', {}, sub { $_[2]->notforloan(1)->store( { skip_record_index => 1 } ); 0 } );
    $free->();

    say "# queue\trecall is of\thold set aside\trecall found for\thold found for\tnext hold";
    for my $level (qw( item record )) {
        my $title = $record->();
        my $lent  = $item->($title);
        my ( $holder, $first, $second ) = map { $patron->() } 1 .. 3;
        my %names = ( $first->borrowernumber => 'hold', $second->borrowernumber => 'recall' );
        $lend->( $holder, $lent, $day->(12) );
        AddReserve(
            { branchcode => $code, borrowernumber => $first->borrowernumber, biblionumber => $title, priority => 1 } );
        $recall->( $second, $lent, $level eq 'item' ? () : ( item => undef ) );
        my ( $done, $messages ) = AddReturn( $lent->barcode, $code );
        my ( $status, $next ) = CheckReserves( Koha::Items->find( $lent->itemnumber ) );
        say join "\t", 'queue', $level, $done ? 'returned' : 'refused',
            $found->( $messages->{RecallFound} && $messages->{RecallFound}->patron_id,       %names ),
            $found->( $messages->{ResFound}    && $messages->{ResFound}->{borrowernumber}, %names ),
            $found->( $next                    && $next->{borrowernumber},                 %names );
    }

    say "# renewal\tcase\tanswer\treason";
    my $renewal = sub {
        my ( $case, $reader, $kept ) = @_;
        $fresh->();
        my ( $may, $why ) = CanBookBeRenewed( $reader, $kept );
        say join "\t", 'renewal', $case, $may ? 'yes' : 'no', $why // '-';
    };
    {
        my $title  = $record->();
        my @both   = map { $item->($title) } 1 .. 2;
        my @reader = map { $patron->() } 1 .. 2;
        $lend->( $reader[$_], $both[$_], $day->( 12 - $_ ) ) for 0, 1;
        $renewal->( 'before the recall', $reader[0], $loan->( $both[0] ) );
        my $made = $recall->( $patron->(), $both[0] );
        $renewal->( 'the Item is recalled',         $reader[0], $loan->( $both[0] ) );
        $renewal->( 'another copy is recalled',     $reader[1], $loan->( $both[1] ) );
        my $due = $told->( $loan->( $both[0] )->date_due );
        $made->set_cancelled;
        $renewal->( 'the recall was cancelled', $reader[0], $loan->( $both[0] ) );
        say "# cancelled\tdue with the recall\tdue once cancelled";
        say join "\t", 'cancelled', $due, $told->( $loan->( $both[0] )->date_due );
        $made = $recall->( $patron->(), $both[0], item => undef );
        $renewal->( 'the record is recalled, first copy',  $reader[0], $loan->( $both[0] ) );
        $renewal->( 'the record is recalled, second copy', $reader[1], $loan->( $both[1] ) );
        AddReturn( $both[1]->barcode, $code );
        $made->set_waiting( { item => $both[1], expirationdate => $made->calc_expirationdate } );
        $renewal->( 'the record is recalled and another copy waits', $reader[0], $loan->( $both[0] ) );
    }

    say "# checkout\tstate\twho\trefused\tasks\ttells";
    {
        my $lent = $item->( $record->() );
        my ( $holder, $asks, $other ) = map { $patron->() } 1 .. 3;
        $lend->( $holder, $lent, $day->(12) );
        my $made = $recall->( $asks, $lent );
        AddReturn( $lent->barcode, $code );
        my $say = sub {
            my ($state) = @_;
            for my $who ( [ 'who recalled', $asks ], [ 'another patron', $other ] ) {
                $fresh->();
                my ( $refused, $confirm, $alerts, $tells ) =
                    CanBookBeIssued( $who->[1], $lent->barcode, undef, undef, undef, {} );
                say join "\t", 'checkout', $state, $who->[0],
                    map { join( ' ', sort keys %{ $_ // {} } ) || '-' } $refused, $confirm, $tells;
            }
        };
        $say->('requested');
        $made->set_waiting( { item => $lent, expirationdate => $made->calc_expirationdate } );
        $say->('waiting');
        $made->update( { status => 'in_transit' } );
        $say->('in transit');
        $made->update( { status => 'waiting' } );
        # As the desk page does, which passes the recall it found.
        AddIssue( $asks, $lent->barcode, $day->(14), undef, undef, undef, { recall_id => $made->id } );
        say join "\t", 'checkout', 'after the loan', 'state of the recall', Koha::Recalls->find( $made->id )->status;
    }

    say "# overdue\tdue\tlate";
    for my $due ( [ 0, 0, 1 ], [ 0, 23, 59 ], [ -1, 23, 59 ] ) {
        my $lent = $item->( $record->() );
        $lend->( $patron->(), $lent, $day->(@$due) );
        my $made = $recall->( $patron->(), $lent );
        say join "\t", 'overdue', $told->( $day->(@$due) ), $made->should_be_overdue ? 'yes' : 'no';
    }

    say "# fine\tstate of the recall\trecall is of\tloan\tfine of the recall\tcap\tamount";
    for my $case (
        [ 'none',      'item',   'recalled', '3.00', undef ], [ 'requested', 'item',   'recalled', '3.00', undef ],
        [ 'overdue',   'item',   'recalled', '3.00', undef ], [ 'overdue',   'item',   'recalled', undef,  undef ],
        [ 'overdue',   'item',   'recalled', '0.50', undef ], [ 'overdue',   'item',   'recalled', '3.00', '5.00' ],
        [ 'overdue',   'item',   'sibling',  '3.00', undef ], [ 'overdue',   'record', 'recalled', '3.00', undef ],
        [ 'cancelled', 'item',   'recalled', '3.00', undef ], [ 'waiting',   'item',   'recalled', '3.00', undef ],
        )
    {
        my ( $state, $level, $which, $fine, $cap ) = @$case;
        $rule->( recall_overdue_fine => $fine, overduefinescap => $cap );
        my $title = $record->();
        my @both  = map { $item->($title) } 1 .. 2;
        $lend->( $patron->(), $_, $day->(-4) ) for @both;
        if ( $state ne 'none' ) {
            my $made = $recall->( $patron->(), $both[0], $level eq 'item' ? () : ( item => undef ) );
            $made->update( { status => $state } );
        }
        my $late = $both[ $which eq 'sibling' ? 1 : 0 ];
        my ($amount) = CalcFine( $late->unblessed, $code, $code, dt_from_string( $loan->($late)->date_due ), $today );
        say join "\t", 'fine', $state, $level, $which, $fine // '-', $cap // '-', sprintf '%.2f', $amount // 0;
    }
    $rule->( overduefinescap => undef );
    $free->();

    say "# shelf\tshelf time of the rule\tlast day";
    for my $days ( undef, 0, 3 ) {
        $rule->( recall_shelf_time => $days );
        my $lent = $item->( $record->() );
        $lend->( $patron->(), $lent, $day->(12) );
        my $last = $recall->( $patron->(), $lent )->calc_expirationdate;
        say join "\t", 'shelf', $days // '-', ( split / /, $told->($last) )[0];
    }
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
