#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the proof of receiving and invoices (docs/specs/acquisitions/receiving.md,
# item 22): a fictional budget with three funds, two vendors, their baskets, lines,
# Items and invoices, and what Koha's own code stores through a run of steps:
#
# - receipts in full and in part, at the offered price and at another, with the vendor's
#   invoice prices with and without tax, in another currency, with a change of fund and
#   of a standing line, each given as `acqui/finishreceive.pl` gives it
#   (`populate_with_prices_for_receiving`, `ModReceiveOrder`, the Items made on receiving
#   and the Items' prices and days);
# - invoices with shipping on a fund, adjustments that encumber and that do not, a credit,
#   one without a fund, a merge (`MergeInvoices`) and the closing (`CloseInvoice`);
# - undone receipts (`CancelReceipt`): in full, of a split line, of a standing line, and
#   the refusal when the parent was received in full.
#
# After each step it prints every line, Item, invoice and adjustment, and each fund's
# ordered and spent amounts (`GetBudgetOrdered`, `GetBudgetSpent`,
# `GetBudgetHierarchyOrdered`, `GetBudgetHierarchySpent`) with
# `CalculateFundValuesIncludingTax` off and on. Lines, Items, invoices and funds are named
# by the script (L1, L2.1 for the first line split from L2, I1, A), never by Koha's
# numbers, so the recording does not depend on the copy's next ids.
#
# With `before` or `after` it prints instead, in the shape of a dump (`SHOW CREATE TABLE`
# and one `INSERT` per table), the fictional rows the switch reads, as they are before
# the first receipt or after the last step.
#
# Everything is inserted inside one transaction that is undone at the end, and every
# table's next id is put back as it was, so the copy keeps none of it. The records are
# bare rows, so no search index sees them, and the Items are stored without indexing.
# The preferences are answered in this process only (as `t::lib::Mocks::mock_preference`
# does).
#
# Run it on the disposable oracle only:
# `koha-shell library -c 'perl receiving_switch.pl' > koha-receiving-oracle.tsv`,
# `... 'perl receiving_switch.pl before' > koha-receiving-before-oracle.sql` and
# `... 'perl receiving_switch.pl after' > koha-receiving-after-oracle.sql`.
use Modern::Perl;
use C4::Context;
use C4::Acquisition qw( AddInvoice ModInvoice CloseInvoice MergeInvoices ModReceiveOrder CancelReceipt );
use C4::Budgets qw( GetBudgetOrdered GetBudgetSpent GetBudgetHierarchyOrdered GetBudgetHierarchySpent );
use Koha::Acquisition::Invoice::Adjustment;
use Koha::Acquisition::Order;
use Koha::Acquisition::Orders;
use Koha::Database;
use Koha::Item;
use Koha::Items;

binmode STDOUT, ':encoding(UTF-8)';

my $mode = shift // 'steps';
die "usage: receiving_switch.pl [steps|before|after]\n" unless $mode =~ /^(steps|before|after)$/;

# The foreign currency's rate and the day of every receipt.
my $rate     = '5.12345';
my $received = '2027-02-10';

my %answer = ( orderpricerounding => '' );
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
my $today  = $dbh->selectrow_array('SELECT CAST(NOW() AS DATE)');
my %next   = map { ( $_->{Name} => $_->{Auto_increment} ) }
    grep { defined $_->{Auto_increment} } @{ $dbh->selectall_arrayref( 'SHOW TABLE STATUS', { Slice => {} } ) };

# Koha's numbers and the script's names, both ways.
my ( %fund, %vendor, %basket, %invoice, %line, %name );
my @out;

sub named {
    my ( $kind, $number ) = @_;
    return '-' unless defined $number;
    return $name{$kind}{$number} // "?$number";
}

