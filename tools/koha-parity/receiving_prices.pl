#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the prices Koha stores when an order line is received (docs/specs/acquisitions/
# receiving.md, item 13): what `Koha::Acquisition::Order::populate_with_prices_for_receiving`
# and `C4::Acquisition::ModReceiveOrder` leave in `aqorders` for receipts in full and in
# part, at the offered price and at another, with the vendor's invoice prices with and
# without tax, in another currency, on another fund, and of a standing line, with
# `OrderPriceRounding` empty and `nearest_cent`.
#
# Each receipt is given as `acqui/finishreceive.pl` receives it from `orderreceive.tt`:
# the unit price as the page fills it (the offered price, `format_price` of the line's
# unit price or estimated cost; or the invoice price times the currency's rate,
# `toFixed(2)`), the tax rate on receiving, the copies received and the fund. The line is
# made first as `order_prices.pl` makes it.
#
# A budget, two funds per vendor and rounding, two vendors (prices with and without tax),
# a basket and a standing basket each, an invoice each, a currency, a record and the lines
# are inserted inside one transaction that is undone at the end, and the next ids are put
# back as they were, so the copy keeps none of them. The record is two bare rows, so no
# search index sees it. The preference is answered in this process only (as
# `t::lib::Mocks::mock_preference` does).
#
# Run it on the disposable oracle only:
# `koha-shell library -c 'perl receiving_prices.pl' > koha-receiving-prices-oracle.tsv`.
use Modern::Perl;
use C4::Context;
use C4::Acquisition qw( AddInvoice ModReceiveOrder );
use Koha::Acquisition::Currencies;
use Koha::Acquisition::Order;
use Koha::Acquisition::Orders;
use Koha::Database;

binmode STDOUT, ':encoding(UTF-8)';

# The foreign currency's rate.
my $rate = '5.12345';

# A line: retail price, estimated cost, unit price ('' takes the estimated cost), discount,
# tax rate on ordering, quantity, standing (0|1), then its receipts in order. A receipt:
# the price ('offer' for the offered one, 'invoice:<price>' for an invoice price in the
# foreign currency, or a price as typed), the tax rate on receiving, the copies received,
# and the fund ('same' or 'other').
my @lines = (
    [ '33.33',  '29.99', '',      '10',   '0.12', 3,  0, [ 'offer', '0.12', 3, 'same' ] ],
    [ '33.33',  '29.99', '',      '10',   '0.12', 5,  0, [ 'offer', '0.12', 2, 'same' ], [ 'offer', '0.12', 3, 'same' ] ],
    [ '33.33',  '29.99', '',      '10',   '0.12', 4,  0, [ '31.07', '0.05', 1, 'other' ], [ '30.01', '0.2', 3, 'same' ] ],
    [ '59.90',  '52.41', '31.00', '12.5', '0.2',  7,  0, [ 'offer', '0.2', 7, 'other' ] ],
    [ '59.90',  '52.41', '31.00', '12.5', '0.2',  7,  0, [ 'offer', '0.12', 4, 'same' ] ],
    [ '100.00', '100.00', '',     '0',    '0.12', 2,  0, [ 'invoice:20', '0.12', 1, 'same' ], [ 'invoice:19.5', '0.12', 1, 'same' ] ],
    [ '102.47', '87.09', '',      '15',   '0.05', 2,  0, [ '87.10', '0.05', 2, 'same' ] ],
    [ '0.70',   '0.62',  '',      '10',   '0.12', 5,  0, [ 'offer', '0.1234', 5, 'same' ] ],
    [ '45.00',  '45.00', '0',     '0',    '0.12', 2,  0, [ 'offer', '0', 2, 'same' ] ],
    [ '25.90',  '23.95', '',      '7.5',  '0.1234', 3, 1, [ 'offer', '0.1234', 2, 'same' ], [ '24.99', '0.1234', 5, 'other' ] ],
    [ '1234.57', '1049.38', '',   '15',   '0.12', 13, 0, [ 'offer', '0.12', 6, 'same' ], [ '1049.37', '0.12', 7, 'same' ] ],
);

