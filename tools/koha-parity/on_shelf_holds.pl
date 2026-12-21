#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha decides whether an Item may be held where it stands, under each value of
# the circulation rule `onshelfholds` (docs/specs/circulation/holds.md, item 4.8; evolution
# roadmap item W2-20), in `crates/elzevir-store/tests/data/koha-on-shelf-holds-oracle.tsv`.
#
# Koha's desk form (`reserve/request.pl`) and OPAC form (`opac-reserve.pl`) offer an Item
# only when `CanItemBeReserved` says OK and `IsAvailableForItemLevelRequest` says 1, and a
# record only when one of its Items is offered. The script asks both for each Item of a
# fictional record with two Items, A and B, in eight combinations of where they stand
# (on the shelf, lent, lost, ordered, damaged, set aside for another patron's hold), with
# no rule and with the values 0, 1 and 2. A fictional branch, patron category, Item type,
# two patrons, the record, its Items, a checkout and a hold are inserted inside one
# transaction that is undone at the end, and the next ids are put back, so the copy keeps
# none of it. `AllowHoldsOnDamagedItems` is given to this process only, at Koha's default,
# through Koha's `OVERRIDE_SYSPREF_` variable. The script prints one tab-separated line per
# case: the rule value (`none` without a rule), A's state, B's state, then for A and for B
# the status of `CanItemBeReserved` and the answer of `IsAvailableForItemLevelRequest`, and
# whether the record is offered. No patron data. Run it on the disposable oracle only,
# feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Reserves qw( CanItemBeReserved IsAvailableForItemLevelRequest );
use Koha::Cache::Memory::Lite;
use Koha::Checkout;
use Koha::CirculationRules;
use Koha::Database;
use Koha::Hold;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTSHLF';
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

my @values = ( undef, 0, 1, 2 );
my @states = (
    [ 'shelf',   'shelf' ],
    [ 'lent',    'shelf' ],
    [ 'lent',    'lent' ],
    [ 'lost',    'shelf' ],
    [ 'lost',    'lent' ],
    [ 'ordered', 'shelf' ],
    [ 'waiting', 'shelf' ],
    [ 'damaged', 'lent' ],
);

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/on_shelf_holds.pl";
say "# onshelfholds\tA\tB\tA CanItemBeReserved\tA available\tB CanItemBeReserved\tB available\trecord offered";

$schema->storage->txn_begin;
eval {
    local $ENV{OVERRIDE_SYSPREF_AllowHoldsOnDamagedItems} = '1';
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)},
        {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my %patron = map {
        $_ => Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code-$_",
                dateexpiry   => '2099-12-31',
            }
        )->store
    } qw( asks other );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my @items = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code-$_",
            }
        )->store
    } qw( A B );

    for my $value (@values) {
        $dbh->do( q{DELETE FROM circulation_rules WHERE branchcode = ? OR categorycode = ?}, {}, $code, $code );
        Koha::CirculationRules->set_rules(
            {
                branchcode   => $code,
                categorycode => undef,
                itemtype     => undef,
                rules        => {
                    reservesallowed  => 5, holds_per_record => 5, issuelength => 14,
                    defined $value ? ( onshelfholds => $value ) : (),
                },
            }
        );
        for my $pair (@states) {
            for my $index ( 0, 1 ) {
                set_state( $items[$index], $pair->[$index], $patron{other} );
            }
            # `IsAvailableForItemLevelRequest` keeps the answer for a patron and a record for
            # the rest of the process; each case starts without it.
            Koha::Cache::Memory::Lite->flush;
            my @answers;
            my $offered = 0;
            for my $item ( map { Koha::Items->find( $_->itemnumber ) } @items ) {
                my $status    = CanItemBeReserved( $patron{asks}, $item )->{status};
                my $available = IsAvailableForItemLevelRequest( $item, $patron{asks}, undef ) ? 1 : 0;
                $offered ||= $status eq 'OK' && $available;
                push @answers, $status, $available;
            }
            say join "\t", $value // 'none', @$pair, @answers, $offered ? 1 : 0;
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items issues reserves circulation_rules action_logs);
die $failure if $failure;

# Puts the Item in `state`: on the shelf with no status, lent to `other`, lost, ordered (a
# negative "not for loan" value), damaged, or waiting for a hold of `other`.
sub set_state {
    my ( $item, $state, $other ) = @_;
    $dbh->do( q{DELETE FROM issues WHERE itemnumber = ?},   {}, $item->itemnumber );
    $dbh->do( q{DELETE FROM reserves WHERE itemnumber = ?}, {}, $item->itemnumber );
    my $fresh = Koha::Items->find( $item->itemnumber );
    $fresh->set(
        {
            onloan     => $state eq 'lent'    ? '2099-12-31' : undef,
            itemlost   => $state eq 'lost'    ? 1            : 0,
            notforloan => $state eq 'ordered' ? -1           : 0,
            damaged    => $state eq 'damaged' ? 1            : 0,
        }
    )->store( { skip_record_index => 1 } );
    if ( $state eq 'lent' ) {
        Koha::Checkout->new(
            {
                borrowernumber => $other->borrowernumber, itemnumber => $item->itemnumber,
                date_due       => '2099-12-31 23:59:00', branchcode => $code,
            }
        )->store;
    }
    if ( $state eq 'waiting' ) {
        Koha::Hold->new(
            {
                borrowernumber => $other->borrowernumber, biblionumber => $item->biblionumber,
                itemnumber     => $item->itemnumber, branchcode => $code, priority => 0, found => 'W',
                reservedate    => '2026-12-01', waitingdate => '2026-12-01',
            }
        )->store;
    }
}
