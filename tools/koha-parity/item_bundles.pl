#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with an Item bundle (`Koha::Item::add_to_bundle`; evolution roadmap item
# W7-13): what may enter one, what a loan, a hold and a return of a piece by itself answer, what
# the pieces become when the bundle is lent and returned, and what taking a piece out asks. The
# count of the pieces at the return is code of the page (`circ/returns.pl`) and is not run here.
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
use C4::Reserves qw( AddReserve CanItemBeReserved );
use Scalar::Util qw( blessed );

my $code   = 'FICTBUND';
my $away   = 'FICTBUNB';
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
    BundleLostValue              => 5,
    BundleNotLoanValue           => 3,
    UseRecalls                   => 0,
    WhenLostChargeReplacementFee => 1,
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/item_bundles.pl";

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

    my $try = sub {
        my ($act) = @_;
        $fresh->();
        my $answer = eval { $schema->txn_do( sub { $act->() } ); 1 };
        return $answer ? 'made' : blessed $@ ? ref $@ : 'refused';
    };
    my $again = sub { return Koha::Items->find( $_[0]->itemnumber ) };
    my $kit   = sub {
        my $title = $record->();
        my ( $box, @pieces ) = map { $item->( $title, replacementprice => '10.00' ) } 1 .. 3;
        $box->add_to_bundle($_) for @pieces;
        return map { $again->($_) } $box, @pieces;
    };

    say "# enter\tcase\tanswer";
    {
        my ( $box, $piece ) = $kit->();
        my ( $other, $inside ) = $kit->();
        my $new = sub { return $item->( $record->() ) };
        say join "\t", 'enter', 'an Item of another record', $try->( sub { $box->add_to_bundle( $new->() ) } );
        say join "\t", 'enter', 'itself', $try->( sub { my $one = $new->(); $one->add_to_bundle($one) } );
        say join "\t", 'enter', 'another bundle', $try->( sub { $box->add_to_bundle($other) } );
        say join "\t", 'enter', 'a piece of another bundle', $try->( sub { $box->add_to_bundle($inside) } );
        say join "\t", 'enter', 'into a piece', $try->( sub { $piece->add_to_bundle( $new->() ) } );
        my $out = $new->();
        $lend->( $patron->(), $out, $day->(12) );
        say join "\t", 'enter', 'an Item on loan', $try->( sub { $box->add_to_bundle( $again->($out) ) } );
        my $held = $new->();
        AddReserve(
            {
                branchcode   => $code, borrowernumber => $patron->()->borrowernumber,
                biblionumber => $held->biblionumber, priority => 1, itemnumber => $held->itemnumber,
            }
        );
        say join "\t", 'enter', 'an Item on hold', $try->( sub { $box->add_to_bundle( $again->($held) ) } );
        $lend->( $patron->(), $box, $day->(12) );
        say join "\t", 'enter', 'into a bundle on loan', $try->( sub { $again->($box)->add_to_bundle( $new->() ) } );
        say join "\t", 'enter', 'out of a bundle on loan', $try->( sub { $again->($piece)->remove_from_bundle } );
    }

    say "# piece\tcase\tnot for loan\tlost\ton loan\tdue";
    my $state = sub {
        my ( $case, $of ) = @_;
        my $now  = $again->($of);
        my $loan = Koha::Checkouts->find( { itemnumber => $of->itemnumber } );
        say join "\t", 'piece', $case, $now->notforloan, $now->itemlost, $loan ? 'yes' : 'no', $now->onloan ? 'yes' : 'no';
    };
    {
        my ( $box, $piece ) = $kit->();
        $state->( 'in the bundle', $piece );
        $lend->( $patron->(), $box, $day->(12) );
        $state->( 'the bundle is lent', $piece );
        my ( $done, $messages ) = AddReturn( $box->barcode, $code );
        $state->( 'the bundle is returned', $piece );
        say join "\t", 'return', 'the bundle', $done ? 'yes' : 'no', join( ' ', sort keys %$messages ) || '-';
        ( $done, $messages ) = AddReturn( $piece->barcode, $code );
        say join "\t", 'return', 'a piece by itself', $done ? 'yes' : 'no', join( ' ', sort keys %$messages ) || '-';
        $again->($piece)->remove_from_bundle;
        $state->( 'taken out', $piece );
    }

    say "# loan\tcase\trefused\tasks";
    {
        my ( $box, $piece ) = $kit->();
        for my $case ( [ 'the bundle', $box ], [ 'a piece by itself', $piece ] ) {
            $fresh->();
            my ( $refused, $confirm ) = CanBookBeIssued( $patron->(), $case->[1]->barcode, undef, undef, undef, {} );
            say join "\t", 'loan', $case->[0], map { join( ' ', sort keys %{ $_ // {} } ) || '-' } $refused, $confirm;
            say join "\t", 'hold', $case->[0], CanItemBeReserved( $patron->(), $case->[1], $code )->{status};
        }
        $again->($piece)->itemlost(5)->store;
        $fresh->();
        my ( $refused, $confirm, $alerts, $tells ) =
            CanBookBeIssued( $patron->(), $box->barcode, undef, undef, undef, {} );
        say join "\t", 'loan', 'the bundle with a lost piece',
            map { join( ' ', sort keys %{ $_ // {} } ) || '-' } $refused, $confirm, $alerts, $tells;
    }
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
