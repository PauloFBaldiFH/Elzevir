#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which Item of which branch Koha's queue gives each hold of a title
# (evolution roadmap item R-04; docs/adr/0033-which-branch-pulls-a-hold.md, item 3), in
# `crates/elzevir-domain/tests/data/koha-holds-queue-branches-oracle.tsv`, through
# `C4::HoldsQueue`: `GetPendingHoldRequestsForBib`,
# `GetItemsAvailableToFillHoldRequestsForBib` and `MapItemsToHoldRequests`, with the
# branches in the order of `StaticHoldsQueueWeight`.
#
# Four fictional branches, `a` to `d`. The cases come from a generator with a fixed seed, so
# a second run asks the same ones. Each preference is given to this process only, through
# Koha's `OVERRIDE_SYSPREF_` variable, so no preference is written. The branches, a patron
# category, an Item type, a patron of each branch, a record, five Items and four holds are
# written inside one transaction that is undone at the end; the ids they took are left as a
# gap. The computed queue of the oracle is not touched. The script prints one tab-separated
# line per case: the order of the branches, the Items (home and holding branch of each), the
# holds in queue order (the patron's branch, the pickup branch, and the number of the Item
# asked for or `-`), and the Item each hold gets or `-`. No patron data. Run it on the
# disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::HoldsQueue;
use Koha::Database;
use Koha::Patron;
use MARC::Record;

my %given = (
    SearchEngine                 => 'Zebra',
    RealTimeHoldsQueue           => 0,
    LocalHoldsPriority           => 'None',
    HoldsQueuePrioritizeBranch   => 'homebranch',
    HoldsQueueSkipClosed         => 0,
    RandomizeHoldsQueueWeight    => 0,
    UseTransportCostMatrix       => 0,
    UseBranchTransferLimits      => 0,
    DisplayAddHoldGroups         => 0,
    AllowHoldsOnDamagedItems     => 0,
    'item-level_itypes'          => 1,
);
$ENV{"OVERRIDE_SYSPREF_$_"} = $given{$_} for keys %given;

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my @names  = qw( a b c d );
my %code   = map { $_ => 'FICTFILA' . uc } @names;
my $type   = 'FICTFILA';

# The generator of `rand48`'s family, kept here so that no version of Perl changes a case.
my $seed = 20261226;
sub below {
    my $most = shift;
    $seed = ( $seed * 1103515245 + 12345 ) % 2147483648;
    return int( $seed / 65536 ) % $most;
}

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/holds_queue_branches.pl';
say "# order\titems\tholds\tanswer";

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
    $dbh->do(
        q{INSERT INTO circulation_rules (branchcode, categorycode, itemtype, rule_name, rule_value)
          VALUES (NULL, NULL, ?, ?, ?)}, {}, $type, @$_
    ) for [ holdallowed => 'from_any_library' ], [ hold_fulfillment_policy => 'any' ];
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
    my ( @items, @holds );
    for ( 1 .. 5 ) {
        $dbh->do(
            q{INSERT INTO items (biblionumber, biblioitemnumber, itype, homebranch, holdingbranch)
              VALUES (?, ?, ?, ?, ?)}, {}, $biblio, $biblioitem, $type, $code{a}, $code{a}
        );
        push @items, $dbh->last_insert_id( undef, undef, 'items', undef );
    }
    for ( 1 .. 4 ) {
        $dbh->do(
            q{INSERT INTO reserves (borrowernumber, biblionumber, branchcode, priority, reservedate, suspend)
              VALUES (?, ?, ?, ?, CURRENT_DATE(), 1)}, {}, $patron{a}, $biblio, $code{a}, $_
        );
        push @holds, $dbh->last_insert_id( undef, undef, 'reserves', undef );
    }

    for ( 1 .. 600 ) {
        my @order = @names;
        for my $n ( reverse 1 .. $#order ) {
            my $other = below( $n + 1 );
            @order[ $n, $other ] = @order[ $other, $n ];
        }
        my @stand = map { [ $names[ below(4) ], $names[ below(4) ] ] } 1 .. 1 + below(5);
        my @asked = map {
            [ $names[ below(4) ], $names[ below(4) ], below(4) ? '-' : below( scalar @stand ) ]
        } 1 .. 1 + below(4);
        $dbh->do( q{UPDATE items SET withdrawn = 1 WHERE biblionumber = ?}, {}, $biblio );
        $dbh->do( q{UPDATE reserves SET suspend = 1, itemnumber = NULL WHERE biblionumber = ?}, {}, $biblio );
        for my $n ( 0 .. $#stand ) {
            $dbh->do( q{UPDATE items SET withdrawn = 0, homebranch = ?, holdingbranch = ? WHERE itemnumber = ?},
                {}, $code{ $stand[$n][0] }, $code{ $stand[$n][1] }, $items[$n] );
        }
        for my $n ( 0 .. $#asked ) {
            my ( $of, $pickup, $item ) = @{ $asked[$n] };
            $dbh->do(
                q{UPDATE reserves SET suspend = 0, borrowernumber = ?, branchcode = ?, itemnumber = ?, item_level_hold = ?
                  WHERE reserve_id = ?}, {}, $patron{$of}, $code{$pickup},
                $item eq '-' ? undef : $items[$item], $item eq '-' ? 0 : 1, $holds[$n]
            );
        }
        my $branches = [ map { $code{$_} } @order ];
        my $requests = C4::HoldsQueue::GetPendingHoldRequestsForBib( { biblionumber => $biblio } );
        my $free     = C4::HoldsQueue::GetItemsAvailableToFillHoldRequestsForBib( $biblio, $branches );
        my $map      = C4::HoldsQueue::MapItemsToHoldRequests( $requests, $free, $branches, undef ) || {};
        my %given_to = map { $map->{$_}{reserve_id} => $_ } keys %$map;
        my %number   = map { $items[$_] => $_ } 0 .. $#items;
        say join "\t", join( '', @order ), join( ' ', map { join '', @$_ } @stand ),
            join( ' ', map { join '', @$_ } @asked ),
            join( ' ', map { my $item = $given_to{ $holds[$_] }; defined $item ? $number{$item} : '-' } 0 .. $#asked );
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