$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICT', 'Biblioteca Ficticia')});
    $dbh->do(q{INSERT INTO currency (currency, symbol, rate, active, archived) VALUES ('FICT', 'F$', ?, 0, 0)},
        undef, $rate);
    # The copy may have no reasons for adjustments yet.
    $dbh->do(q{INSERT IGNORE INTO authorised_value_categories (category_name) VALUES ('ADJ_REASON')});
    $dbh->do(
        q{INSERT INTO authorised_values (category, authorised_value, lib)
          VALUES ('ADJ_REASON', 'FICT-FRETE', 'Frete ficticio')}
    );
    $dbh->do(
        q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate,
          budget_period_active, budget_period_description, budget_period_total)
          VALUES ('2027-01-01', '2027-12-31', 1, 'Compras 2027 (ficticio)', 2000)}
    );
    my $period = $dbh->last_insert_id( undef, undef, 'aqbudgetperiods', 'budget_period_id' );
    for my $fund ( [ 'A', undef, 1000 ], [ 'A1', 'A', 300 ], [ 'B', undef, 500 ] ) {
        my ( $code, $parent, $amount ) = @$fund;
        $dbh->do(
            q{INSERT INTO aqbudgets (budget_period_id, budget_parent_id, budget_code, budget_name,
              budget_amount) VALUES (?, ?, ?, ?, ?)},
            undef, $period, ( defined $parent ? $fund{$parent} : undef ), "FICT-$code",
            "Fundo ficticio $code", $amount
        );
        $fund{$code} = $dbh->last_insert_id( undef, undef, 'aqbudgets', 'budget_id' );
        $name{fund}{ $fund{$code} } = $code;
    }

    # V0 gives prices without tax, V1 with tax. Baskets: K1 makes Items on ordering, K2 on
    # receiving, K3 is standing, K4 (V1's) leaves the Items to cataloguing.
    for my $included ( 0, 1 ) {
        $dbh->do(
            q{INSERT INTO aqbooksellers (name, active, listincgst, invoiceincgst) VALUES (?, 1, ?, ?)},
            undef, "Fornecedor ficticio V$included", $included, $included
        );
        my $id = $dbh->last_insert_id( undef, undef, 'aqbooksellers', 'id' );
        $vendor{"V$included"} = $id;
        $name{vendor}{$id} = "V$included";
    }
    for my $made ( [ 'K1', 'V0', 0, 'ordering' ], [ 'K2', 'V0', 0, 'receiving' ], [ 'K3', 'V0', 1, 'cataloguing' ],
        [ 'K4', 'V1', 0, 'cataloguing' ] )
    {
        my ( $code, $vendor, $standing, $items ) = @$made;
        $dbh->do(
            q{INSERT INTO aqbasket (basketname, booksellerid, is_standing, create_items, creationdate, closedate)
              VALUES (?, ?, ?, ?, '2027-02-01', '2027-02-02')},
            undef, "Cesta ficticia $code", $vendor{$vendor}, $standing, $items
        );
        $basket{$code} = $dbh->last_insert_id( undef, undef, 'aqbasket', 'basketno' );
    }
    for my $made ( [ 'I1', 'V0' ], [ 'I2', 'V0' ], [ 'I3', 'V1' ] ) {
        my ( $code, $vendor ) = @$made;
        my $id = AddInvoice(
            invoicenumber => "NF-FICT-$code",
            booksellerid  => $vendor{$vendor},
            shipmentdate  => '2027-02-09',
        );
        $invoice{$code} = $id;
        $name{invoice}{$id} = $code;
    }

    # A line: name, basket, fund, quantity, retail price, estimated cost, discount, tax rate
    # on ordering. Each line has its own bare record.
    for my $made (
        [ 'L1', 'K1', 'A',  2, '33.33', '29.99', '10',  '0.12' ],
        [ 'L2', 'K1', 'A1', 5, '33.33', '29.99', '10',  '0.12' ],
        [ 'L3', 'K2', 'A',  3, '59.90', '52.41', '12.5', '0.2' ],
        [ 'L4', 'K2', 'A',  1, '100.00', '100.00', '0', '0.12' ],
        [ 'L5', 'K3', 'B',  1, '25.90', '23.95', '7.5', '0.1234' ],
        [ 'L6', 'K4', 'B',  4, '102.47', '87.09', '15', '0.05' ],
        [ 'L7', 'K1', 'A',  1, '0.70',  '0.62',  '10',  '0.12' ],
        )
    {
        my ( $code, $basket, $fund, $quantity, $retail, $estimated, $discount, $tax ) = @$made;
        $dbh->do( q{INSERT INTO biblio (title, datecreated) VALUES (?, '2027-02-01')}, undef, "Livro ficticio $code" );
        my $biblio = $dbh->last_insert_id( undef, undef, 'biblio', 'biblionumber' );
        $dbh->do( q{INSERT INTO biblioitems (biblionumber) VALUES (?)}, undef, $biblio );
        my $order = Koha::Acquisition::Order->new(
            {
                basketno             => $basket{$basket},
                biblionumber         => $biblio,
                budget_id            => $fund{$fund},
                quantity             => $quantity,
                rrp                  => $retail,
                replacementprice     => $retail,
                ecost                => $estimated,
                unitprice            => $estimated,
                discount             => $discount,
                tax_rate_on_ordering => $tax,
                orderstatus          => 'ordered',
                entrydate            => '2027-02-01',
            }
        );
        $order->populate_with_prices_for_ordering();
        $order->store;
        $line{$code} = $order->ordernumber;
        $name{line}{ $order->ordernumber } = $code;
        # `acqui/addorder.pl` with Items made on ordering: one Item per copy, linked to
        # the line.
        if ( $basket eq 'K1' ) {
            add_item( $order, $biblio, "$code-$_" ) for 1 .. $quantity;
        }
    }
    step( 0, 'ordered' );
    dump_all() if $mode eq 'before';

    # A receipt: step, line, invoice, copies, price ('offer' or as typed, or
    # 'invoice:<price>' in the foreign currency), tax rate on receiving, fund, the Items
    # received (K1) or made (K2).
    receive( 1, 'L1', 'I1', 2, 'offer', '0.12', 'A', [ 'L1-1', 'L1-2' ] );
    receive( 2, 'L2', 'I1', 2, 'offer', '0.12', 'A1', [ 'L2-1', 'L2-2' ] );
    receive( 3, 'L2', 'I1', 3, '31.07', '0.05', 'B', [ 'L2-3', 'L2-4', 'L2-5' ] );
    receive( 4, 'L3', 'I1', 2, '30.01', '0.2', 'A', [ 'L3-1', 'L3-2' ] );
    receive( 5, 'L4', 'I1', 1, 'invoice:20', '0.12', 'A', ['L4-1'] );
    receive( 6, 'L5', 'I1', 2, 'offer', '0.1234', 'B', [] );
    receive( 7, 'L5', 'I1', 1, '24.99', '0.1234', 'A', [] );
    receive( 8, 'L6', 'I3', 4, 'offer', '0.05', 'B', [] );
    receive( 9, 'L7', 'I2', 1, 'offer', '0.12', 'A', ['L7-1'] );

    ModInvoice( invoiceid => $invoice{I1}, shipmentcost => '10.00', shipmentcost_budgetid => $fund{A} );
    step( 10, 'shipping I1 10.00 on A' );
    for my $adjustment (
        [ 'J1', 'I1', '5.00',  1, 'A',  'FICT-FRETE' ],
        [ 'J2', 'I1', '3.00',  0, 'B',  '' ],
        [ 'J3', 'I1', '-2.00', 1, 'A1', '' ],
        [ 'J4', 'I1', '4.00',  1, undef, '' ],
        [ 'J5', 'I2', '1.50',  1, 'B',  '' ],
        )
    {
        my ( $code, $invoice, $amount, $encumber, $fund, $reason ) = @$adjustment;
        my $stored = Koha::Acquisition::Invoice::Adjustment->new(
            {
                invoiceid     => $invoice{$invoice},
                adjustment    => $amount,
                reason        => $reason,
                note          => "Ajuste ficticio $code",
                budget_id     => ( defined $fund ? $fund{$fund} : undef ),
                encumber_open => $encumber,
            }
        )->store;
        $name{adjustment}{ $stored->adjustment_id } = $code;
    }
    step( 11, 'adjustments J1 to J5' );
    ModInvoice( invoiceid => $invoice{I3}, shipmentcost => '7.50', shipmentcost_budgetid => $fund{B} );
    step( 12, 'shipping I3 7.50 on B' );

    undo( 13, 'L1' );
    undo( 14, 'L2.1' );
    undo( 15, 'L3.1' );
    undo( 16, 'L5.2' );

    MergeInvoices( $invoice{I1}, [ $invoice{I2} ] );
    step( 17, 'merge I2 into I1' );
    CloseInvoice( $invoice{I1} );
    CloseInvoice( $invoice{I3} );
    step( 18, 'close I1 and I3' );
    dump_all() if $mode eq 'after';
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; each
# goes back to what it was.
for my $status ( @{ $dbh->selectall_arrayref( 'SHOW TABLE STATUS', { Slice => {} } ) } ) {
    my $table = $status->{Name};
    next unless defined $next{$table} && defined $status->{Auto_increment};
    $dbh->do("ALTER TABLE `$table` AUTO_INCREMENT = $next{$table}") if $status->{Auto_increment} != $next{$table};
}
die $failure if $failure;

