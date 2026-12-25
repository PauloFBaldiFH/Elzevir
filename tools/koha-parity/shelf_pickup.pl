#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which pickup branches Koha's OPAC hold form closes because the title is on the
# shelf there, under `OPACHoldsIfAvailableAtPickup` and its list of patron categories
# (docs/specs/circulation/holds.md, item 4.10; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-shelf-pickup-oracle.tsv`.
#
# `opac-reserve.pl` decides it twice: when it draws the form (`not_available_at`, an option
# the patron cannot choose) and when the form is sent (`items_available`). The script
# computes those same expressions, with the same Koha calls, for a fictional record with one
# Item at the pickup branch, in each state, or none there. Each preference is given to this
# process only, through Koha's `OVERRIDE_SYSPREF_` variable, so no preference is written.
# Two fictional branches, a patron category, an Item type, two patrons, the record and its
# Items are inserted inside one transaction that is undone at the end, so only a gap in the
# next ids is left. The script prints one tab-separated line per case: the value of the preference,
# whether the patron's category is on the list, the state of the Item at the pickup branch,
# whether the form closes that branch, and whether the form, once sent, is refused. No
# patron data. Run it on the disposable oracle only, feeding it to `koha-shell library` on
# its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use Koha::Cache::Memory::Lite;
use Koha::Checkout;
use Koha::Database;
use Koha::Hold;
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTPICK';
my $away   = 'FICTAWAY';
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

my %state = (
    shelf       => {},
    lent        => { onloan     => '2099-12-31' },
    ordered     => { notforloan => -1 },
    reference   => { notforloan => 1 },
    lost        => { itemlost   => 1 },
    damaged     => { damaged    => 1 },
    withdrawn   => { withdrawn  => 1 },
    waiting     => {},
    'lent+shelf' => {},
);

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/shelf_pickup.pl";
say "# OPACHoldsIfAvailableAtPickup\tcategory listed\tItem at the pickup branch\tform closes it\tsent form refused";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)},
        {}, $_ ) for $code, $away;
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
    my $number = 0;
    my $add    = sub {
        my ( $biblionumber, $at, $fields ) = @_;
        return Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $at, holdingbranch => $at, itype => $code,
                barcode      => "$code-" . $number++, %$fields,
            }
        )->store;
    };
    my $lend = sub {
        Koha::Checkout->new(
            {
                borrowernumber => $patron{other}->borrowernumber, itemnumber => shift->itemnumber,
                date_due       => '2099-12-31 23:59:00', branchcode => $code,
            }
        )->store;
    };
    my %record;
    for my $name ( 'none', sort keys %state ) {
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        $record{$name} = $biblionumber;
        $add->( $biblionumber, $away, {} );
        next if $name eq 'none';
        my $item = $add->( $biblionumber, $code, $state{$name} );
        $lend->($item) if $name eq 'lent';
        $lend->( $add->( $biblionumber, $code, { onloan => '2099-12-31' } ) ) if $name eq 'lent+shelf';
        Koha::Hold->new(
            {
                borrowernumber => $patron{other}->borrowernumber, biblionumber => $biblionumber,
                itemnumber     => $item->itemnumber, branchcode => $code, priority => 0, found => 'W',
                reservedate    => '2026-12-01', waitingdate => '2026-12-01',
            }
        )->store if $name eq 'waiting';
    }

    for my $case ( [ 1, '' ], [ 0, '' ], [ 0, $code ], [ 0, $away ] ) {
        local $ENV{OVERRIDE_SYSPREF_OPACHoldsIfAvailableAtPickup}           = $case->[0];
        local $ENV{OVERRIDE_SYSPREF_OPACHoldsIfAvailableAtPickupExceptions} = $case->[1];
        Koha::Cache::Memory::Lite->flush;
        # `opac-reserve.pl`, before anything else.
        my $can_place_hold_if_available_at_pickup = C4::Context->preference('OPACHoldsIfAvailableAtPickup');
        unless ($can_place_hold_if_available_at_pickup) {
            my @patron_categories = split ',', C4::Context->preference('OPACHoldsIfAvailableAtPickupExceptions');
            if (@patron_categories) {
                my $categorycode = $patron{asks}->categorycode;
                $can_place_hold_if_available_at_pickup = grep { $_ eq $categorycode } @patron_categories;
            }
        }
        for my $name ( 'none', sort keys %state ) {
            my ( $closed, $refused ) = ( 0, 0 );
            unless ($can_place_hold_if_available_at_pickup) {
                # The form, for each Item of the record.
                my @not_available_at;
                for my $item ( Koha::Items->search( { biblionumber => $record{$name} } )->as_list ) {
                    my $items_in_this_library = Koha::Items->search(
                        { biblionumber => $item->biblionumber, holdingbranch => $item->holdingbranch, notforloan => 0 } );
                    my $nb_of_items_issued =
                        $items_in_this_library->search( { 'issue.itemnumber' => { not => undef } }, { join => 'issue' } )
                        ->count;
                    if ( $items_in_this_library->count > $nb_of_items_issued ) {
                        push @not_available_at, $item->holdingbranch;
                    }
                }
                $closed = ( grep { $_ eq $code } @not_available_at ) ? 1 : 0;
                # The form once sent.
                my $items_in_this_library =
                    Koha::Items->search( { biblionumber => $record{$name}, holdingbranch => $code } );
                my $nb_of_items_issued =
                    $items_in_this_library->search( { 'issue.itemnumber' => { not => undef } }, { join => 'issue' } )
                    ->count;
                my $nb_of_items_unavailable =
                    $items_in_this_library->search( { -or => { lost => { '!=' => 0 }, damaged => { '!=' => 0 }, } } );
                $refused = ( $items_in_this_library->count > $nb_of_items_issued + $nb_of_items_unavailable ) ? 1 : 0;
            }
            say join "\t", $case->[0], $case->[1] eq $code ? 1 : 0, $name, $closed, $refused;
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
