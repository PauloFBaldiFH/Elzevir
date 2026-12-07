#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's fund totals (docs/specs/acquisitions/budgets.md, items 17 to 19): what
# `C4::Budgets::GetBudgetOrdered`, `GetBudgetSpent`, `GetBudgetHierarchyOrdered` and
# `GetBudgetHierarchySpent` return for each fund of a fictional budget, with
# `CalculateFundValuesIncludingTax` on and off and `OrderPriceRounding` empty and
# `nearest_cent`, and what MariaDB's `CAST(x*100 AS SIGNED)/100` makes of a few prices.
#
# The budget, its funds, a vendor, a basket, order lines and invoices are inserted inside
# one transaction that is undone at the end, and the next ids are put back afterwards,
# so the copy keeps none of them. The two preferences are answered in this process only
# (as `t::lib::Mocks::mock_preference` does), so nothing is written to the preferences or
# their cache. The output lists the funds, lines, invoices and adjustments as given, then
# the totals, with funds and invoices numbered from 1 in the order given here.
#
# Run it on the disposable oracle only:
# `koha-shell library -c 'perl fund_totals.pl' > koha-fund-totals-oracle.tsv`.
use Modern::Perl;
use C4::Context;
use C4::Budgets qw(
    GetBudgetOrdered GetBudgetSpent GetBudgetHierarchyOrdered GetBudgetHierarchySpent
);
use Koha::Database;

binmode STDOUT, ':encoding(UTF-8)';

# Fund number, parent number ('-' for none), allocated amount.
my @funds = (
    [ 1, '-', '1000.000000' ],
    [ 2, 1,   '400.000000' ],
    [ 3, 2,   '100.000000' ],
    [ 4, 1,   '300.000000' ],
    [ 5, '-', '500.000000' ],
    [ 6, '-', '50.000000' ],
);

# Fund, quantity, quantity received, cancelled, estimated cost with and without tax,
# unit price with and without tax ('-' for NULL). The prices carry half cents, a negative
# cost, unknown prices and a line both received and cancelled.
my @lines = (
    [ 1, 3, 0, 0, '29.997000', '27.270000', '-', '-' ],
    [ 1, 2, 0, 0, '10.005000', '9.095000', '-', '-' ],
    [ 1, 1, 0, 0, '-', '-', '-', '-' ],
    [ 2, 2, 2, 0, '12.344000', '11.222000', '12.345000', '11.222500' ],
    [ 2, 1, 1, 0, '7.500000', '6.800000', '-', '-' ],
    [ 2, 5, 0, 1, '100.000000', '90.000000', '-', '-' ],
    [ 2, 1, 0, 0, '-3.335000', '-3.030000', '-', '-' ],
    [ 3, 4, 4, 0, '0.010000', '0.009000', '0.004999', '0.004000' ],
    [ 3, 1, 0, 0, '0.005000', '0.004500', '-', '-' ],
    [ 4, 1, 1, 0, '49.000000', '44.550000', '50.125000', '-' ],
    [ 4, 0, 0, 0, '99.000000', '90.000000', '-', '-' ],
    [ 4, 2, 2, 1, '20.000000', '18.000000', '20.000000', '18.000000' ],
    [ 4, 3, 1, 0, '2.500000', '2.270000', '2.505000', '2.275000' ],
);

# Closed, shipping fund ('-' for none), shipping cost ('-' for none), then adjustments
# as [fund or '-', amount, encumber while open].
my @invoices = (
    [ 0, 1, '15.555000', [ [ 1, '5.555000', 1 ], [ 1, '2.000000', 0 ], [ 2, '-1.250000', 1 ], [ '-', '3.000000', 1 ] ] ],
    [ 1, 3, '4.444000', [ [ 4, '7.777000', 0 ], [ 2, '-2.500000', 1 ] ] ],
    [ 0, '-', '9.990000', [] ],
    [ 1, 6, '1.111000', [ [ 6, '0.333333', 1 ] ] ],
);

# Prices whose rounding to the cent is recorded on its own.
my @prices = qw(
    10.005000 10.004999 -10.005000 0.005000 -0.005000 0.004999 1234.565000 29.997000 12.345000
    -3.335000 2.505000 0.995000 -0.995000
);

