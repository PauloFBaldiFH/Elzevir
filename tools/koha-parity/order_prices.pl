#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the prices Koha stores for an order line (docs/specs/acquisitions/orders.md,
# item 16): what `Koha::Acquisition::Order::populate_with_prices_for_ordering` and
# `store` leave in `aqorders` for lines with a discount, tax in and out of the vendor's
# list prices, a foreign currency, a typed and a zero unit price and quantities above
# one, with `OrderPriceRounding` empty and `nearest_cent`, and each fund's ordered amount
# with `CalculateFundValuesIncludingTax` on and off.
#
# Each line is given as `acqui/addorder.pl` receives it from the order form: the retail
# price, replacement price and estimated cost that `acq.js` `updateCosts` filled in
# (recorded on their own by `order_form_prices.cjs`), the unit price as typed (empty
# takes the estimated cost, as `addorder.pl` does), the discount as typed, the tax rate
# and the quantity.
#
# A budget, one fund per vendor and rounding, two vendors (list prices with and without
# tax), their baskets, a record and the lines are inserted inside one transaction that
# is undone at the end, and the next ids are put back as they were, so the copy keeps
# none of them. The record is two bare rows, so no search index sees it. The two preferences are answered in this process only (as
# `t::lib::Mocks::mock_preference` does).
#
# Run it on the disposable oracle only:
# `koha-shell library -c 'perl order_prices.pl' > koha-order-prices-oracle.tsv`.
use Modern::Perl;
use C4::Context;
use C4::Budgets qw( GetBudgetOrdered );
use Koha::Acquisition::Order;
use Koha::Database;

binmode STDOUT, ':encoding(UTF-8)';

# Retail price, estimated cost, unit price ('' for empty), discount, tax rate, quantity.
# The retail price is the replacement price too.
my @lines = (
    [ '33.33',   '29.99',   '',      '10',   '0',      3 ],
    [ '33.33',   '29.99',   '',      '10',   '0.12',   3 ],
    [ '100.00',  '100.00',  '',      '0',    '0.12',   1 ],
    [ '102.47',  '87.09',   '',      '15',   '0.05',   2 ],
    [ '59.90',   '52.41',   '',      '12.5', '0.2',    7 ],
    [ '59.90',   '52.41',   '31.00', '12.5', '0.12',   4 ],
    [ '45.00',   '45.00',   '0',     '0',    '0.12',   2 ],
    [ '10.00',   '9.95',    '',      '0.5',  '0.12',   1 ],
    [ '10.00',   '9.90',    '',      '1',    '0.12',   1 ],
    [ '0.70',    '0.62',    '',      '10',   '0.12',   5 ],
    [ '19.99',   '19.99',   '',      '0',    '0.0725', 1000 ],
    [ '1234.57', '1049.38', '',      '15',   '0.12',   13 ],
    [ '25.90',   '23.95',   '',      '7.5',  '0.1234', 3 ],
    [ '0.01',    '0.01',    '',      '0',    '0.5',    3 ],
);

# Stored columns, in the order printed.
my @columns = qw(
    rrp replacementprice ecost unitprice discount tax_rate_on_ordering quantity
    rrp_tax_included rrp_tax_excluded ecost_tax_included ecost_tax_excluded
    unitprice_tax_included unitprice_tax_excluded tax_value_on_ordering
);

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

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(aqbudgetperiods aqbudgets aqbooksellers aqbasket aqorders biblio biblioitems);
my %next    = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
my @out;
$schema->storage->txn_begin;
eval {
    $dbh->do(
        q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate,
          budget_period_active, budget_period_description, budget_period_total)
          VALUES ('2027-01-01', '2027-12-31', 1, 'Ficticio', 100000)}
    );
    my $period = $dbh->last_insert_id( undef, undef, 'aqbudgetperiods', 'budget_period_id' );
    $dbh->do(q{INSERT INTO biblio (title, datecreated) VALUES ('Livro ficticio', '2027-01-02')});
    my $biblio = $dbh->last_insert_id( undef, undef, 'biblio', 'biblionumber' );
    $dbh->do( q{INSERT INTO biblioitems (biblionumber) VALUES (?)}, undef, $biblio );
    for my $included ( 0, 1 ) {
        $dbh->do(
            q{INSERT INTO aqbooksellers (name, listincgst, invoiceincgst) VALUES (?, ?, ?)},
            undef, "Fornecedor ficticio $included", $included, $included
        );
        my $vendor = $dbh->last_insert_id( undef, undef, 'aqbooksellers', 'id' );
        $dbh->do(
            q{INSERT INTO aqbasket (basketname, booksellerid) VALUES ('Cesta ficticia', ?)},
            undef, $vendor
        );
        my $basket = $dbh->last_insert_id( undef, undef, 'aqbasket', 'basketno' );
        for my $rounding ( 'exact', 'nearest_cent' ) {
            $answer{orderpricerounding} = $rounding eq 'exact' ? '' : 'nearest_cent';
            $dbh->do(
                q{INSERT INTO aqbudgets (budget_period_id, budget_code, budget_name,
                  budget_amount) VALUES (?, ?, 'Fundo ficticio', 100000)},
                undef, $period, "FICT-$included-$rounding"
            );
            my $fund   = $dbh->last_insert_id( undef, undef, 'aqbudgets', 'budget_id' );
            my $number = 0;
            for my $line (@lines) {
                my ( $retail, $estimated, $unit, $discount, $tax, $quantity ) = @$line;
                $number++;
                my $order = Koha::Acquisition::Order->new(
                    {
                        basketno             => $basket,
                        biblionumber         => $biblio,
                        budget_id            => $fund,
                        quantity             => $quantity,
                        rrp                  => $retail,
                        replacementprice     => $retail,
                        ecost                => $estimated,
                        unitprice            => ( $unit eq '' ? $estimated : $unit ),
                        discount             => $discount,
                        tax_rate_on_ordering => $tax,
                    }
                );
                $order->populate_with_prices_for_ordering();
                $order->store;
                my $stored = $dbh->selectrow_hashref(
                    q{SELECT * FROM aqorders WHERE ordernumber = ?}, undef,
                    $order->ordernumber
                );
                push @out, join "\t", 'line', $included, $rounding, $number,
                    map { $stored->{$_} // '-' } @columns;
            }
            for my $fund_tax ( 'included', 'excluded' ) {
                $answer{calculatefundvaluesincludingtax} = $fund_tax eq 'included' ? 1 : 0;
                push @out, join "\t", 'ordered', $included, $rounding, $fund_tax,
                    sprintf '%.6f', GetBudgetOrdered($fund);
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; each
# goes back to what it was.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;

say '# Koha ', C4::Context->preference('Version'), ' on the oracle: tools/koha-parity/order_prices.pl';
say '# (docs/specs/acquisitions/orders.md, item 16). Fictional rows, inserted in a transaction';
say '# that was undone; preferences answered in the recording process only.';
say '# input: number, retail price, estimated cost, unit price ("" empty), discount, tax rate,';
say '# quantity.';
say '# line: list prices include tax (0|1), rounding (exact|nearest_cent), input number, then';
say '# ', join ', ', @columns;
say '# ordered: list prices include tax, rounding, fund values (included|excluded), then';
say '# GetBudgetOrdered for the fund that holds those lines.';
my $number = 0;
say join "\t", 'input', ++$number, @$_ for @lines;
say for @out;
