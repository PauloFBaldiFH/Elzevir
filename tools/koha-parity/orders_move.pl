#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's own `C4::Budgets::MoveOrders` does at the year close
# (docs/specs/acquisitions/orders.md, items 22 and 28; budgets.md, item 25): which lines
# move to the fund with the same code in another budget, what each fund reports, and the
# amounts the matches get with and without the unspent amounts.
#
# The scenario is the one of `crates/elzevir-store/tests/budget_line_move.rs`: budget 1
# (closed) with funds LIV (100), INF under it (40) and RAR (50); budget 2 (active) with
# `liv` (5) and INF (0); budget 3 active and locked; budget 4 inactive. Lines of 10 each:
# LIV ordered 2 (1), received 1 (2), cancelled (3), a standing basket's line of no copies
# (7); INF new (4) and received 1 (5) with an invoice's shipping cost of 5; RAR ordered
# (6). A closed invoice adjusts LIV by 4; an open one adjusts INF by 7.
#
# Everything is inserted inside one transaction that is undone at the end (each group of
# scenarios goes back to a savepoint), and the next ids are put back exactly where they were, so the
# copy keeps none of it. No patron data is read. Run it on the disposable oracle only,
# with `perl orders_move.pl > koha-order-move-oracle.tsv` inside `koha-shell library`.
use Modern::Perl;
use C4::Context;
use C4::Budgets qw( MoveOrders );
use Koha::Database;

