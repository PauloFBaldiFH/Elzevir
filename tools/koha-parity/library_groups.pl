#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what the groups of libraries decide in holds and returns (evolution roadmap item
# R-05; docs/specs/operations/branch-groups.md), in
# `crates/elzevir-domain/tests/data/koha-library-groups-oracle.tsv`.
#
# Four fictional branches, `a` to `d`, and the ways to group them below. For each way, each
# branch an Item belongs to, each branch of a patron and each pickup branch, it asks Koha:
#
#   hold      `C4::Reserves::CanItemBeReserved`, with `holdallowed` = `from_local_hold_group`
#   fills     `C4::Reserves::CheckReserves`, whether the Item answers the patron's hold, with
#             each rule of a group in turn
#   queue     `C4::HoldsQueue::MapItemsToHoldRequests`, the same question of the computed queue
#   pickup    `Koha::Item::pickup_locations` and `CanItemBeReserved` with the pickup branch
#   return    `C4::Circulation::AddReturn` at a desk, with `returnbranch` =
#             `returnbylibrarygroup`: the branch the Item goes to, or `-` when it stays
#
# Everything is written inside one transaction that is undone at the end; the ids it took are
# left as a gap. Preferences are given to this process only, by `OVERRIDE_SYSPREF_`. No
# patron data. Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on
# its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddReturn );
use C4::Context;
use C4::HoldsQueue;
use C4::Reserves qw( CanItemBeReserved CheckReserves );
use Koha::Cache::Memory::Lite;
use Koha::Database;
use Koha::Items;
use Koha::Library::Group;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

my %given = (
    SearchEngine                => 'Zebra',
    RealTimeHoldsQueue          => 0,
    CircControl                 => 'ItemHomeLibrary',
    HomeOrHoldingBranch         => 'homebranch',
    ReservesControlBranch       => 'ItemHomeLibrary',
    AllowReturnToBranch         => 'anywhere',
    AutomaticItemReturn         => 1,
    CircControlReturnsBranch    => 'ItemHomeLibrary',
    IndependentBranches         => 0,
    canreservefromotherbranches => 1,
    LocalHoldsPriority          => 'None',
    HoldsQueuePrioritizeBranch  => 'homebranch',
    HoldsQueueSkipClosed        => 0,
    RandomizeHoldsQueueWeight   => 0,
    UseTransportCostMatrix      => 0,
    UseBranchTransferLimits     => 0,
    UseLibraryFloatLimits       => 0,
    UseRecalls                  => 0,
    DisplayAddHoldGroups        => 0,
    ConfirmFutureHolds          => 0,
    maxreserves                 => 0,
    'item-level_itypes'         => 1,
);
$ENV{"OVERRIDE_SYSPREF_$_"} = $given{$_} for keys %given;

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my @names  = qw( a b c d );
my %code   = map { $_ => 'FICTGRUP' . uc } @names;
my %name   = reverse %code;
my $type   = 'FICTGRUP';

# Each way: the trees of groups. A group is [ its purposes, its branches, its groups ].
my %way = (
    none                 => [],
    pair                 => [ [ 'hold float', 'ab', [] ] ],
    without_purpose      => [ [ '', 'ab', [] ] ],
    only_float           => [ [ 'float', 'ab', [] ] ],
    subgroup             => [ [ 'hold float', 'a', [ [ '', 'bc', [] ] ] ] ],
    purpose_of_subgroup  => [ [ '', 'a', [ [ 'hold float', 'bc', [] ] ] ] ],
    in_two_groups        => [ [ 'hold float', 'ab', [] ], [ 'hold float', 'bc', [] ] ],
    alone                => [ [ 'hold float', 'a', [] ] ],
);

sub group {
    my ( $parent, $purposes, $branches, $groups ) = @_;
    my $made = Koha::Library::Group->new(
        {
            parent_id            => $parent, title => 'Ficticio ' . rand,
            ft_local_hold_group  => $purposes =~ /hold/  ? 1 : 0,
            ft_local_float_group => $purposes =~ /float/ ? 1 : 0,
        }
    )->store->id;
    Koha::Library::Group->new( { parent_id => $made, branchcode => $code{$_} } )->store for split //, $branches;
    group( $made, @$_ ) for @$groups;
}

sub rules {
    my %value = @_;
    $dbh->do( q{DELETE FROM circulation_rules WHERE itemtype = ?}, {}, $type );
    $dbh->do(
        q{INSERT INTO circulation_rules (branchcode, categorycode, itemtype, rule_name, rule_value)
          VALUES (NULL, NULL, ?, ?, ?)}, {}, $type, $_, $value{$_}
    ) for sort keys %value;
    Koha::Cache::Memory::Lite->flush;
}

