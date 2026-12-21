#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's OPAC hold form offers under each value of the circulation rule
# `opacitemholds` (docs/specs/circulation/holds.md, item 4.9; evolution roadmap item W2-20),
# in `crates/elzevir-store/tests/data/koha-opac-item-holds-oracle.tsv`.
#
# `opac-reserve.pl` walks the Items of the record. An Item the patron may hold
# (`CanItemBeReserved` says OK and `IsAvailableForItemLevelRequest` says 1) counts towards
# "the record may be held" (`holdable`); when, in addition, `get_opacitemholds_policy` for
# it is not "N", the Item may be chosen (`available`), and "F" sets `force_hold`. The form
# offers "a specific item" when some Item may be chosen (`itemholdable`), and "next
# available item" when the record may be held and the patron is not forced to choose
# (`opac-reserve.tt`: the radio is left out under `force_hold`, and without
# `itemholdable` the hold is a record hold). The script computes those same expressions,
# with the same Koha calls, for a fictional record with two lent Items, A and B, of two
# fictional Item types, under six pairs of values (no rule, N, Y, F) of `opacitemholds`
# for each type. A fictional branch, patron category, two Item types, two patrons, the
# record, its Items and two checkouts are inserted inside one transaction that is undone
# at the end, and the next ids are put back, so the copy keeps none of it. The script
# prints one tab-separated line per case: the value for A's type and for B's (`none`
# without a rule), whether A and whether B may be chosen, whether "next available item"
# is offered, and whether "a specific item" is offered. No patron data. Run it on the
# disposable oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Reserves qw( CanItemBeReserved IsAvailableForItemLevelRequest );
use Koha::Cache::Memory::Lite;
use Koha::Checkout;
use Koha::CirculationRules;
use Koha::Database;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTOPAC';
my @types  = ( "${code}A", "${code}B" );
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

my @cases = (
    [ undef, undef ],
    [ 'N',   'N' ],
    [ 'Y',   'Y' ],
    [ 'F',   'F' ],
    [ 'N',   'Y' ],
    [ 'Y',   'F' ],
);

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/opac_item_holds.pl";
say "# A opacitemholds\tB opacitemholds\tA chosen\tB chosen\tnext available\tspecific item";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)},
        {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $_ ) for @types;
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
        my $item = Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $types[$_],
                barcode      => "$code-$_", onloan => '2099-12-31',
            }
        )->store;
        Koha::Checkout->new(
            {
                borrowernumber => $patron{other}->borrowernumber, itemnumber => $item->itemnumber,
                date_due       => '2099-12-31 23:59:00', branchcode => $code,
            }
        )->store;
        $item;
    } 0, 1;

    for my $case (@cases) {
        $dbh->do( q{DELETE FROM circulation_rules WHERE branchcode = ? OR categorycode = ?}, {}, $code, $code );
        Koha::CirculationRules->set_rules(
            {
                branchcode   => $code,
                categorycode => undef,
                itemtype     => undef,
                rules        => { reservesallowed => 5, holds_per_record => 5, issuelength => 14, onshelfholds => 1 },
            }
        );
        for my $index ( 0, 1 ) {
            next unless defined $case->[$index];
            Koha::CirculationRules->set_rules(
                {
                    branchcode   => $code,
                    categorycode => undef,
                    itemtype     => $types[$index],
                    rules        => { opacitemholds => $case->[$index] },
                }
            );
        }
        Koha::Cache::Memory::Lite->flush;
        # `opac-reserve.pl`, the loop over the record's Items and what follows it.
        my ( $copies, $choosable, $force_hold, @chosen ) = ( 0, 0, 0 );
        for my $item ( map { Koha::Items->find( $_->itemnumber ) } @items ) {
            my $allowed = CanItemBeReserved( $patron{asks}, $item, undef )->{status} eq 'OK'
                && IsAvailableForItemLevelRequest( $item, $patron{asks}, undef );
            my $chosen = 0;
            if ($allowed) {
                my $policy =
                    Koha::CirculationRules->get_opacitemholds_policy( { item => $item, patron => $patron{asks} } )
                    // '';
                if ( $policy ne 'N' ) {
                    $chosen = 1;
                    $choosable++;
                    $force_hold = 1 if $policy eq 'F';
                }
                $copies++;
            }
            push @chosen, $chosen;
        }
        my $holdable     = $copies > 0;
        my $itemholdable = $holdable && $choosable > 0;
        my $next         = $holdable && !( $itemholdable && $force_hold );
        say join "\t", map( { $_ // 'none' } @$case ), @chosen, $next ? 1 : 0, $itemholdable ? 1 : 0;
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items issues circulation_rules action_logs);
die $failure if $failure;