# The two preferences, answered here; every other one comes from the copy.
my %answer;
{
    no warnings 'redefine';
    my $preference = \&C4::Context::preference;
    *C4::Context::preference = sub {
        my ( $self, $name ) = @_;
        return $answer{ lc $name } if exists $answer{ lc $name };
        return $preference->(@_);
    };
}

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
$schema->storage->txn_begin;
eval {
    $dbh->do(
        q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate,
          budget_period_active, budget_period_description, budget_period_total)
          VALUES ('2027-01-01', '2027-12-31', 1, 'Ficticio', 5000)}
    );
    my $period = $dbh->last_insert_id( undef, undef, 'aqbudgetperiods', 'budget_period_id' );
    my %fund_id;
    for my $fund (@funds) {
        my ( $number, $parent, $allocated ) = @$fund;
        $dbh->do(
            q{INSERT INTO aqbudgets (budget_period_id, budget_parent_id, budget_code,
              budget_name, budget_amount) VALUES (?, ?, ?, ?, ?)},
            undef, $period, ( $parent eq '-' ? undef : $fund_id{$parent} ),
            "FICT-$number", "Fundo ficticio $number", $allocated
        );
        $fund_id{$number} = $dbh->last_insert_id( undef, undef, 'aqbudgets', 'budget_id' );
    }
    $dbh->do(q{INSERT INTO aqbooksellers (name) VALUES ('Fornecedor ficticio')});
    my $vendor = $dbh->last_insert_id( undef, undef, 'aqbooksellers', 'id' );
    $dbh->do( q{INSERT INTO aqbasket (basketname, booksellerid) VALUES ('Cesta ficticia', ?)}, undef, $vendor );
    my $basket = $dbh->last_insert_id( undef, undef, 'aqbasket', 'basketno' );
    for my $line (@lines) {
        my ( $fund, $quantity, $received, $cancelled, @costs ) = @$line;
        $dbh->do(
            q{INSERT INTO aqorders (basketno, budget_id, quantity, quantityreceived,
              datecancellationprinted, orderstatus, ecost_tax_included, ecost_tax_excluded,
              unitprice_tax_included, unitprice_tax_excluded)
              VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)},
            undef, $basket, $fund_id{$fund}, $quantity, $received,
            ( $cancelled ? '2027-03-01' : undef ),
            ( $cancelled ? 'cancelled' : $received ? 'complete' : 'ordered' ),
            map { $_ eq q{-} ? undef : $_ } @costs
        );
    }
    my $number = 0;
    for my $invoice (@invoices) {
        my ( $closed, $fund, $shipping, $adjustments ) = @$invoice;
        $number++;
        $dbh->do(
            q{INSERT INTO aqinvoices (invoicenumber, booksellerid, closedate,
              shipmentcost, shipmentcost_budgetid) VALUES (?, ?, ?, ?, ?)},
            undef, "NF-FICT-$number", $vendor, ( $closed ? '2027-03-15' : undef ),
            ( $shipping eq '-' ? undef : $shipping ), ( $fund eq '-' ? undef : $fund_id{$fund} )
        );
        my $invoice_id = $dbh->last_insert_id( undef, undef, 'aqinvoices', 'invoiceid' );
        for my $adjustment (@$adjustments) {
            my ( $adjusted, $amount, $encumber ) = @$adjustment;
            $dbh->do(
                q{INSERT INTO aqinvoice_adjustments (invoiceid, adjustment, reason,
                  budget_id, encumber_open) VALUES (?, ?, 'Ajuste ficticio', ?, ?)},
                undef, $invoice_id, $amount, ( $adjusted eq '-' ? undef : $fund_id{$adjusted} ),
                $encumber
            );
        }
    }

    say '# Koha ', C4::Context->preference('Version'), ' on the oracle: tools/koha-parity/fund_totals.pl';
    say '# (docs/specs/acquisitions/budgets.md, items 17 to 19). Fictional rows, inserted in a';
    say '# transaction that was undone; preferences answered in the recording process only.';
    say '# fund: number, parent, allocated.';
    say '# line: fund, quantity, quantity received, cancelled, estimated cost with and without';
    say '# tax, unit price with and without tax ("-" for NULL).';
    say '# invoice: number, closed, shipping fund, shipping cost.';
    say '# adjustment: invoice, fund, amount, encumber while open.';
    say '# totals: tax (included|excluded), rounding (exact|nearest_cent), fund, then';
    say '# GetBudgetOrdered, GetBudgetSpent, GetBudgetHierarchyOrdered, GetBudgetHierarchySpent.';
    say '# cast: price, then CAST(price*100 AS SIGNED)/100 as MariaDB computes it.';
    say join "\t", 'fund', @$_ for @funds;
    say join "\t", 'line', @$_ for @lines;
    $number = 0;
    for my $invoice (@invoices) {
        my ( $closed, $fund, $shipping, $adjustments ) = @$invoice;
        $number++;
        say join "\t", 'invoice', $number, $closed, $fund, $shipping;
        say join "\t", 'adjustment', $number, @$_ for @$adjustments;
    }
    for my $tax ( 'included', 'excluded' ) {
        for my $rounding ( 'exact', 'nearest_cent' ) {
            $answer{calculatefundvaluesincludingtax} = $tax eq 'included' ? 1 : 0;
            $answer{orderpricerounding}              = $rounding eq 'exact' ? '' : 'nearest_cent';
            for my $fund (@funds) {
                my $id = $fund_id{ $fund->[0] };
                say join "\t", 'totals', $tax, $rounding, $fund->[0],
                    map { sprintf '%.6f', $_ } GetBudgetOrdered($id), GetBudgetSpent($id),
                    GetBudgetHierarchyOrdered($id), GetBudgetHierarchySpent($id);
            }
        }
    }
    my $cast = $dbh->prepare(q{SELECT CAST(CAST(? AS DECIMAL(28,6))*100 AS SIGNED)/100});
    for my $price (@prices) {
        $cast->execute($price);
        my ($rounded) = $cast->fetchrow_array;
        say join "\t", 'cast', $price, $rounded;
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the copy's highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(aqbudgetperiods aqbudgets aqbooksellers aqbasket aqorders aqinvoices aqinvoice_adjustments);
die $failure if $failure;
