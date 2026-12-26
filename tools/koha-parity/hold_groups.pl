#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with a hold group (`DisplayAddHoldGroups`, `Koha::HoldGroup`): how it
# counts in each limit of holds, which holds an Item answers once one of the group is set
# aside, and what happens to the others when that one goes back to the queue, is cancelled or
# is filled. It is the part that a request for any edition of a Work shares with Koha
# (docs/adr/0034-holding-any-edition-of-a-work.md; evolution roadmap item W4-13), recorded in
# `crates/elzevir-domain/tests/data/koha-hold-groups-oracle.tsv`.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable,
# so no preference is written. A fictional branch, category, Item type, patrons, records and
# Items are inserted inside one transaction that is undone at the end, notices included, and
# the next ids are put back. The script prints one tab-separated line per case: the group of
# cases, the case and the answer. No patron data. Run it on the disposable oracle only,
# feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Reserves qw( AddReserve CanItemBeReserved CheckReserves ModReserveAffect MoveReserve );
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::HoldGroup;
use Koha::Holds;
use Koha::Item;
use Koha::Items;
use Koha::Old::Holds;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTGRUP';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
local $ENV{OVERRIDE_SYSPREF_DisplayAddHoldGroups} = 1;
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}   = 0;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/hold_groups.pl";
say "# cases\tcase\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $rules = sub {
        my (%rules) = @_;
        Koha::CirculationRules->set_rules(
            {
                branchcode => $code, categorycode => $code, itemtype => undef,
                rules      => {
                    reservesallowed => '', holds_per_record => '', holds_per_day => '', %rules{ grep { $_ ne 'max_holds' } keys %rules }
                },
            }
        );
        Koha::CirculationRules->set_rules(
            { branchcode => $code, categorycode => $code, rules => { max_holds => $rules{max_holds} // '' } } );
        Koha::Cache::Memory::Lite->get_instance->flush;
    };
    my ( $first, $second ) = map {
        Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code$_",
                dateexpiry   => '2099-12-31',
            }
        )->store
    } 1 .. 2;
    my @items = map {
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$_"
            }
        )->store
    } 1 .. 4;
    my $hold = sub {
        my ( $patron, $item ) = @_;
        my $id = AddReserve(
            {
                branchcode   => $code, borrowernumber => $patron->borrowernumber,
                biblionumber => $item->biblionumber, priority => C4::Reserves::CalculatePriority( $item->biblionumber ),
            }
        );
        return Koha::Holds->find($id);
    };
    my $group = sub {
        return Koha::HoldGroup->new( { borrowernumber => $first->borrowernumber } )->store( { holds => [@_] } );
    };
    my $answers = sub {
        my ($item) = @_;
        my ( $status, $found ) = CheckReserves( Koha::Items->find( $item->itemnumber ) );
        return 'none' unless $found;
        return $found->{borrowernumber} == $first->borrowernumber ? 'group' : 'other';
    };
    my $clear = sub {
        $dbh->do( q{DELETE FROM reserves WHERE borrowernumber IN (?, ?)}, {}, map { $_->borrowernumber } $first, $second );
        $dbh->do( q{DELETE FROM old_reserves WHERE borrowernumber IN (?, ?)}, {}, map { $_->borrowernumber } $first, $second );
        $dbh->do( q{DELETE FROM hold_groups WHERE borrowernumber = ?}, {}, $first->borrowernumber );
    };
    my $position = sub {
        my ($hold) = @_;
        my $kept = Koha::Holds->find( $hold->reserve_id );
        return $kept->found // $kept->priority if $kept;
        my $old = Koha::Old::Holds->find( $hold->reserve_id );
        return $old->cancellationdate ? 'cancelled' : 'filled';
    };

    # Two holds of one patron and a limit of two: may a third title be held?
    for my $limit (qw( reservesallowed max_holds holds_per_day )) {
        for my $grouped ( 0, 1 ) {
            $rules->( $limit => 2 );
            my @holds = map { $hold->( $first, $_ ) } @items[ 0, 1 ];
            $group->(@holds) if $grouped;
            Koha::Cache::Memory::Lite->get_instance->flush;
            my $status = CanItemBeReserved( $first, $items[2], $code )->{status};
            say join "\t", 'limit', "$limit " . ( $grouped ? 'group' : 'separate' ), $status;
            $clear->();
        }
    }
    $rules->();

    # The first patron holds two titles as a group; the second holds both after them.
    my $queue = sub {
        my @holds = map { $hold->( $first, $_ ) } @items[ 0, 1 ];
        my @after = map { $hold->( $second, $_ ) } @items[ 0, 1 ];
        $group->(@holds);
        return ( \@holds, \@after );
    };
    my $aside = sub {
        my ( $item, $patron, $hold ) = @_;
        ModReserveAffect( $item->itemnumber, $patron->borrowernumber, 0, $hold->reserve_id, undef, 0 );
    };
    my $say = sub {
        my ( $cases, $holds, $after ) = @_;
        say join "\t", $cases, 'Item of the first title answers',  $answers->( $items[0] );
        say join "\t", $cases, 'Item of the second title answers', $answers->( $items[1] );
        say join "\t", $cases, 'holds of the group', join ' ', map { $position->($_) } @$holds;
        say join "\t", $cases, 'holds after them',   join ' ', map { $position->($_) } @$after;
    };
    my ( $holds, $after ) = $queue->();
    $say->( 'queued', $holds, $after );
    $aside->( $items[0], $first, $holds->[0] );
    $say->( 'set aside', $holds, $after );
    Koha::Holds->find( $holds->[0]->reserve_id )->revert_found;
    $say->( 'back to the queue', $holds, $after );
    $clear->();

    ( $holds, $after ) = $queue->();
    $aside->( $items[0], $first, $holds->[0] );
    Koha::Holds->find( $holds->[0]->reserve_id )->cancel;
    $say->( 'set aside and cancelled', $holds, $after );
    $clear->();

    ( $holds, $after ) = $queue->();
    Koha::Holds->find( $holds->[0]->reserve_id )->cancel;
    $say->( 'cancelled in the queue', $holds, $after );
    $clear->();

    ( $holds, $after ) = $queue->();
    $aside->( $items[0], $first, $holds->[0] );
    MoveReserve( Koha::Items->find( $items[0]->itemnumber ), $first );
    $say->( 'lent the Item set aside', $holds, $after );
    $clear->();

    ( $holds, $after ) = $queue->();
    $aside->( $items[0], $first, $holds->[0] );
    MoveReserve( Koha::Items->find( $items[1]->itemnumber ), $first );
    $say->( 'lent the other title', $holds, $after );
    $clear->();

    ( $holds, $after ) = $queue->();
    MoveReserve( Koha::Items->find( $items[1]->itemnumber ), $first );
    $say->( 'lent with none set aside', $holds, $after );
    $clear->();
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules statistics action_logs
    message_queue hold_groups background_jobs);
# Koha archives holds under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE reserves AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(reserve_id), 0) FROM old_reserves") );
die $failure if $failure;