my %policy = (
    from_local_hold_group => { holdallowed => 'from_local_hold_group', hold_fulfillment_policy => 'any' },
    holdgroup             => { holdallowed => 'from_any_library',      hold_fulfillment_policy => 'holdgroup' },
    patrongroup           => { holdallowed => 'from_any_library',      hold_fulfillment_policy => 'patrongroup' },
);

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/library_groups.pl';
say "# question\tgroups\trule\titem of\tpatron of or desk\tpickup\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, ?, 1)},
        {}, $code{$_}, "Ficticia $_" )
        for @names;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $type
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $type );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code{a}, 'Ficticia', 0, '', '', '' );
    my %patron = map {
        $_ => Koha::Patron->new(
            {
                categorycode => $type, branchcode => $code{$_}, surname => 'Ficticio', cardnumber => $code{$_},
                dateexpiry   => '2099-12-31',
            }
        )->store->borrowernumber
    } @names;
    my $record = MARC::Record->new;
    $record->append_fields( MARC::Field->new( '245', '0', '0', a => 'Titulo ficticio' ) );
    my ( $biblio, $biblioitem ) = AddBiblio( $record, '' );
    $dbh->do(
        q{INSERT INTO items (biblionumber, biblioitemnumber, itype, homebranch, holdingbranch, barcode)
          VALUES (?, ?, ?, ?, ?, ?)}, {}, $biblio, $biblioitem, $type, $code{a}, $code{a}, $type
    );
    my $item = $dbh->last_insert_id( undef, undef, 'items', undef );
    my %open = ( reservesallowed => 9, holds_per_record => 9, onshelfholds => 1 );

    for my $way ( sort keys %way ) {
        $dbh->do('SAVEPOINT one_way');
        group( undef, @$_ ) for @{ $way{$way} };
        for my $home (qw( a b c )) {
            $dbh->do( q{UPDATE items SET homebranch = ?, holdingbranch = ? WHERE itemnumber = ?},
                {}, $code{$home}, $code{$home}, $item );
            for my $rule ( sort keys %policy ) {
                rules( %open, %{ $policy{$rule} } );
                for my $of (@names) {
                    my $asks = Koha::Patrons->find( $patron{$of} );
                    my $say  = sub { say join "\t", $_[0], $way, $rule, $home, $of, @_[ 1, 2 ] };
                    my $may  = CanItemBeReserved( $asks, Koha::Items->find($item) )->{status};
                    $say->( hold => '-', $may ) if $rule eq 'from_local_hold_group';
                    my %listed = map { $_->branchcode => 1 }
                        Koha::Items->find($item)->pickup_locations( { patron => $asks } )->as_list;
                    for my $pickup (@names) {
                        Koha::Cache::Memory::Lite->flush;
                        $say->( listed => $pickup, $listed{ $code{$pickup} } ? 'yes' : 'no' );
                        $say->(
                            pickup => $pickup,
                            CanItemBeReserved( $asks, Koha::Items->find($item), $code{$pickup} )->{status}
                        );
                        $dbh->do('SAVEPOINT one_hold');
                        $dbh->do(
                            q{INSERT INTO reserves (borrowernumber, biblionumber, branchcode, priority, reservedate)
                              VALUES (?, ?, ?, 1, CURRENT_DATE())}, {}, $patron{$of}, $biblio, $code{$pickup}
                        );
                        my ($found) = CheckReserves( Koha::Items->find($item) );
                        $say->( fills => $pickup, $found ? 'yes' : 'no' );
                        my $branches = [ map { $code{$_} } @names ];
                        my $asked    = C4::HoldsQueue::GetPendingHoldRequestsForBib( { biblionumber => $biblio } );
                        my $free     = C4::HoldsQueue::GetItemsAvailableToFillHoldRequestsForBib( $biblio, $branches );
                        my $map      = C4::HoldsQueue::MapItemsToHoldRequests( $asked, $free, $branches, undef ) || {};
                        $say->( queue => $pickup, %$map ? 'yes' : 'no' );
                        $dbh->do('ROLLBACK TO SAVEPOINT one_hold');
                    }
                }
            }
            rules( returnbranch => 'returnbylibrarygroup' );
            for my $desk (@names) {
                $dbh->do('SAVEPOINT one_return');
                Koha::Cache::Memory::Lite->flush;
                C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code{$desk}, 'Ficticia', 0, '', '', '' );
                AddReturn( $type, $code{$desk} );
                my $goes = Koha::Items->find($item)->get_transfer;
                say join "\t", 'return', $way, 'returnbylibrarygroup', $home, $desk, '-',
                    $goes ? $name{ $goes->tobranch } : '-';
                $dbh->do('ROLLBACK TO SAVEPOINT one_return');
            }
        }
        $dbh->do('ROLLBACK TO SAVEPOINT one_way');
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
