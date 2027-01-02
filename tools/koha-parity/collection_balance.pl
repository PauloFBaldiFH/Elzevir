#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha spreads the collection among branches (evolution roadmap item W7-09): what the
# daily run does with each Item of a rota (`Koha::StockRotationItem`, `stockrotation.pl
# --execute`, whose two calls are made here without its messages), what a return makes of it, and
# which branch a returned Item that floats goes to under the limits
# (`Koha::Library::FloatLimits::lowest_ratio_library`).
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
use Koha::Libraries;
use Koha::Patrons;
use MARC::Record;
use C4::Reserves   qw( AddReserve CalculatePriority );
use Koha::Item::Transfers;
use Koha::Library::FloatLimit;
use Koha::Library::FloatLimits;
use Koha::StockRotationItems;
use Koha::StockRotationRota;
use Koha::StockRotationStage;
use Koha::StockRotationStages;

my $code   = 'FICTROTA';
my $away   = 'FICTROTB';
my $third  = 'FICTROTC';
my $fourth = 'FICTROTD';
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
    StockRotation             => 1,
    UseBranchTransferLimits   => 0,
    BranchTransferLimitsType  => 'itemtype',
    UseLibraryFloatLimits     => 0,
    UseRecalls                => 0,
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/collection_balance.pl";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ )
        for $code, $away, $third, $fourth;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    my $rule = sub {
        my %changed = @_;
        for my $branch ( $code, $away, $third, $fourth ) {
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

    my %letter = ( $code => 'A', $away => 'B', $third => 'C', $fourth => 'D' );
    my $named  = sub { my ($branch) = @_; return defined $branch ? $letter{$branch} // $branch : '-' };
    my $policy = sub {
        my ($returns) = @_;
        for my $branch ( $code, $away, $third, $fourth ) {
            Koha::CirculationRules->set_rules(
                { branchcode => $branch, itemtype => $code, rules => { returnbranch => $returns } } );
        }
        $fresh->();
    };
    $policy->('homebranch');

    # A rota of stages `[branch, days]`.
    my $rotas = 0;
    my $rota  = sub {
        my ( $cyclical, @stages ) = @_;
        $rotas++;
        my $made = Koha::StockRotationRota->new(
            { title => "$code $rotas", description => 'Ficticio', cyclical => $cyclical, active => 1 } )->store;
        my @made = map {
            Koha::StockRotationStage->new(
                { rota_id => $made->rota_id, branchcode_id => $_->[0], duration => $_->[1] } )->store
        } @stages;
        return ( $made, map { Koha::StockRotationStages->find( $_->stage_id ) } @made );
    };
    my $again = sub { return Koha::StockRotationItems->find( $_[0]->itemnumber ) };
    # What the daily run says of an Item and does with it.
    my $run = sub {
        my ($of) = @_;
        $fresh->();
        my $on = $again->($of) or return 'left the rota';
        my $reason = $on->investigate->{reason};
        if    ( $reason eq 'repatriation' ) { $on->repatriate }
        elsif ( $reason =~ /^(?:in-demand|advancement|initiation)$/ ) { $on->advance }
        return $reason;
    };
    # Where an Item stands: its stage, the two branches and its open transfers.
    my $state = sub {
        my ($of) = @_;
        my $now  = Koha::Items->find( $of->itemnumber );
        my $on   = $again->($of);
        my @open = Koha::Item::Transfers->search(
            { itemnumber => $of->itemnumber, datearrived => undef, datecancelled => undef },
            { order_by   => 'branchtransfer_id' }
        )->as_list;
        return (
            $on ? $on->stage->position . $named->( $on->stage->branchcode_id ) . ( $on->indemand ? ' asked' : '' )
                . ( $on->fresh ? ' new' : '' ) : 'none',
            $named->( $now->homebranch ), $named->( $now->holdingbranch ),
            join( ', ', map {
                $named->( $_->frombranch ) . '>' . $named->( $_->tobranch ) . ' ' . $_->reason
                    . ( $_->datesent ? ' sent' : ' asked' )
            } @open ) || '-',
        );
    };
    # Has the last move of the rota have arrived this many days ago.
    my $arrived = sub {
        my ( $of, $days ) = @_;
        my $last = Koha::Item::Transfers->search(
            { itemnumber => $of->itemnumber, reason => 'StockrotationAdvance' },
            { order_by   => { -desc => 'branchtransfer_id' } }
        )->next or return;
        $last->set( { datearrived => $today->clone->subtract( days => $days ) } )->store;
    };
    my $say = sub {
        my ( $case, $said, $of ) = @_;
        say join "\t", 'rota', $case, $said, $state->($of);
    };
    my $back = sub {
        my ( $of, $branch ) = @_;
        $desk->( $branch, $staff );
        $fresh->();
        my ( undef, $messages ) = AddReturn( $of->barcode, $branch );
        $desk->( $code, $staff );
        my $told = $messages // {};
        return join( ' ', map { my $is = $told->{$_}; $_ . ( !ref $is && $letter{$is} ? "=$letter{$is}" : '' ) }
                sort grep { $_ ne 'WasReturned' } keys %$told ) || '-';
    };
    my @three = ( [ $code, 10 ], [ $away, 20 ], [ $third, 30 ] );
    # An Item in the middle of a stage: on the rota, moved to the stage of this place.
    my $placed = sub {
        my ( $made, $stages, $place, $days ) = @_;
        my $of     = $item->( $record->() );
        my $branch = $stages->[$place]->branchcode_id;
        $made->add_item( $of->itemnumber );
        $run->($of);
        for ( 1 .. $place ) {
            $arrived->( $of, 99 );
            $run->($of);
            $back->( $of, $stages->[$_]->branchcode_id );
        }
        $arrived->( $of, $days );
        return $of;
    };

    say "# rota of A 10 days, B 20 days, C 30 days";
    say "# rota\tcase\tsaid\tstage\thome\tplace\ttransfers";
    my ( $line,  @line )  = $rota->( 0, @three );
    my ( $round, @round ) = $rota->( 1, @three );
    {
        my $of = $item->( $record->() );
        $line->add_item( $of->itemnumber );
        $say->( 'just added, at A', '-', $of );
        $say->( 'the first run',     $run->($of), $of );
        $say->( 'the run again',     $run->($of), $of );
        $arrived->( $of, 9 );
        $say->( '9 days at A',       $run->($of), $of );
        $arrived->( $of, 10 );
        $say->( '10 days at A',      $run->($of), $of );
        $say->( 'the run, in transit', $run->($of), $of );
        $say->( 'read at B',         $back->( $of, $away ), $of );
        $say->( 'the run, at B',     $run->($of), $of );
    }
    {
        my $of = $item->( $record->(), homebranch => $fourth, holdingbranch => $fourth );
        $line->add_item( $of->itemnumber );
        $say->( 'the first run, at D', $run->($of), $of );
        $say->( 'read at D',           $back->( $of, $fourth ), $of );
        $say->( 'read at A',           $back->( $of, $code ), $of );
    }
    {
        my $of = $placed->( $line, \@line, 2, 29 );
        $say->( 'the last stage, 29 days', $run->($of), $of );
        $arrived->( $of, 30 );
        $say->( 'the last stage, 30 days', $run->($of), $of );
        my $other = $placed->( $round, \@round, 2, 30 );
        $say->( 'the last stage of a round, 30 days', $run->($other), $other );
    }
    {
        my $of = $placed->( $line, \@line, 1, 5 );
        $again->($of)->toggle_indemand;
        $say->( 'kept longer, 5 days at B',  $run->($of), $of );
        $arrived->( $of, 20 );
        $say->( 'kept longer, 20 days at B', $run->($of), $of );
        $say->( 'the run again',             $run->($of), $of );
        $arrived->( $of, 20 );
        $run->($of);
        $say->( 'then 20 days more',         '-', $of );
        $again->($of)->toggle_indemand;
        $say->( 'kept longer while leaving', '-', $of );
        $say->( 'the run after it',          $run->($of), $of );
    }
    {
        my $of = $placed->( $line, \@line, 1, 5 );
        $say->( 'at B, read at D', $back->( $of, $fourth ), $of );
        my $lost = $placed->( $line, \@line, 1, 5 );
        $lost->set( { holdingbranch => $fourth } )->store;
        $say->( 'at B, found at D without a transfer', $run->($lost), $lost );
    }
    {
        my $of = $placed->( $line, \@line, 0, 9 );
        $lend->( $patron->(), $of, $day->(7) );
        $arrived->( $of, 10 );
        $say->( 'on loan, 10 days at A', $run->($of), $of );
        $say->( 'the run again, on loan', $run->($of), $of );
        $say->( 'on loan, returned at A', $back->( $of, $code ), $of );
        my $other = $placed->( $line, \@line, 0, 9 );
        $lend->( $patron->(), $other, $day->(7) );
        $arrived->( $other, 10 );
        $run->($other);
        $say->( 'on loan, returned at B', $back->( $other, $away ), $other );
        my $gone = $placed->( $line, \@line, 0, 9 );
        $lend->( $patron->(), $gone, $day->(7) );
        $arrived->( $gone, 10 );
        $run->($gone);
        $say->( 'on loan, returned at D', $back->( $gone, $fourth ), $gone );
    }
    {
        my $of = $placed->( $line, \@line, 0, 10 );
        AddReserve(
            {
                branchcode => $code, borrowernumber => $patron->()->borrowernumber,
                biblionumber => $of->biblionumber, priority => CalculatePriority( $of->biblionumber ),
            }
        );
        $say->( 'a hold at A, 10 days at A', $run->($of), $of );
        my $sent = $placed->( $line, \@line, 0, 10 );
        $sent->request_transfer( { to => Koha::Libraries->find($fourth), reason => 'Reserve', ignore_limits => 1 } );
        $say->( 'going to D for a hold, 10 days at A', $run->($sent), $sent );
    }
    {
        my $of = $placed->( $line, \@line, 0, 10 );
        $of->set( { withdrawn => 1 } )->store;
        $say->( 'withdrawn, 10 days at A', $run->($of), $of );
        my $lost = $placed->( $line, \@line, 0, 10 );
        $lost->set( { itemlost => 1 } )->store;
        $say->( 'lost, 10 days at A', $run->($lost), $lost );
        my $moved = $placed->( $line, \@line, 1, 5 );
        $round->add_item( $moved->itemnumber );
        $say->( 'changed to another rota', $run->($moved), $moved );
    }

    # The limits. Every Item of a case is of a type of its own.
    say "# float\tcase\tread at\tlimits\tItems\tanswer\ttransfer";
    $policy->('noreturn');
    local $ENV{OVERRIDE_SYSPREF_UseLibraryFloatLimits} = 1;
    my $types = 0;
    my $float = sub {
        my ( $case, %of ) = @_;
        my %found;
        for ( 1 .. $of{times} // 1 ) {
            $types++;
            my $type = "FICTFL$types";
            $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $type );
            Koha::CirculationRules->set_rules(
                { branchcode => $_, itemtype => $type, rules => { returnbranch => $of{policy} // 'noreturn' } } )
                for $code, $away, $third, $fourth;
            my %place = reverse %letter;
            my ( %limit, %items ) = ();
            %limit = @{ $of{limits} };
            %items = @{ $of{items} };
            Koha::Library::FloatLimit->new( { branchcode => $place{$_}, itemtype => $type, float_limit => $limit{$_} } )
                ->store for sort keys %limit;
            my $title = $record->();
            for my $where ( sort keys %items ) {
                $item->( $title, homebranch => $code, holdingbranch => $place{$where}, itype => $type )
                    for 1 .. $items{$where};
            }
            my $one = $item->( $title, homebranch => $code, holdingbranch => $place{ $of{from} }, itype => $type );
            $of{before}->( $one, $title, $type, \%place ) if $of{before};
            my $said = $back->( $one, $place{ $of{at} } );
            my ($open) = ( $state->($one) )[3];
            $found{"$said\t$open"} = 1;
        }
        my $shown = sub { my %is = @{ $_[0] }; join ' ', map {"$_$is{$_}"} sort keys %is };
        say join "\t", 'float', $case, $of{at}, $shown->( $of{limits} ), $shown->( $of{items} ), $_ for sort keys %found;
    };
    $float->( 'the emptiest wins', from => 'A', at => 'A', limits => [ A => 4, B => 4 ], items => [ A => 3, B => 1 ] );
    $float->( 'the share counts, not the number', from => 'A', at => 'A', limits => [ A => 10, B => 2 ], items => [ A => 3, B => 1 ] );
    $float->( 'a tie with this branch', from => 'A', at => 'A', limits => [ A => 4, B => 4 ], items => [ A => 1, B => 2 ] );
    $float->( 'the Item itself counts here', from => 'B', at => 'A', limits => [ A => 4, B => 4 ], items => [ A => 1, B => 1 ] );
    $float->( 'the Item came from B', from => 'B', at => 'A', limits => [ A => 4, B => 4 ], items => [ A => 2, B => 2 ] );
    $float->( 'the Item came from B, more', from => 'B', at => 'A', limits => [ A => 4, B => 4 ], items => [ A => 2, B => 3 ] );
    $float->( 'a tie of two others', from => 'A', at => 'A', times => 12, limits => [ A => 4, B => 4, C => 4 ], items => [ A => 4, B => 1, C => 1 ] );
    $float->( 'this branch has no limit', from => 'A', at => 'A', limits => [ B => 4 ], items => [ A => 4 ] );
    $float->( 'this branch has the limit zero', from => 'A', at => 'A', limits => [ A => 0, B => 4 ], items => [ A => 4 ] );
    $float->( 'another has the limit zero', from => 'A', at => 'A', limits => [ A => 4, B => 0 ], items => [ A => 4 ] );
    $float->( 'every one is over its limit', from => 'A', at => 'A', limits => [ A => 2, B => 2 ], items => [ A => 9, B => 5 ] );
    $float->( 'below its own limit', from => 'A', at => 'A', limits => [ A => 9, B => 9 ], items => [ A => 2, B => 0 ] );
    $float->( 'the policy returns it home', policy => 'homebranch', from => 'B', at => 'B', limits => [ A => 9, B => 1, C => 9 ], items => [ B => 5 ] );
    $float->( 'the policy returns it home, at home', policy => 'homebranch', from => 'A', at => 'A', limits => [ A => 1, B => 9 ], items => [ A => 5 ] );
    $float->(
        'on loan, read at A', from => 'A', at => 'A', limits => [ A => 4, B => 4 ], items => [ A => 1, B => 2 ],
        before => sub { my ($one) = @_; $lend->( $patron->(), $one, $day->(7) ) },
    );
    $float->(
        'one of A is on loan', from => 'A', at => 'A', limits => [ A => 4, B => 4 ], items => [ A => 1, B => 2 ],
        before => sub {
            my ( $one, $title, $type ) = @_;
            my $out = $item->( $title, homebranch => $code, holdingbranch => $code, itype => $type );
            $lend->( $patron->(), $out, $day->(7) );
        },
    );
    $float->(
        'one of A goes to B', from => 'A', at => 'A', limits => [ A => 4, B => 4 ], items => [ A => 2, B => 1 ],
        before => sub {
            my ( $one, $title, $type, $place ) = @_;
            my $out = $item->( $title, homebranch => $code, holdingbranch => $code, itype => $type );
            $out->request_transfer( { to => Koha::Libraries->find( $place->{B} ), reason => 'Manual' } );
        },
    );
    $float->(
        'a hold at this branch', from => 'A', at => 'A', limits => [ A => 4, B => 4 ], items => [ A => 3, B => 0 ],
        before => sub {
            my ( $one, $title ) = @_;
            AddReserve(
                {
                    branchcode => $code, borrowernumber => $patron->()->borrowernumber, biblionumber => $title,
                    priority   => CalculatePriority($title), itemnumber => $one->itemnumber,
                }
            );
        },
    );
    local $ENV{OVERRIDE_SYSPREF_UseBranchTransferLimits} = 1;
    $float->(
        'not allowed to go to the emptiest', from => 'A', at => 'A', limits => [ A => 4, B => 4, C => 4 ],
        items  => [ A => 4, B => 0, C => 1 ],
        before => sub {
            my ( $one, $title, $type, $place ) = @_;
            $dbh->do( q{INSERT INTO branch_transfer_limits (toBranch, fromBranch, itemtype) VALUES (?, ?, ?)},
                {}, $place->{B}, $place->{A}, $type );
        },
    );
    {
        # The limits of transfer do not hold a rota.
        $policy->('homebranch');
        my $of = $placed->( $line, \@line, 0, 10 );
        $dbh->do( q{INSERT INTO branch_transfer_limits (toBranch, fromBranch, itemtype) VALUES (?, ?, ?)},
            {}, $away, $code, $code );
        $fresh->();
        $say->( 'not allowed to go to B, 10 days at A', $run->($of), $of );
    }
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