binmode STDOUT, ':encoding(UTF-8)';

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(
    aqbooksellers aqbudgetperiods aqbudgets aqbasket aqorders aqinvoices
    aqinvoice_adjustments biblio biblioitems action_logs zebraqueue
);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
my @out;
$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO aqbooksellers (name, active) VALUES ('Livraria Ficticia', 1)});
    my $vendor = $dbh->last_insert_id( undef, undef, 'aqbooksellers', 'id' );
    $dbh->do(q{INSERT INTO biblio (title, datecreated) VALUES ('Romance ficticio', '2026-03-01')});
    my $biblio = $dbh->last_insert_id( undef, undef, 'biblio', 'biblionumber' );
    $dbh->do( q{INSERT INTO biblioitems (biblionumber) VALUES (?)}, undef, $biblio );

    # Budgets 1 to 4, as the Elzevir test names them.
    my %budget;
    for (
        [ 1, '2026-01-01', '2026-12-31', 0, 0, 'Livros 2026' ],
        [ 2, '2027-01-01', '2027-12-31', 1, 0, 'Livros 2027' ],
        [ 3, '2027-01-01', '2027-12-31', 1, 1, 'Trancado' ],
        [ 4, '2027-01-01', '2027-12-31', 0, 0, 'Inativo' ],
        )
    {
        my ( $name, $first, $last, $active, $locked, $description ) = @$_;
        $dbh->do(
            q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate,
              budget_period_active, budget_period_locked, budget_period_description)
              VALUES (?, ?, ?, ?, ?)}, undef, $first, $last, $active, $locked, $description
        );
        $budget{$name} = $dbh->last_insert_id( undef, undef, 'aqbudgetperiods', 'budget_period_id' );
    }
    my %name_of = reverse %budget;
    my %fund;
    my $fund = sub {
        my ( $budget, $code, $name, $amount, $parent ) = @_;
        $dbh->do(
            q{INSERT INTO aqbudgets (budget_period_id, budget_parent_id, budget_code, budget_name,
              budget_amount) VALUES (?, ?, ?, ?, ?)}, undef, $budget{$budget}, $parent, $code, $name, $amount
        );
        return $fund{"$budget:$code"} = $dbh->last_insert_id( undef, undef, 'aqbudgets', 'budget_id' );
    };
    my $liv = $fund->( 1, 'LIV', 'Livros', 100, undef );
    $fund->( 1, 'INF', 'Infantis', 40, $liv );
    $fund->( 1, 'RAR', 'Raros', 50, undef );
    $fund->( 2, 'liv', 'Livros',   5, undef );
    $fund->( 2, 'INF', 'Infantis', 0, undef );
    $fund->( 3, 'LIV', 'Livros',   0, undef );
    my %code_of = map { $fund{$_} => ( split /:/, $_ )[1] } keys %fund;

    my %basket;
    for ( [ 1, 'Livros', 0 ], [ 2, 'Jornais', 1 ] ) {
        my ( $name, $title, $standing ) = @$_;
        $dbh->do(
            q{INSERT INTO aqbasket (basketname, booksellerid, is_standing, creationdate)
              VALUES (?, ?, ?, '2026-03-01')}, undef, $title, $vendor, $standing
        );
        $basket{$name} = $dbh->last_insert_id( undef, undef, 'aqbasket', 'basketno' );
    }
    my %line;
    for (
        [ 1, 1, '1:LIV', 2, 0, 'ordered' ],
        [ 2, 1, '1:LIV', 1, 1, 'complete' ],
        [ 3, 1, '1:LIV', 3, 0, 'cancelled' ],
        [ 4, 1, '1:INF', 1, 0, 'new' ],
        [ 5, 1, '1:INF', 1, 1, 'complete' ],
        [ 6, 1, '1:RAR', 1, 0, 'ordered' ],
        [ 7, 2, '1:LIV', 0, 0, 'ordered' ],
        )
    {
        my ( $name, $basket, $fund_name, $quantity, $received, $status ) = @$_;
        $dbh->do(
            q{INSERT INTO aqorders (basketno, biblionumber, budget_id, quantity, quantityreceived,
              orderstatus, datecancellationprinted, entrydate, listprice, rrp, ecost, unitprice,
              rrp_tax_included, rrp_tax_excluded, ecost_tax_included, ecost_tax_excluded,
              unitprice_tax_included, unitprice_tax_excluded, tax_rate_on_ordering, tax_value_on_ordering)
              VALUES (?, ?, ?, ?, ?, ?, ?, '2026-03-01', 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 0, 0)},
            undef, $basket{$basket}, $biblio, $fund{$fund_name}, $quantity, $received, $status,
            $status eq 'cancelled' ? '2026-04-01' : undef
        );
        $line{$name} = $dbh->last_insert_id( undef, undef, 'aqorders', 'ordernumber' );
    }
    my %invoice;
    for ( [ 1, 'NF-1', 5, '1:INF', undef ], [ 2, 'NF-2', undef, undef, '2026-06-01' ], [ 3, 'NF-3', undef, undef, undef ] ) {
        my ( $name, $number, $shipping, $shipping_fund, $closed ) = @$_;
        $dbh->do(
            q{INSERT INTO aqinvoices (invoicenumber, booksellerid, shipmentcost, shipmentcost_budgetid,
              closedate) VALUES (?, ?, ?, ?, ?)}, undef, $number, $vendor, $shipping,
            $shipping_fund ? $fund{$shipping_fund} : undef, $closed
        );
        $invoice{$name} = $dbh->last_insert_id( undef, undef, 'aqinvoices', 'invoiceid' );
    }
    $dbh->do(
        q{INSERT INTO aqinvoice_adjustments (invoiceid, adjustment, budget_id, encumber_open)
          VALUES (?, 4, ?, 0), (?, 7, ?, 0)}, undef, $invoice{2}, $fund{'1:LIV'}, $invoice{3}, $fund{'1:INF'}
    );

    # Where each line is, and each fund's amount in the budget the lines went to.
    my $state = sub {
        my ($scenario) = @_;
        for my $name ( sort keys %line ) {
            my ($budget_id) = $dbh->selectrow_array( q{SELECT budget_id FROM aqorders WHERE ordernumber = ?},
                undef, $line{$name} );
            my ($period) = $dbh->selectrow_array( q{SELECT budget_period_id FROM aqbudgets WHERE budget_id = ?},
                undef, $budget_id );
            push @out, join "\t", $scenario, "line $name", "$name_of{$period} $code_of{$budget_id}";
        }
        for my $name ( sort keys %fund ) {
            my ($amount) = $dbh->selectrow_array( q{SELECT budget_amount FROM aqbudgets WHERE budget_id = ?},
                undef, $fund{$name} );
            push @out, join "\t", $scenario, "amount $name", sprintf( '%.2f', $amount );
        }
    };
    my $move = sub {
        my ( $scenario, $from, $to, $unspent ) = @_;
        my $report = MoveOrders(
            {
                from_budget_period_id  => $budget{$from},
                to_budget_period_id    => defined $to ? $budget{$to} : 999_999_999,
                move_remaining_unspent => $unspent,
            }
        );
        if ( !$report ) {
            push @out, join "\t", $scenario, 'report', 'nothing';
        } else {
            for my $fund ( sort { $code_of{ $a->{budget}{budget_id} } cmp $code_of{ $b->{budget}{budget_id} } } @$report ) {
                my $code = $code_of{ $fund->{budget}{budget_id} };
                push @out, join "\t", $scenario, "fund $code",
                    $fund->{moved}
                    ? sprintf( 'lines %d, unspent %.2f', scalar @{ $fund->{orders_moved} }, $fund->{unspent_moved} )
                    : $fund->{error};
            }
        }
        $state->($scenario);
    };

    # Each group of scenarios starts from what was inserted above.
    $dbh->do('SAVEPOINT start');
    $move->( 'unspent', 1, 2, 1 );
    $dbh->do('ROLLBACK TO SAVEPOINT start');
    $move->( 'kept',  1, 2, 0 );
    $move->( 'again', 1, 2, 0 );
    $dbh->do('ROLLBACK TO SAVEPOINT start');
    $move->( 'same',     1, 1,     1 );
    $move->( 'unknown',  1, undef, 1 );
    $move->( 'inactive', 1, 4,     1 );
    $move->( 'locked',   1, 3,     1 );
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
say for @out;
