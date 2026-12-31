#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the due date of a loan by the hour (`C4::Circulation::CalcDateDue`; evolution roadmap
# item U-03) for each value of `ConsiderLibraryHoursInCirculation` and of `useDaysMode`: a loan
# that ends while open, at the closing time, after it, past the next day, on a closed day, and at
# a branch with no hours. The library is open from 08:00 to 18:00 on Monday to Friday, from 09:00
# to 12:00 on Saturday, and has no hours on Sunday. The Monday is a fixed one, 2027-03-01.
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
use MARC::Record;


my $code   = 'FICTHORA';
my $away   = 'FICTHORB';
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/hourly_loans.pl";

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

    my %hours = ( 0 => [ undef, undef ], 6 => [ '09:00', '12:00' ], map { $_ => [ '08:00', '18:00' ] } 1 .. 5 );
    $dbh->do( q{INSERT INTO library_hours (library_id, day, open_time, close_time) VALUES (?, ?, ?, ?)},
        {}, $code, "$_", @{ $hours{$_} } )
        for sort keys %hours;
    my $closed = sub {
        my ($date) = @_;
        $dbh->do(
            q{INSERT INTO special_holidays (branchcode, day, month, year, isexception, title, description)
              VALUES (?, ?, ?, ?, 0, 'Ficticio', '')}, {}, $code, $date->day, $date->month, $date->year
        );
        Koha::Caches->get_instance->clear_from_cache( $code . '_holidays' );
    };
    my $reader = $patron->();
    say "# hours\tuseDaysMode\tlibrary hours\tbranch\tlent\thours\tdue";
    my $say = sub {
        my ( $mode, $consider, $branch, $moment, $length, $renewal ) = @_;
        local $ENV{OVERRIDE_SYSPREF_useDaysMode}                       = $mode;
        local $ENV{OVERRIDE_SYSPREF_ConsiderLibraryHoursInCirculation} = $consider;
        $rule->( lengthunit => 'hours', issuelength => $length, renewalperiod => $length );
        my $due = C4::Circulation::CalcDateDue( dt_from_string($moment), $code, $branch, $reader, $renewal );
        say join "\t", $renewal ? 'renewal' : 'hours', $mode, $consider, $branch eq $code ? 'with hours' : 'no hours',
            $moment, $length, $due->strftime('%Y-%m-%d %H:%M');
    };
    my @cases = (
        [ '2027-03-01 09:00:00', 2 ],     # ends while open
        [ '2027-03-01 16:00:00', 2 ],     # ends at the closing time
        [ '2027-03-01 17:00:00', 2 ],     # ends after it
        [ '2027-03-01 17:00:00', 15 ],    # ends at the opening of the next day
        [ '2027-03-01 17:00:00', 16 ],    # ends while open the next day
        [ '2027-03-01 09:00:00', 48 ],    # ends two days later
        [ '2027-03-01 19:00:00', 2 ],     # lent after closing
        [ '2027-03-01 07:00:00', 0.5 ],   # not a whole hour, before opening
        [ '2027-03-05 17:00:00', 2 ],     # Friday evening
        [ '2027-03-06 11:00:00', 2 ],     # Saturday, the next day has no hours
        [ '2027-03-07 11:00:00', 2 ],     # Sunday, no hours
        [ '2027-03-03 17:00:00', 2 ],     # the next day is closed
    );
    $closed->( dt_from_string('2027-03-04') );
    for my $mode (qw( Calendar Days Datedue Dayweek )) {
        for my $consider (qw( ignore close open )) {
            $say->( $mode, $consider, $code, @$_ ) for @cases;
        }
    }
    $say->( 'Calendar', $_, $away, '2027-03-01 17:00:00', 2 ) for qw( ignore close open );
    $say->( 'Calendar', $_, $code, '2027-03-01 17:00:00', 2, 1 ) for qw( ignore close open );
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
