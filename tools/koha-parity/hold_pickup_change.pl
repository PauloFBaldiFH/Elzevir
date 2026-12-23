#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records a patron moving their own hold to another pickup branch in Koha
# (docs/specs/opac/patron-account.md, item 25b; evolution roadmap item W2-26), in
# `crates/elzevir-store/tests/hold_rules/koha-hold-pickup-change.tsv`.
#
# `status`: whether the OPAC lets the patron move a hold in each state
# (`Koha::Hold::can_update_pickup_location_opac`) for each value of
# `OPACAllowUserToChangeBranch`. `serves`: which of the branches A, B and C
# `Koha::Hold::set_pickup_location` accepts, for a hold on the record and for one on the
# first Item, by rule and by transfer limit. The first Item lives and is at A, the second at
# B; the patron is of A. `kept`: what the hold and the open transfer of its Item are after
# the hold in each state moves from B to C, and what the Item answers then
# (`C4::Reserves::CheckReserves`).
#
# Fictional branches, category, Item type, patron, record, Items and holds are inserted
# inside one transaction that is undone at the end; only the next ids stay further ahead.
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables. No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell library`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Reserves qw( CheckReserves );
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Hold;
use Koha::Item;
use Koha::Libraries;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTPKP';
my %branch = map { $_ => "FICTPK$_" } qw( A B C );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

local $ENV{OVERRIDE_SYSPREF_IndependentBranches}      = 0;
local $ENV{OVERRIDE_SYSPREF_ReservesControlBranch}    = 'PatronLibrary';
local $ENV{OVERRIDE_SYSPREF_UseBranchTransferLimits}  = 1;
local $ENV{OVERRIDE_SYSPREF_BranchTransferLimitsType} = 'itemtype';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}       = 0;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/hold_pickup_change.pl";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)},
        {}, $branch{$_} )
        for qw( A B C );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $branch{A}, 'Ficticia', 0, '', '', '' );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my @items = map {
        Koha::Item->new(
            {
                biblionumber  => $biblionumber, homebranch => $branch{$_}, holdingbranch => $branch{$_},
                itype         => $code, barcode => "$code-$_",
            }
        )->store->get_from_storage
    } qw( A B );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $branch{A}, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;

    my $rules = sub {
        my (%rules) = @_;
        Koha::CirculationRules->set_rules(
            {
                branchcode => $branch{A}, itemtype => $code,
                rules      => { holdallowed => 'from_any_library', hold_fulfillment_policy => 'any', %rules },
            }
        );
        Koha::Cache::Memory::Lite->flush;
        return;
    };
    # A hold picked up at B: queued, suspended, in transit to B with the first Item, or waiting there.
    my $hold = sub {
        my ( $state, $item ) = @_;
        $dbh->do( q{DELETE FROM branchtransfers WHERE itemnumber = ?}, {}, $_->itemnumber ) for @items;
        $dbh->do( q{DELETE FROM reserves WHERE biblionumber = ?}, {}, $biblionumber );
        my $found = { intransit => 'T', waiting => 'W' }->{$state};
        my $aside = $found || $item ? $items[0]->itemnumber : undef;
        $dbh->do(
            q{INSERT INTO branchtransfers (itemnumber, frombranch, tobranch, datesent, reason)
              VALUES (?, ?, ?, NOW(), 'Reserve')}, {}, $aside, $branch{A}, $branch{B}
        ) if $state eq 'intransit';
        return Koha::Hold->new(
            {
                borrowernumber => $patron->borrowernumber, biblionumber => $biblionumber,
                branchcode     => $branch{B}, priority => $found ? 0 : 1, reservedate => dt_from_string->ymd,
                found          => $found, itemnumber => $aside, suspend => $state eq 'suspended' ? 1 : 0,
                waitingdate    => $state eq 'waiting' ? dt_from_string->ymd : undef,
            }
        )->store->get_from_storage;
    };
    my @states = qw( pending suspended intransit waiting );

    $rules->();
    say "# status\tpreference\tstate\tmay move";
    for my $value ( '', 'pending', 'suspended', 'intransit', 'pending,intransit,suspended' ) {
        local $ENV{OVERRIDE_SYSPREF_OPACAllowUserToChangeBranch} = $value;
        say join "\t", 'status', $value || '-', $_, $hold->($_)->can_update_pickup_location_opac for @states;
    }

    say "# serves\tcase\thold on\tbranches accepted";
    my $limit = sub {
        my ( $from, $to ) = @_;
        $dbh->do( q{INSERT INTO branch_transfer_limits (fromBranch, toBranch, itemtype) VALUES (?, ?, ?)},
            {}, $branch{$from}, $branch{$to}, $code );
        return;
    };
    my $serves = sub {
        my ($case) = @_;
        for my $item ( 0, 1 ) {
            my @accepted;
            for my $to (qw( A B C )) {
                Koha::Cache::Memory::Lite->flush;
                my $moved = $hold->( 'pending', $item );
                push @accepted, $to if eval { $moved->set_pickup_location( { library_id => $branch{$to} } ); 1 };
            }
            say join "\t", 'serves', $case, $item ? 'item' : 'record', join( ',', @accepted ) || '-';
        }
        return;
    };
    $serves->('no rule');
    for my $case (
        [ 'fulfillment homebranch',    hold_fulfillment_policy => 'homebranch' ],
        [ 'fulfillment holdingbranch', hold_fulfillment_policy => 'holdingbranch' ],
        [ 'allowed from_home_library', holdallowed             => 'from_home_library' ],
        [ 'allowed not_allowed',       holdallowed             => 'not_allowed' ],
        )
    {
        my ( $name, @rule ) = @$case;
        $rules->(@rule);
        $serves->($name);
    }
    $rules->();
    $limit->(qw( A C ));
    $serves->('limit A to C');
    $limit->(qw( B C ));
    $serves->('limits A to C, B to C');
    $dbh->do( q{DELETE FROM branch_transfer_limits WHERE itemtype = ?}, {}, $code );
    Koha::Cache::Memory::Lite->flush;

    say "# kept\tstate\tpickup\tpriority\tfound\tsuspended\ttransfer goes to\titem answers";
    my %name = reverse %branch;
    for my $state (qw( pending suspended intransit )) {
        my $moved = $hold->($state)->set_pickup_location( { library_id => $branch{C} } )->get_from_storage;
        my ($to) = $dbh->selectrow_array(
            q{SELECT tobranch FROM branchtransfers WHERE itemnumber = ? AND datearrived IS NULL}, {},
            $items[0]->itemnumber
        );
        my ($status) = CheckReserves( $items[0]->get_from_storage );
        say join "\t", 'kept', $state, $name{ $moved->branchcode }, $moved->priority, $moved->found // '-',
            $moved->suspend, $to ? $name{$to} : '-', $status || '-';
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
