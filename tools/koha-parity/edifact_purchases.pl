#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# The order lines and the Items that Koha makes of a vendor's quote, and what it does to them when
# the invoice arrives (evolution roadmap item W7-08, quotes and invoices).
#
# The preferences are given to this process only. Every row is inserted inside one transaction
# that is undone at the end, so none is kept; only the next ids move on. Nothing is sent: no
# account has an address, no index is updated and no background job is queued. Run it on the
# disposable oracle only, feeding it to `koha-shell <instance>` on its standard input. Every name
# and number is invented.
use Modern::Perl;
use utf8;
use C4::Context;
use Koha::Biblio;
use Koha::Biblioitem;
use Koha::Database;
use Koha::EDI ();

binmode STDOUT, ':encoding(UTF-8)';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    require Koha::BackgroundJob;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}
my %preference = (
    EdifactLSQ    => 'location', EdifactLSL => 'ccode', 'item-level_itypes' => 1, AcqCreateItem => 'ordering',
    autoBarcode   => 'OFF',      AcquisitionLog => 0,   CataloguingLog      => 0,
    AcqItemSetSubfieldsWhenReceived => q{},
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;
say "# Koha " . C4::Context->preference('Version') . ', tools/koha-parity/edifact_purchases.pl';

$schema->storage->txn_begin;
eval {
    my $insert = sub { $dbh->do(@_); return $dbh->last_insert_id( undef, undef, undef, undef ) };
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, ?)}, {}, @$_ )
        for [ 'FICTEDI', 'Biblioteca Ficticia' ], [ 'FICTNOR', 'Biblioteca do Norte' ];
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICTEDT', 'Ficticio')});
    $dbh->do(q{INSERT INTO authorised_values (category, authorised_value, lib) VALUES ('LOC', 'FICTEST', 'Estante'), ('CCODE', 'FICTCOL', 'Colecao')});
    my $vendor = $insert->(
        q{INSERT INTO aqbooksellers (name, active, discount, listprice, invoiceprice, listincgst, invoiceincgst) VALUES ('Livraria Ficticia', 1, 10, NULL, NULL, 1, 1)}
    );
    my $period = $insert->(
        q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate, budget_period_active, budget_period_description)
          VALUES ('2027-01-01', '2027-12-31', 1, 'Ficticio')}
    );
    for my $code (qw( FICTLIV FICTINF )) {
        $insert->( q{INSERT INTO aqbudgets (budget_code, budget_name, budget_amount, budget_period_id) VALUES (?, ?, 1000, ?)}, {}, $code, $code, $period );
    }
    my $account = $schema->resultset('VendorEdiAccount')->create(
        { description => 'Ficticio', vendor_id => $vendor, san => '7890000000017', id_code_qualifier => '14', po_is_basketname => 1, auto_orders => 0 }
    )->get_from_storage;
    my $biblio = Koha::Biblio->new( { title => 'Romance ficticio', frameworkcode => q{}, datecreated => '2027-01-05' } )->store;
    Koha::Biblioitem->new( { biblionumber => $biblio->biblionumber, isbn => '9780000000026', itemtype => 'FICTEDT' } )->store;

    my $message = sub {
        my ( $type, $number, $body ) = @_;
        my $raw = "UNA:+.? 'UNB+UNOC:3+7890000000017:14+7890000000024:14+270110:1200+${number}'UNH+1+${type}:D:96A:UN:EAN002'"
            . $body . "UNS+S'UNT+50+1'UNZ+1+$number'";
        return $schema->resultset('EdifactMessage')->create(
            {
                message_type => $type, transfer_date => '2027-01-10', vendor_id => $vendor, edi_acct => $account->id,
                status       => 'new', filename => "ficticio-$number.ce", raw_msg => $raw
            }
        );
    };
    my $value = sub { my ($v) = @_; return 'NULL' if !defined $v; $v =~ s/0+$// if $v =~ /[.]\d+$/; $v =~ s/[.]$//; return $v };
    my $errors = sub {
        my ( $case, $of ) = @_;
        for my $row ( @{ $dbh->selectcol_arrayref( q{SELECT details FROM edifact_errors WHERE message_id = ? ORDER BY id}, {}, $of->id ) } ) {
            $row =~ s/\b\d{2,}\b/NUMBER/g;
            say join "\t", $case, 'error', $row;
        }
    };
    my %name;
    my $shown = sub {
        my ( $case, @basketno ) = @_;
        my $orders = $dbh->selectall_arrayref(
            q{SELECT o.*, b.budget_code, t.title FROM aqorders o JOIN aqbudgets b USING (budget_id) JOIN biblio t ON t.biblionumber = o.biblionumber
              WHERE o.basketno IN (} . join( q{,}, map { '?' } @basketno ) . q{) ORDER BY o.ordernumber}, { Slice => {} }, @basketno
        );
        for my $order (@$orders) {
            my $next = chr( ord('A') + keys %name );
            my $name = $name{ $order->{ordernumber} } //= $next;
            say join "\t", $case, 'line', $name, map { "$_=" . $value->( $order->{$_} ) } qw(
                title budget_code quantity quantityreceived orderstatus listprice rrp_tax_included ecost_tax_included unitprice_tax_included
                unitprice_tax_excluded tax_rate_on_receiving datereceived suppliers_reference_qualifier suppliers_reference_number line_item_id
                order_vendornote order_internalnote uncertainprice
            );
            my $items = $dbh->selectall_arrayref(
                q{SELECT i.* FROM aqorders_items l JOIN items i USING (itemnumber) WHERE l.ordernumber = ? ORDER BY i.itemnumber},
                { Slice => {} }, $order->{ordernumber}
            );
            for my $item (@$items) {
                say join "\t", $case, 'item', $name, map { "$_=" . $value->( $item->{$_} ) }
                    qw( homebranch itype location ccode itemcallnumber barcode notforloan price replacementprice );
            }
        }
    };

    # A book of the catalog in three copies of two funds; the same one at a price with all in; a
    # title that is not there, described once for its two copies, with only a gross price; and a
    # copy of a fund that nobody has.
    my $quote = $message->(
        'QUOTES', 70,
        "BGM+31C+70+9'RFF+ON:Compra de janeiro'CUX+2:BRL:9'"
            . "LIN+1++9780000000026:EN'QTY+1:3'"
            . "GIR+001+FICTLIV:LFN+FICTNOR:LLO+FICTEDT:LST+FICTEST:LSQ+869.3 I62:LSM'"
            . "GIR+002+FICTLIV:LFN+FICTNOR:LLO+FICTEDT:LST+FICTEST:LSQ+869.3 I62:LSM'"
            . "GIR+003+FICTINF:LFN+FICTEDI:LLO+FICTEDT:LST+FICTCOL:LSL'"
            . "FTX+LIN+++Capa dura'PRI+AAE:20.5'RFF+QLI:77/1'"
            . "LIN+2++9780000000026:EN'QTY+1:1'GIR+001+FICTLIV:LFN+FICTEDI:LLO+FICTEDT:LST'PRI+AAE:20'PRI+AAF:17'RFF+SLI:S-2'"
            . "LIN+3++9780000000033:EN'IMD+L+010+:::Inventada'IMD+L+050+:::O livro inventado'IMD+L+120+:::Editora'IMD+L+170+:::2026'"
            . "QTY+1:2'GIR+001+FICTLIV:LFN+FICTEDI:LLO+FICTEDT:LST'FTX+LNO+++Ver a sala'PRI+AAB:30'"
            . "LIN+4++9780000000026:EN'QTY+1:1'GIR+001+FICTNAO:LFN+FICTEDI:LLO+FICTEDT:LST'PRI+AAE:10'"
    );
    Koha::EDI::process_quote($quote);
    my $baskets = $dbh->selectall_arrayref( q{SELECT basketno, basketname, closedate FROM aqbasket WHERE booksellerid = ? ORDER BY basketno}, {}, $vendor );
    say join "\t", 'quote', 'basket', $value->( $_->[1] ), $value->( $_->[2] ) for @$baskets;
    my @basketno = map { $_->[0] } @$baskets;
    $shown->( 'quote', @basketno );
    $errors->( 'quote', $quote );

    # The invoice: the whole first line with the tax apart, one copy of the
    # line of two with a barcode, and the other fund's line with its total.
    $dbh->do( q{UPDATE aqorders SET orderstatus = 'ordered' WHERE basketno = ?}, {}, $_ ) for @basketno;
    my %number = reverse %name;
    my $line = sub { my ( $at, $order, $rest ) = @_; return "LIN+$at'$rest" . "RFF+LI:$number{$order}'" };
    my $invoice = $message->(
        'INVOIC', 90,
        "BGM+380+F-90+9'DTM+137:20270305:102'DTM+131:20270307:102'NAD+SU+7890000000017::9'ALC+C++++DL'MOA+8:12.5'CUX+2:BRL:4'"
            . $line->( 1, 'A', "QTY+47:2'GIR+001+FICTNOR:LLO+FICT9001:LAC'GIR+002+FICTNOR:LLO+FICT9002:LAC'MOA+203:36.9'MOA+124:3.69'TAX+7+VAT+++:::10+S'" )
            . $line->( 2, 'D', "QTY+47:1'GIR+001+FICTEDI:LLO+FICT9003:LAC'MOA+203:27'MOA+128:27'" )
            . $line->( 3, 'B', "QTY+47:1'GIR+001+FICTEDI:LLO+FICT9001:LAC'MOA+203:10'MOA+128:10'" )
            . "LIN+4'QTY+47:1'MOA+203:5'RFF+LI:999999999'"
    );
    Koha::EDI::process_invoice($invoice);
    my $invoices = $dbh->selectall_arrayref( q{SELECT * FROM aqinvoices WHERE booksellerid = ?}, { Slice => {} }, $vendor );
    for my $one (@$invoices) {
        say join "\t", 'invoice', 'invoice', map { "$_=" . $value->( $one->{$_} ) } qw( invoicenumber shipmentdate billingdate shipmentcost closedate );
    }
    $shown->( 'invoice', @basketno );
    $errors->( 'invoice', $invoice );
};
my $error = $@;
$schema->storage->txn_rollback;
say "# error: $error" if $error;
my ($left) = $dbh->selectrow_array(q{SELECT COUNT(*) FROM branches WHERE branchcode LIKE 'FICT%'});
say "# rows left: $left";
