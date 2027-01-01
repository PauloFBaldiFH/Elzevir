#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with a booking of an Item for given days (`Koha::Booking`; ADR 0042;
# evolution roadmap item H-01b):
#
# - `clash`: whether a booking may be made over another one, over a loan, or with a second copy;
# - `any`: which Item a booking of the record without a chosen Item takes;
# - `checkout`: what `CanBookBeIssued` says for a loan of 14 days, by when the booking begins, who
#   made it and the days of preparation of the rule;
# - `after`: the state of the booking once `AddIssue` lends the Item;
# - `renewal`: what `CanBookBeRenewed` answers when a booking falls in the new period.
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
use Koha::Booking;
use Koha::Bookings;
use Koha::ItemTypes;
use Scalar::Util qw( blessed );

my $code   = 'FICTBOOK';
my $away   = 'FICTBOOB';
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
    UseRecalls => 0,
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/bookings.pl";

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

    $dbh->do( q{UPDATE itemtypes SET bookable = 1 WHERE itemtype = ?}, {}, $code );
    my $book = sub {
        my ( $reader, $title, $booked, $from, $to ) = @_;
        $fresh->();
        my $made = eval {
            $schema->txn_do(
                sub {
                    Koha::Booking->new(
                        {
                            patron_id  => $reader->borrowernumber, biblio_id => $title, pickup_library_id => $code,
                            item_id    => $booked ? $booked->itemnumber : undef,
                            start_date => $day->( $from, 0, 0 ), end_date => $day->($to),
                        }
                    )->store;
                }
            );
        };
        return ( $made, $made ? 'made' : blessed $@ ? ref $@ : "$@" );
    };

    say "# clash\tcase\tanswer";
    for my $case (
        [ 'same days',              5,  9 ],  [ 'ends on the first day',   2, 5 ],
        [ 'ends the day before',    2,  4 ],  [ 'begins on the last day',  9, 12 ],
        [ 'begins the day after',   10, 12 ], [ 'inside',                  6, 7 ],
        [ 'around',                 2,  12 ],
        )
    {
        my ( $name, $from, $to ) = @$case;
        my $title = $record->();
        my $only  = $item->($title);
        $book->( $patron->(), $title, $only, 5, 9 );
        say join "\t", 'clash', $name, ( $book->( $patron->(), $title, $only, $from, $to ) )[1];
    }
    for my $case ( [ 'on loan until that day', 5 ], [ 'on loan until the day before', 4 ], [ 'on loan until later', 8 ] ) {
        my $title = $record->();
        my $only  = $item->($title);
        $lend->( $patron->(), $only, $day->( $case->[1] ) );
        say join "\t", 'clash', $case->[0], ( $book->( $patron->(), $title, $only, 5, 9 ) )[1];
    }
    {
        my $title = $record->();
        my ( $first, $second ) = map { $item->($title) } 1 .. 2;
        $book->( $patron->(), $title, $first, 5, 9 );
        say join "\t", 'clash', 'the other copy, same days', ( $book->( $patron->(), $title, $second, 5, 9 ) )[1];
        my $reader = $patron->();
        my $other  = $record->();
        my @both   = map { $item->($other) } 1 .. 2;
        $book->( $reader, $other, $both[0], 5, 9 );
        say join "\t", 'clash', 'the same patron, the other copy', ( $book->( $reader, $other, $both[1], 5, 9 ) )[1];
        say join "\t", 'clash', 'in the past', ( $book->( $patron->(), $other, $both[0], -9, -5 ) )[1];
        say join "\t", 'clash', 'ends before it begins', ( $book->( $patron->(), $other, $both[0], 40, 30 ) )[1];
        my $still = $record->();
        my $fixed = $item->( $still, bookable => 0 );
        say join "\t", 'clash', 'an Item that is not for booking', ( $book->( $patron->(), $still, $fixed, 5, 9 ) )[1];
    }

    say "# any\tcase\tanswer";
    {
        my $title = $record->();
        my @three = map { $item->($title) } 1 .. 3;
        $book->( $patron->(), $title, $three[0], 12, 14 );
        $book->( $patron->(), $title, $three[1], 30, 34 );
        $book->( $patron->(), $title, $three[2], 20, 24 );
        for my $times ( 1 .. 4 ) {
            my ( $made, $answer ) = $book->( $patron->(), $title, undef, 5, 9 );
            my ($which) = $made ? grep { $three[ $_ - 1 ]->itemnumber == $made->item_id } 1 .. 3 : ();
            say join "\t", 'any', "next bookings on days 12, 30 and 20, booking $times", $which // $answer;
        }
    }

    say "# checkout\tbooking begins\tbooking ends\tpreparation\twho\trefused\tasks\talerts";
    for my $case (
        [ 5,  9,  undef, 'another' ], [ 5,  9,  undef, 'own' ], [ -1, 3,  undef, 'another' ], [ -1, 3, undef, 'own' ],
        [ 14, 18, undef, 'another' ], [ 15, 18, undef, 'another' ], [ 16, 18, 2, 'another' ], [ 17, 18, 2, 'another' ],
        [ 0,  3,  undef, 'own' ],
        )
    {
        my ( $from, $to, $lead, $who ) = @$case;
        Koha::CirculationRules->set_rule(
            { branchcode => undef, itemtype => $code, rule_name => 'bookings_lead_period', rule_value => $lead } );
        my $title = $record->();
        my $only  = $item->($title);
        my ( $booker, $other ) = map { $patron->() } 1 .. 2;
        $book->( $booker, $title, $only, $from, $to );
        $fresh->();
        my ( $refused, $confirm, $alerts ) =
            CanBookBeIssued( $who eq 'own' ? $booker : $other, $only->barcode, undef, undef, undef, {} );
        say join "\t", 'checkout', $from, $to, $lead // '-', $who,
            map { join( ' ', sort keys %{ $_ // {} } ) || '-' } $refused, $confirm, $alerts;
    }
    Koha::CirculationRules->set_rule(
        { branchcode => undef, itemtype => $code, rule_name => 'bookings_lead_period', rule_value => undef } );

    say "# after\tbooking begins\tloan ends\twho\tstate of the booking\tthe loan keeps it";
    for my $case ( [ 0, 4, 'own' ], [ 5, 9, 'own' ], [ 5, 9, 'another' ], [ 5, 4, 'another' ], [ -1, 9, 'another' ] ) {
        my ( $from, $due, $who ) = @$case;
        my $title = $record->();
        my $only  = $item->($title);
        my ( $booker, $other ) = map { $patron->() } 1 .. 2;
        my ($made) = $book->( $booker, $title, $only, $from, $from + 4 );
        $fresh->();
        AddIssue( $who eq 'own' ? $booker : $other, $only->barcode, $day->($due) );
        my $loan = Koha::Checkouts->find( { itemnumber => $only->itemnumber } );
        say join "\t", 'after', $from, $due, $who, Koha::Bookings->find( $made->booking_id )->status,
            $loan->booking_id ? 'yes' : 'no';
    }

    say "# renewal\tdue\tbooking begins\twho\tanswer\treason";
    for my $case ( [ 3, 10, 'another' ], [ 3, 10, 'own' ], [ 3, 17, 'another' ], [ 3, 18, 'another' ] ) {
        my ( $due, $from, $who ) = @$case;
        my $title = $record->();
        my $only  = $item->($title);
        my ( $reader, $other ) = map { $patron->() } 1 .. 2;
        my $kept = $lend->( $reader, $only, $day->($due) );
        $book->( $who eq 'own' ? $reader : $other, $title, $only, $from, $from + 4 );
        $fresh->();
        my ( $may, $why ) = CanBookBeRenewed( $reader, $kept );
        say join "\t", 'renewal', $due, $from, $who, $may ? 'yes' : 'no', $why // '-';
    }
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