# Stored columns, in the order printed.
my @columns = qw(
    quantity quantityreceived orderstatus unitprice unitprice_tax_included
    unitprice_tax_excluded tax_rate_on_receiving tax_value_on_receiving ecost_tax_included
    ecost_tax_excluded tax_rate_on_ordering tax_value_on_ordering invoice_unitprice
    invoice_currency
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
my @counted = qw(aqbudgetperiods aqbudgets aqbooksellers aqbasket aqorders aqinvoices biblio biblioitems);
my %next    = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
my $active = Koha::Acquisition::Currencies->get_active;
my @out;

# The price the receiving page fills in for `$order` (`orderreceive.tt`).
sub offered {
    my ( $order, $included ) = @_;
    my ( $unit, $estimated ) =
        $included
        ? ( $order->unitprice_tax_included, $order->ecost_tax_included )
        : ( $order->unitprice_tax_excluded, $order->ecost_tax_excluded );
    return sprintf '%.2f', ( $unit // 0 ) > 0 ? $unit : $estimated;
}

# Every row of the line `$first`: the line itself, then the lines split from it.
sub rows {
    my ($first) = @_;
    return @{
        $dbh->selectall_arrayref(
            q{SELECT * FROM aqorders WHERE ordernumber = ? OR parent_ordernumber = ?
              ORDER BY ordernumber}, { Slice => {} }, $first, $first
        )
    };
}

$schema->storage->txn_begin;
eval {
    $dbh->do(
        q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate,
          budget_period_active, budget_period_description, budget_period_total)
          VALUES ('2027-01-01', '2027-12-31', 1, 'Ficticio', 100000)}
    );
    my $period = $dbh->last_insert_id( undef, undef, 'aqbudgetperiods', 'budget_period_id' );
    $dbh->do(q{INSERT INTO currency (currency, symbol, rate, active, archived) VALUES ('FICT', 'F$', ?, 0, 0)},
        undef, $rate);
    $dbh->do(q{INSERT INTO biblio (title, datecreated) VALUES ('Livro ficticio', '2027-01-02')});
    my $biblio = $dbh->last_insert_id( undef, undef, 'biblio', 'biblionumber' );
    $dbh->do( q{INSERT INTO biblioitems (biblionumber) VALUES (?)}, undef, $biblio );
    for my $included ( 0, 1 ) {
        $dbh->do(
            q{INSERT INTO aqbooksellers (name, listincgst, invoiceincgst) VALUES (?, ?, ?)},
            undef, "Fornecedor ficticio $included", $included, $included
        );
        my $vendor = $dbh->last_insert_id( undef, undef, 'aqbooksellers', 'id' );
        my %basket;
        for my $standing ( 0, 1 ) {
            $dbh->do(
                q{INSERT INTO aqbasket (basketname, booksellerid, is_standing, closedate)
                  VALUES ('Cesta ficticia', ?, ?, '2027-01-03')},
                undef, $vendor, $standing
            );
            $basket{$standing} = $dbh->last_insert_id( undef, undef, 'aqbasket', 'basketno' );
        }
        my $invoice_id = AddInvoice(
            invoicenumber => "NF-FICT-$included",
            booksellerid  => $vendor,
            shipmentdate  => '2027-01-04',
        );
        my $invoice = { invoiceid => $invoice_id, invoicenumber => "NF-FICT-$included" };
        for my $rounding ( 'exact', 'nearest_cent' ) {
            $answer{orderpricerounding} = $rounding eq 'exact' ? '' : 'nearest_cent';
            my %fund;
            for my $which ( 'same', 'other' ) {
                $dbh->do(
                    q{INSERT INTO aqbudgets (budget_period_id, budget_code, budget_name,
                      budget_amount) VALUES (?, ?, 'Fundo ficticio', 100000)},
                    undef, $period, "FICT-$included-$rounding-$which"
                );
                $fund{$which} = $dbh->last_insert_id( undef, undef, 'aqbudgets', 'budget_id' );
            }
            my %fund_name = reverse %fund;
            my $number    = 0;
            for my $line (@lines) {
                my ( $retail, $estimated, $unit, $discount, $tax, $quantity, $standing, @receipts ) =
                    @$line;
                $number++;
                my $order = Koha::Acquisition::Order->new(
                    {
                        basketno             => $basket{$standing},
                        biblionumber         => $biblio,
                        budget_id            => $fund{same},
                        quantity             => $quantity,
                        rrp                  => $retail,
                        replacementprice     => $retail,
                        ecost                => $estimated,
                        unitprice            => ( $unit eq '' ? $estimated : $unit ),
                        discount             => $discount,
                        tax_rate_on_ordering => $tax,
                        orderstatus          => 'ordered',
                    }
                );
                $order->populate_with_prices_for_ordering();
                $order->store;
                my $first = $order->ordernumber;
                my $step  = 0;
                push @out, row( $included, $rounding, $number, $step, $first, \%fund_name, $_ )
                    for rows($first);
                for my $receipt (@receipts) {
                    my ( $price, $receiving_tax, $received, $which ) = @$receipt;
                    $step++;
                    my $current = Koha::Acquisition::Orders->find($first);
                    my ( $typed, $invoice_price, $invoice_currency ) = ( $price, undef, undef );
                    if ( $price eq 'offer' ) {
                        $typed = offered( $current, $included );
                    } elsif ( $price =~ /^invoice:(.*)$/ ) {
                        ( $invoice_price, $invoice_currency ) = ( $1, 'FICT' );
                        $typed = sprintf '%.2f', $invoice_price * $rate;
                    }
                    push @out, join "\t", 'typed', $included, $rounding, $number, $step, $typed;
                    $current->set(
                        {
                            tax_rate_on_receiving => $receiving_tax,
                            unitprice             => $typed,
                            invoice_unitprice     => $invoice_price,
                            invoice_currency      => $invoice_currency,
                        }
                    );
                    $current->populate_with_prices_for_receiving();
                    ModReceiveOrder(
                        {
                            biblionumber     => $biblio,
                            order            => $current->unblessed,
                            quantityreceived => $received,
                            invoice          => $invoice,
                            budget_id        => $fund{$which},
                            datereceived     => '2027-01-05',
                            received_items   => [],
                        }
                    );
                    push @out, row( $included, $rounding, $number, $step, $first, \%fund_name, $_ )
                        for rows($first);
                }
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

# One stored row: the line itself ('line') or a line split from it ('split'), its fund,
# then the columns.
sub row {
    my ( $included, $rounding, $number, $step, $first, $fund_name, $stored ) = @_;
    my $currency = $stored->{invoice_currency};
    $currency = 'active' if defined $currency && $active && $currency eq $active->currency;
    my %shown = ( %$stored, invoice_currency => $currency );
    return join "\t", 'row', $included, $rounding, $number, $step,
        ( $stored->{ordernumber} == $first ? 'line' : 'split' ),
        $fund_name->{ $stored->{budget_id} },
        map { $shown{$_} // '-' } @columns;
}

say '# Koha ', C4::Context->preference('Version'), ' on the oracle: tools/koha-parity/receiving_prices.pl';
say '# (docs/specs/acquisitions/receiving.md, item 13). Fictional rows, inserted in a';
say '# transaction that was undone; the preference answered in the recording process only.';
say "# rate: the foreign currency's rate.";
say '# input: number, retail price, estimated cost, unit price ("" empty), discount, tax rate,';
say '# quantity, standing (0|1), then each receipt as price|tax rate|copies|fund.';
say '# typed: invoice prices include tax (0|1), rounding, input number, receipt number, the';
say '# unit price the page sends.';
say '# row: invoice prices include tax, rounding, input number, receipt number (0 before any),';
say '# line|split, fund (same|other), then ', join ', ', @columns;
say join "\t", 'rate', $rate;
my $number = 0;
for my $line (@lines) {
    my @fields = @$line[ 0 .. 6 ];
    say join "\t", 'input', ++$number, @fields, map { join '|', @$_ } @$line[ 7 .. $#$line ];
}
say for @out;