# An Item of `$order` named `$code`, stored as `AddItemFromMarc` stores the acquisitions
# form's Item, and linked to the line. The form's not-for-loan status is the acquisitions
# framework's default, which is empty on the oracle.
sub add_item {
    my ( $order, $biblio, $code ) = @_;
    my $item = Koha::Item->new(
        {
            biblionumber  => $biblio,
            homebranch    => 'FICT',
            holdingbranch => 'FICT',
        }
    )->store( { skip_record_index => 1 } );
    $order->add_item( $item->itemnumber );
    $name{item}{ $item->itemnumber } = $code;
    return;
}

# The price the receiving page fills in for `$order` (`orderreceive.tt`).
sub offered {
    my ( $order, $included ) = @_;
    my ( $unit, $estimated ) =
        $included
        ? ( $order->unitprice_tax_included, $order->ecost_tax_included )
        : ( $order->unitprice_tax_excluded, $order->ecost_tax_excluded );
    return sprintf '%.2f', ( $unit // 0 ) > 0 ? $unit : $estimated;
}

# Receives `$copies` of line `$code` as `acqui/finishreceive.pl` does.
sub receive {
    my ( $step, $code, $invoice_code, $copies, $price, $tax, $fund, $items ) = @_;
    my $order    = Koha::Acquisition::Orders->find( $line{$code} );
    my $basket   = $order->basket;
    my $included = $basket->bookseller->invoiceincgst ? 1 : 0;
    my ( $typed, $invoice_price, $invoice_currency ) = ( $price, undef, undef );
    if ( $price eq 'offer' ) {
        $typed = offered( $order, $included );
    } elsif ( $price =~ /^invoice:(.*)$/ ) {
        ( $invoice_price, $invoice_currency ) = ( $1, 'FICT' );
        $typed = sprintf '%.2f', $invoice_price * $rate;
    }
    my $replacement = $order->replacementprice;
    my @received_items =
        $basket->effective_create_items eq 'ordering'
        ? map { my $wanted = $_; grep { $name{item}{$_} eq $wanted } keys %{ $name{item} } } @$items
        : ();
    $order->set(
        {
            tax_rate_on_receiving => $tax,
            replacementprice      => $replacement,
            unitprice             => $typed,
            invoice_unitprice     => $invoice_price,
            invoice_currency      => $invoice_currency,
        }
    );
    $order->populate_with_prices_for_receiving();
    my $before = { map { ( $_ => 1 ) } @{ $dbh->selectcol_arrayref('SELECT ordernumber FROM aqorders') } };
    my ( undef, $new ) = ModReceiveOrder(
        {
            biblionumber     => $order->biblionumber,
            order            => $order->unblessed,
            quantityreceived => $copies,
            invoice          => { invoiceid => $invoice{$invoice_code} },
            budget_id        => $fund{$fund},
            datereceived     => $received,
            received_items   => \@received_items,
        }
    );
    unless ( $name{line}{$new} ) {
        my $splits = grep { /^\Q$code\E\./ } values %{ $name{line} };
        $name{line}{$new} = "$code." . ( $splits + 1 );
    }
    my $new_order = Koha::Acquisition::Orders->find($new);
    if ( $basket->effective_create_items eq 'receiving' ) {
        add_item( $new_order, $order->biblionumber, $_ ) for @$items;
    }
    my $linked = $new_order->items;
    while ( my $item = $linked->next ) {
        $item->update(
            {
                booksellerid         => $basket->booksellerid,
                dateaccessioned      => $received,
                datelastseen         => $received,
                price                => $typed,
                replacementprice     => $replacement,
                replacementpricedate => $received,
            }
        );
    }
    step( $step, "receive $code $copies on $invoice_code at $typed" );
    return;
}

# Undoes the receipt of line `$code` (`acqui/parcel.pl`, `CancelReceipt`).
sub undo {
    my ( $step, $code ) = @_;
    my ($number) = grep { $name{line}{$_} eq $code } keys %{ $name{line} };
    my $parent = CancelReceipt($number);
    step( $step, "undo $code: " . ( defined $parent ? 'undone' : 'refused' ) );
    return;
}

# Prints every fictional line, Item, invoice and adjustment, and the funds' totals.
sub step {
    my ( $step, $what ) = @_;
    return unless $mode eq 'steps';
    push @out, join "\t", 'step', $step, $what;
    my $lines = $dbh->selectall_arrayref(
        q{SELECT * FROM aqorders WHERE basketno IN (?, ?, ?, ?) ORDER BY ordernumber},
        { Slice => {} }, @basket{qw(K1 K2 K3 K4)}
    );
    for my $stored (@$lines) {
        my $currency = $stored->{invoice_currency};
        $currency = 'active' if defined $currency && $currency ne 'FICT';
        push @out, join "\t", 'line', $step, named( line => $stored->{ordernumber} ),
            ( $stored->{parent_ordernumber} == $stored->{ordernumber} ? '-' : named( line => $stored->{parent_ordernumber} ) ),
            named( fund => $stored->{budget_id} ), named( invoice => $stored->{invoiceid} ),
            map( { $stored->{$_} // '-' } qw(
                quantity quantityreceived orderstatus datereceived replacementprice unitprice
                unitprice_tax_included unitprice_tax_excluded ecost_tax_included ecost_tax_excluded
                tax_rate_on_ordering tax_value_on_ordering tax_rate_on_receiving tax_value_on_receiving
                invoice_unitprice
            ) ), $currency // '-';
    }
    my $items = $dbh->selectall_arrayref(
        q{SELECT i.*, o.ordernumber FROM items i JOIN aqorders_items o ON o.itemnumber = i.itemnumber
          WHERE i.homebranch = 'FICT' ORDER BY i.itemnumber}, { Slice => {} }
    );
    for my $item (@$items) {
        push @out, join "\t", 'item', $step, named( item => $item->{itemnumber} ), named( line => $item->{ordernumber} ),
            named( vendor => $item->{booksellerid} ), $item->{notforloan},
            map { my $value = $item->{$_}; !defined $value ? '-' : $value =~ /^\Q$today\E/ ? 'today' : $value }
            qw(price replacementprice dateaccessioned datelastseen replacementpricedate);
    }
    my $invoices = $dbh->selectall_arrayref(
        q{SELECT * FROM aqinvoices WHERE invoiceid IN (?, ?, ?) ORDER BY invoiceid}, { Slice => {} },
        @invoice{qw(I1 I2 I3)}
    );
    for my $stored (@$invoices) {
        my $closed = $stored->{closedate};
        push @out, join "\t", 'invoice', $step, named( invoice => $stored->{invoiceid} ),
            named( vendor => $stored->{booksellerid} ), $stored->{shipmentcost} // '-',
            named( fund => $stored->{shipmentcost_budgetid} ),
            ( !defined $closed ? '-' : $closed eq $today ? 'today' : $closed );
    }
    my $adjustments = $dbh->selectall_arrayref(
        q{SELECT * FROM aqinvoice_adjustments WHERE invoiceid IN (?, ?, ?) ORDER BY adjustment_id},
        { Slice => {} }, @invoice{qw(I1 I2 I3)}
    );
    for my $stored (@$adjustments) {
        push @out, join "\t", 'adjustment', $step, named( adjustment => $stored->{adjustment_id} ),
            named( invoice => $stored->{invoiceid} ), $stored->{adjustment}, $stored->{encumber_open},
            named( fund => $stored->{budget_id} ), $stored->{reason} || '-';
    }
    for my $included ( 0, 1 ) {
        $answer{calculatefundvaluesincludingtax} = $included;
        for my $code (qw(A A1 B)) {
            my $id = $fund{$code};
            push @out, join "\t", 'fund', $step, $code, $included,
                map { sprintf '%.6f', $_ } GetBudgetOrdered($id), GetBudgetSpent($id),
                GetBudgetHierarchyOrdered($id), GetBudgetHierarchySpent($id);
        }
    }
    return;
}

# Every fictional row the switch reads, in the shape of a dump.
sub dump_all {
    my $funds   = join ',', values %fund;
    my $vendors = join ',', values %vendor;
    my $baskets = join ',', values %basket;
    my $orders  = q{basketno IN (} . $baskets . ')';
    dump_table( 'borrowers',       '0' );
    dump_table( 'currency',        q{currency = 'FICT' OR active = 1} );
    dump_table( 'authorised_values', q{category = 'ADJ_REASON' AND authorised_value = 'FICT-FRETE'} );
    dump_table( 'aqbudgetperiods', "budget_period_id IN (SELECT budget_period_id FROM aqbudgets WHERE budget_id IN ($funds))" );
    dump_table( 'aqbudgets',       "budget_id IN ($funds)" );
    dump_table( 'aqbooksellers',   "id IN ($vendors)" );
    dump_table( 'aqbasket',        "basketno IN ($baskets)" );
    dump_table( 'aqorders',        $orders );
    dump_table( 'aqorders_items',  "ordernumber IN (SELECT ordernumber FROM aqorders WHERE $orders)" );
    dump_table( 'aqinvoices',      "booksellerid IN ($vendors)" );
    dump_table( 'aqinvoice_adjustments', "invoiceid IN (SELECT invoiceid FROM aqinvoices WHERE booksellerid IN ($vendors))" );
    push @out, join "\t", '-- names', map { my $kind = $_; map { "$kind:$_=$name{$kind}{$_}" } sort { $a <=> $b } keys %{ $name{$kind} } }
        qw(fund vendor invoice line item adjustment);
    return;
}

# A table as a dump prints it: its definition, then the chosen rows, numbers bare.
sub dump_table {
    my ( $table, $where ) = @_;
    my ( undef, $create ) = $dbh->selectrow_array("SHOW CREATE TABLE `$table`");
    push @out, "$create;";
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
    push @out, "INSERT INTO `$table` VALUES " . join( ',', @rows ) . ';' if @rows;
    return;
}

my $version = C4::Context->preference('Version');
if ( $mode eq 'steps' ) {
    say "# Koha $version on the oracle: tools/koha-parity/receiving_switch.pl";
    say '# (docs/specs/acquisitions/receiving.md, item 22). Fictional rows, inserted in a';
    say '# transaction that was undone; the preferences answered in the recording process only.';
    say "# rate: the foreign currency's rate. received: the day of every receipt.";
    say '# step: number, what was done.';
    say '# line: step, line, parent, fund, invoice, quantity, quantityreceived, orderstatus,';
    say '# datereceived, replacementprice, unitprice, unitprice_tax_included,';
    say '# unitprice_tax_excluded, ecost_tax_included, ecost_tax_excluded, tax_rate_on_ordering,';
    say '# tax_value_on_ordering, tax_rate_on_receiving, tax_value_on_receiving,';
    say '# invoice_unitprice, invoice_currency (active for the active currency).';
    say '# item: step, Item, line, vendor, notforloan, price, replacementprice, dateaccessioned,';
    say '# datelastseen, replacementpricedate ("today" for the day of the recording).';
    say '# invoice: step, invoice, vendor, shipmentcost, shipping fund, closedate.';
    say '# adjustment: step, adjustment, invoice, amount, encumber_open, fund, reason.';
    say '# fund: step, fund, CalculateFundValuesIncludingTax, GetBudgetOrdered, GetBudgetSpent,';
    say '# GetBudgetHierarchyOrdered, GetBudgetHierarchySpent.';
    say join "\t", 'rate',     $rate;
    say join "\t", 'received', $received;
} else {
    say '-- SPDX-License-Identifier: GPL-3.0-or-later';
    say '-- Fictional acquisitions rows recorded from the Koha oracle for';
    say '-- docs/specs/acquisitions/receiving.md, item 22, with tools/koha-parity/receiving_switch.pl';
    say "-- $mode: stored by Koha's own code in a transaction undone afterward (Koha $version).";
    say '-- The last line names the rows as the recording of the steps does.';
}
say for @out;
