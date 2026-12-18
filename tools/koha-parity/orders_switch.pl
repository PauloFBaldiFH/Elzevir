#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records fictional baskets, basket groups and order lines stored by Koha's own code
# (docs/specs/acquisitions/orders.md, items 27 and 28): two vendors (`Bookseller->store`),
# a contract (`AddContract`), a budget with two funds (`AddBudgetPeriod`, `AddBudget`),
# three baskets (`NewBasket`: one closed with `Basket->close`, one standing, one of the
# second vendor), a closed group holding the closed basket and an open one of the second
# vendor (`NewBasketgroup`), and lines through `populate_with_prices_for_ordering` and
# `store`: a foreign currency, a discount and tax, three copies with two Items linked
# (`add_item`), an uncertain price with notes and an expected day, one cancelled with a
# reason (`cancel`) and one moved to the standing basket (`TransferOrder`). Three lines are
# claimed with `claim` (docs/specs/acquisitions/late-orders.md, items 15 and 16): the
# dollar line twice, the uncertain one once and the moved one once before it moves, so its
# claim stays on the cancelled line it leaves. The records and Items are bare rows, so no
# search index sees them.
#
# The script prints the rows the switch reads, in the shape of a dump: `SHOW CREATE
# TABLE` and one `INSERT` per table, holding only the fictional rows (no branch codes, no
# patrons). Everything runs inside one transaction that is undone at the end, and the
# next ids are put back exactly where they were, so the copy keeps none of it. Run it on
# the disposable oracle only, with
# `koha-shell library -c 'perl orders_switch.pl' > koha-orders-oracle.sql`.
use Modern::Perl;
use C4::Acquisition qw( NewBasket NewBasketgroup TransferOrder );
use C4::Budgets qw( AddBudgetPeriod AddBudget );
use C4::Context;
use C4::Contract qw( AddContract );
use Koha::Acquisition::Baskets;
use Koha::Acquisition::Bookseller;
use Koha::Acquisition::Order;
use Koha::Database;

