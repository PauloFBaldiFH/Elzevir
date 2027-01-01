#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with a hold of a volume (`EnableItemGroups`, `Koha::Biblio::ItemGroup`;
# evolution roadmap item W7-14): which Item answers a hold of a group, what an Item of no group
# answers, how the hold stands in the queue of the record, and what becomes of it when the group
# is deleted or its last Item goes.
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
use C4::Reserves   qw( AddReserve CalculatePriority CanItemBeReserved CheckReserves );
use Koha::Biblio::ItemGroup;
use Koha::Biblio::ItemGroups;
use Koha::Holds;

my $code   = 'FICTVOLU';
my $away   = 'FICTVOLB';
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
    EnableItemGroups => 1,
    UseRecalls       => 0,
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/volume_holds.pl";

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

    my $group = sub {
        my ( $title, $name, @of ) = @_;
        my $made = Koha::Biblio::ItemGroup->new( { biblio_id => $title, description => $name } )->store;
        $made->add_item( { item_id => $_->itemnumber } ) for @of;
        return $made;
    };
    my $hold = sub {
        my ( $reader, $title, $made ) = @_;
        my $id = AddReserve(
            {
                branchcode => $code, borrowernumber => $reader->borrowernumber, biblionumber => $title,
                priority   => CalculatePriority($title), item_group_id => $made ? $made->id : undef,
            }
        );
        return Koha::Holds->find($id);
    };
    my $answers = sub {
        my ( $of, %names ) = @_;
        $fresh->();
        my ( $status, $next ) = CheckReserves( Koha::Items->find( $of->itemnumber ) );
        return $next ? $names{ $next->{borrowernumber} } // 'other' : 'none';
    };

    say "# volume\tcase\tItem of volume 1\tItem of volume 2\tItem of no volume";
    for my $order ( [qw( 2 1 any )], [qw( any 1 2 )], [qw( 1 )], [qw( 2 )] ) {
        my $title = $record->();
        my ( $first, $second, $loose ) = map { $item->($title) } 1 .. 3;
        my %of = ( 1 => $group->( $title, 'Ficticio 1', $first ), 2 => $group->( $title, 'Ficticio 2', $second ) );
        my %names;
        for my $which (@$order) {
            my $reader = $patron->();
            $names{ $reader->borrowernumber } = "hold of $which";
            $hold->( $reader, $title, $of{$which} );
        }
        say join "\t", 'volume', "holds of @$order", map { $answers->( $_, %names ) } $first, $second, $loose;
    }

    say "# gone\tcase\thold kept\tvolume of the hold\tthe other Item answers";
    for my $case ( 'the group is deleted', 'the last Item is deleted' ) {
        my $title = $record->();
        my ( $first, $other ) = map { $item->($title) } 1 .. 2;
        my $made   = $group->( $title, 'Ficticio 1', $first );
        my $reader = $patron->();
        my $kept   = $hold->( $reader, $title, $made );
        if   ( $case eq 'the group is deleted' ) { $made->delete }
        else                                     { Koha::Items->find( $first->itemnumber )->delete }
        my $now = Koha::Holds->find( $kept->reserve_id );
        say join "\t", 'gone', $case, $now ? 'yes' : 'no', $now && $now->item_group_id ? 'yes' : 'no',
            $answers->( $other, $reader->borrowernumber => 'the hold' );
    }

    say "# moved\tcase\tanswer";
    {
        my $title = $record->();
        my $first = $item->($title);
        my ( $one, $two ) = map { $group->( $title, "Ficticio $_" ) } 1 .. 2;
        $one->add_item( { item_id => $first->itemnumber } );
        my $twice = eval { $schema->txn_do( sub { $two->add_item( { item_id => $first->itemnumber } ) } ); 1 };
        say join "\t", 'moved', 'one Item in two groups', $twice ? 'made' : 'refused';
        my $alien = $item->( $record->() );
        my $wrong = eval { $schema->txn_do( sub { $two->add_item( { item_id => $alien->itemnumber } ) } ); 1 };
        say join "\t", 'moved', 'an Item of another record', $wrong ? 'made' : 'refused';
    }

    say "# limit\tcase\tanswer";
    {
        my $title = $record->();
        my @both  = map { $item->($title) } 1 .. 2;
        my $made  = $group->( $title, 'Ficticio 1', $both[0] );
        $rule->( holds_per_record => 1 );
        my $reader = $patron->();
        $hold->( $reader, $title, $made );
        $fresh->();
        say join "\t", 'limit', 'one hold for each record, a second volume',
            CanItemBeReserved( $reader, $both[1], $code )->{status};
        $rule->( holds_per_record => 99 );
        $fresh->();
        say join "\t", 'limit', 'more holds for each record, a second volume',
            CanItemBeReserved( $reader, $both[1], $code )->{status};
    }

    say "# loan\tcase\trefused\tasks\thold afterwards";
    {
        my $title = $record->();
        my ( $first, $second ) = map { $item->($title) } 1 .. 2;
        my $made   = $group->( $title, 'Ficticio 1', $first );
        my $reader = $patron->();
        my $kept   = $hold->( $reader, $title, $made );
        my $say    = sub {
            my ( $case, $who, $lent ) = @_;
            $fresh->();
            my ( $refused, $confirm ) = CanBookBeIssued( $who, $lent->barcode, undef, undef, undef, {} );
            say join "\t", 'loan', $case,
                map { join( ' ', sort keys %{ $_ // {} } ) || '-' } $refused, $confirm;
        };
        $say->( 'another patron, the volume held',     $patron->(), $first );
        $say->( 'another patron, the other volume',    $patron->(), $second );
        AddIssue( $reader, $second->barcode, $day->(14) );
        say join "\t", 'loan', 'who holds volume 1 borrows the other', '', '',
            Koha::Holds->find( $kept->reserve_id ) ? 'kept' : 'filled';
        AddIssue( $reader, $first->barcode, $day->(14) );
        say join "\t", 'loan', 'who holds volume 1 borrows volume 1', '', '',
            Koha::Holds->find( $kept->reserve_id ) ? 'kept' : 'filled';
    }
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