binmode STDOUT, ':encoding(UTF-8)';

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(
    aqbooksellers aqcontract aqbudgetperiods aqbudgets biblio biblioitems items aqbasket
    aqbasketgroups aqorders aqorders_claims action_logs
);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
$schema->storage->txn_begin;
eval {
    my ($usd) = $dbh->selectrow_array(q{SELECT currency FROM currency WHERE currency = 'USD'});
    die "the copy has no USD currency\n" unless $usd;
    my @vendors = map {
        Koha::Acquisition::Bookseller->new( { name => $_->[0], active => 1, listincgst => $_->[1] } )
            ->store->id
    } ( [ 'Livraria Ficticia', 0 ], [ 'Distribuidora Ficticia', 1 ] );
    my $contract = AddContract(
        {
            booksellerid => $vendors[0], contractname => 'Livros 2027',
            contractstartdate => '2027-01-01', contractenddate => '2027-12-31',
        }
    );
    my $period = AddBudgetPeriod(
        {
            budget_period_startdate => '2027-01-01', budget_period_enddate => '2027-12-31',
            budget_period_active => 1, budget_period_description => 'Ficticio 2027',
            budget_period_total => 100000,
        }
    );
    my @funds = map {
        AddBudget(
            {
                budget_period_id => $period, budget_code => $_, budget_name => "Fundo $_",
                budget_amount => 50000,
            }
        )
    } qw(LIV PER);

    # Bare records and Items, as `order_prices.pl` makes them.
    my $branch = $dbh->selectrow_array(q{SELECT branchcode FROM branches ORDER BY branchcode LIMIT 1});
    my @records;
    for my $title ( 'Atlas ficticio', 'Romance ficticio', 'Revista ficticia', 'Guia ficticio' ) {
        $dbh->do( q{INSERT INTO biblio (title, datecreated) VALUES (?, '2027-01-02')}, undef, $title );
        my $biblio = $dbh->last_insert_id( undef, undef, 'biblio', 'biblionumber' );
        $dbh->do( q{INSERT INTO biblioitems (biblionumber) VALUES (?)}, undef, $biblio );
        push @records, $biblio;
    }
    my ($biblioitem) =
        $dbh->selectrow_array( q{SELECT biblioitemnumber FROM biblioitems WHERE biblionumber = ?},
        undef, $records[0] );
    my @items;
    for ( 1 .. 2 ) {
        $dbh->do(
            q{INSERT INTO items (biblionumber, biblioitemnumber, homebranch, holdingbranch, notforloan)
              VALUES (?, ?, ?, ?, -1)}, undef, $records[0], $biblioitem, $branch, $branch
        );
        push @items, $dbh->last_insert_id( undef, undef, 'items', 'itemnumber' );
    }

    my $closed = NewBasket(
        $vendors[0], undef, 'Livros 2027', 'Sala infantil', 'Entregar de manha', $contract,
        undef, undef, 0, 'ordering'
    );
    my $standing = NewBasket( $vendors[0], undef, 'Periodicos', undef, undef, undef, undef, undef, 1 );
    my $other    = NewBasket( $vendors[1], undef, 'Outro fornecedor' );
    my $order    = sub {
        my ($fields) = @_;
        my $line = Koha::Acquisition::Order->new($fields);
        $line->populate_with_prices_for_ordering();
        return $line->store;
    };
    # A foreign currency, a discount and tax, three copies with two Items.
    my $dollars = $order->(
        {
            basketno => $closed, biblionumber => $records[0], budget_id => $funds[0],
            quantity => 3, currency => $usd, listprice => '20.00', rrp => '54.00',
            replacementprice => '54.00', ecost => '48.60', unitprice => '48.60', discount => 10,
            tax_rate_on_ordering => '0.05',
        }
    );
    $dollars->add_item($_) for @items;
    # An uncertain price, notes and an expected day.
    my $uncertain = $order->(
        {
            basketno => $closed, biblionumber => $records[1], budget_id => $funds[0], quantity => 1,
            listprice => '59.90', rrp => '59.90', replacementprice => '65.00', ecost => '52.41',
            unitprice => '31.00', discount => '12.5', tax_rate_on_ordering => '0.12',
            uncertainprice => 1, order_internalnote => 'Conferir edicao',
            order_vendornote => 'Capa dura', estimated_delivery_date => '2027-03-15',
        }
    );
    # Cancelled with a reason.
    my $cancelled = $order->(
        {
            basketno => $closed, biblionumber => $records[2], budget_id => $funds[1], quantity => 2,
            listprice => '10.00', rrp => '10.00', replacementprice => '10.00', ecost => '10.00',
            unitprice => '10.00', tax_rate_on_ordering => 0,
        }
    );
    # Moved to the standing basket before closing.
    my $moved = $order->(
        {
            basketno => $closed, biblionumber => $records[3], budget_id => $funds[1], quantity => 1,
            listprice => '25.90', rrp => '25.90', replacementprice => '25.90', ecost => '23.95',
            unitprice => '23.95', discount => '7.5', tax_rate_on_ordering => '0.1234',
        }
    );
    $order->(
        {
            basketno => $other, biblionumber => $records[1], budget_id => $funds[0], quantity => 2,
            listprice => '33.33', rrp => '33.33', replacementprice => '33.33', ecost => '29.99',
            unitprice => '29.99', discount => 10, tax_rate_on_ordering => 0,
        }
    );
    # Claimed: the dollar line twice, the uncertain one once, the moved one before it moves.
    $_->claim for $dollars, $dollars, $uncertain, $moved;
    Koha::Acquisition::Baskets->find($closed)->close;
    $cancelled = Koha::Acquisition::Orders->find( $cancelled->ordernumber );
    $cancelled->cancel( { reason => 'Esgotado na editora' } );
    TransferOrder( $moved->ordernumber, $standing );
    my $group = NewBasketgroup(
        {
            booksellerid => $vendors[0], name => 'Remessa de marco', closed => 1,
            deliverycomment => 'Portao lateral', basketlist => [$closed],
        }
    );
    my $open_group = NewBasketgroup( { booksellerid => $vendors[1], name => 'Aberto', closed => 0 } );

    my $vendor_ids = join ',', @vendors;
    my $baskets    = join ',', $closed, $standing, $other;
    dump_table( 'currency',        '1' );
    dump_table( 'aqbooksellers',   "id IN ($vendor_ids)" );
    dump_table( 'aqcontract',      "booksellerid IN ($vendor_ids)" );
    dump_table( 'aqbudgetperiods', "budget_period_id = $period" );
    dump_table( 'aqbudgets',       "budget_period_id = $period" );
    dump_table( 'aqbasketgroups',  "id IN ($group, $open_group)" );
    dump_table( 'aqbasket',        "basketno IN ($baskets)" );
    dump_table( 'aqorders',        "basketno IN ($baskets)" );
    dump_table( 'aqorders_items',  "ordernumber IN (SELECT ordernumber FROM aqorders WHERE basketno IN ($baskets))" );
    dump_table(
        'aqorders_transfers',
        "ordernumber_to IN (SELECT ordernumber FROM aqorders WHERE basketno IN ($baskets))"
    );
    dump_table( 'aqorders_claims', "ordernumber IN (SELECT ordernumber FROM aqorders WHERE basketno IN ($baskets))" );
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;

# Prints a table as a dump does: its definition, then the chosen rows, numbers bare.
sub dump_table {
    my ( $table, $where ) = @_;
    my ( undef, $create ) = $dbh->selectrow_array("SHOW CREATE TABLE `$table`");
    say "$create;";
    my $sth = $dbh->prepare("SELECT * FROM `$table` WHERE $where ORDER BY 1");
    $sth->execute;
    my @numeric = map { my $type = $_ // 0; scalar grep { $type == $_ } ( -6, -5, 2, 3, 4, 5, 6, 7, 8 ) }
        @{ $sth->{TYPE} };
    my @rows;
    while ( my $row = $sth->fetchrow_arrayref ) {
        push @rows, '(' . join( ',', map {
            !defined $row->[$_] ? 'NULL' : $numeric[$_] ? $row->[$_] : $dbh->quote( $row->[$_] )
        } 0 .. $#$row ) . ')';
    }
    say "INSERT INTO `$table` VALUES " . join( ',', @rows ) . ';' if @rows;
}
