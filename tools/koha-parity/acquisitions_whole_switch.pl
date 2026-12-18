#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records a fictional acquisitions set for the proof of the whole acquisitions switch
# (docs/specs/migration/koha-verification.md, item 33). With Koha's own functions it makes:
# a fictional branch, patron category and item type; patrons who suggest and staff with
# acquisitions sub-permissions; a currency besides the active one; two vendors
# (`Koha::Acquisition::Bookseller`) with order and claim contacts and a contract
# (`AddContract`); a budget (`AddBudgetPeriod`) with a fund tree three levels deep and a
# second fund (`AddBudget`); records (`AddBiblio`) and a subscription (`NewSubscription`);
# baskets (`NewBasket`) closed (`Basket->close`), standing and open, a closed group and an
# open one (`NewBasketgroup`); order lines (`populate_with_prices_for_ordering`, `store`)
# with Items made on ordering and on receiving, received in full and in part
# (`ModReceiveOrder`), cancelled (`cancel`), moved (`TransferOrder`), on the subscription
# and in the other currency; invoices (`AddInvoice`, `ModInvoice`) with shipping and
# adjustments (`Koha::Acquisition::Invoice::Adjustment`), one closed (`CloseInvoice`) and
# one open with an encumbering adjustment; claims (`claim`); suggestions in every status
# (`Koha::Suggestion`); and the letters of the suggestions, the order and the claim edited
# as the notices tool saves them, for each notice one that translates and others that do
# not (another branch, transport or language, HTML, a placeholder without a counterpart).
#
# It prints, as the SQL dump `switch-from-koha` and `verify-koha` read, the table
# definitions as Koha has them and only the rows it made (with the copy's active currency
# and the frequency and pattern the subscription uses, which hold no personal data), the
# two preferences that decide the fund figures as this process answers them, and, as
# `-- fund` comment lines, each fund's figures from `GetBudgetHierarchy`.
#
# Everything runs inside one transaction that is undone at the end, the search index,
# background jobs and e-mails are not touched, and the next ids are put back exactly where
# they were, so the copy keeps none of it. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl acquisitions_whole_switch.pl' >
# koha-acquisitions-whole-oracle.sql`.
use Modern::Perl;
use C4::Acquisition qw(
    AddInvoice CloseInvoice ModInvoice ModReceiveOrder NewBasket NewBasketgroup TransferOrder
);
use C4::Biblio qw( AddBiblio );
use C4::Budgets qw( AddBudget AddBudgetPeriod GetBudgetHierarchy );
use C4::Context;
use C4::Contract qw( AddContract );
use C4::Serials qw( NewSubscription );
use Koha::Acquisition::Baskets;
use Koha::Acquisition::Bookseller;
use Koha::Acquisition::Invoice::Adjustment;
use Koha::Acquisition::Order;
use Koha::Acquisition::Orders;
use Koha::Database;
use Koha::Item;
use Koha::Suggestion;
use MARC::Field;
use MARC::Record;
binmode STDOUT, ':encoding(UTF-8)';

BEGIN {
    # Nothing goes to the search index, the job queue or anyone's mailbox.
    no warnings qw( redefine once );
    require C4::Letters;
    require Koha::BackgroundJob;
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
    *C4::Letters::SendAlerts                                   = sub { return };
    *C4::Letters::EnqueueLetter                                = sub { return };
}

# The preferences this process answers, as `t::lib::Mocks::mock_preference` does: the
# fund figures with tax and rounded to the cent, and no suggestion e-mail or log.
my %answer = (
    calculatefundvaluesincludingtax => '1',
    orderpricerounding              => 'nearest_cent',
    emailpurchasesuggestions        => '',
    suggestionslog                  => '0',
    acqlog                          => '0',
);
{
    no warnings 'redefine';
    my $preference = \&C4::Context::preference;
    *C4::Context::preference = sub {
        my ( $self, $name ) = @_;
        return $answer{ lc $name } if exists $answer{ lc $name };
        return $preference->(@_);
    };
}

# The copy's frequency and pattern for the subscription (`id`, 2026-12-15).
my ( $monthly, $number ) = ( 7, 1 );
# The day every receipt is made.
my $received = '2027-03-10';

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my %next   = map { ( $_->{Name} => $_->{Auto_increment} ) }
    grep { defined $_->{Auto_increment} } @{ $dbh->selectall_arrayref( 'SHOW TABLE STATUS', { Slice => {} } ) };

# The rows the script makes, by table, as the `WHERE` that picks them.
my %made;
my ( %borrower, %fund, %basket, %line, %invoice, %record, %letter );

sub ids { join ',', map { $dbh->quote($_) } @_ }

sub record {
    my ($title) = @_;
    my $record = MARC::Record->new;
    $record->append_fields(
        MARC::Field->new( '245', '0', '0', a => $title ),
        MARC::Field->new( '942', ' ', ' ', c => 'FICL' ),
    );
    my ($biblionumber) = AddBiblio( $record, '', { skip_record_index => 1 } );
    return $biblionumber;
}

# An Item of the line's record, stored as the acquisitions form stores it, linked to it.
sub add_item {
    my ($order) = @_;
    my $item = Koha::Item->new(
        {
            biblionumber  => $order->biblionumber,
            homebranch    => 'FIC',
            holdingbranch => 'FIC',
            itype         => 'FICL',
        }
    )->store( { skip_record_index => 1 } );
    $order->add_item( $item->itemnumber );
    return $item->itemnumber;
}

sub order {
    my ($fields) = @_;
    my $order = Koha::Acquisition::Order->new( { orderstatus => 'ordered', entrydate => '2027-03-01', %$fields } );
    $order->populate_with_prices_for_ordering();
    return $order->store;
}

# Receives `$copies` of `$code` on `$invoice_code` at the offered price, as
# `acqui/finishreceive.pl` does: the line's Items made on ordering, or Items made now.
sub receive {
    my ( $code, $invoice_code, $copies ) = @_;
    my $order  = Koha::Acquisition::Orders->find( $line{$code} );
    my $basket = $order->basket;
    my @items  = $basket->effective_create_items eq 'ordering'
        ? ( map { $_->itemnumber } $order->items->as_list )[ 0 .. $copies - 1 ]
        : ();
    $order->set(
        {
            tax_rate_on_receiving => $order->tax_rate_on_ordering,
            unitprice             => $order->ecost,
        }
    );
    $order->populate_with_prices_for_receiving();
    my ( undef, $new ) = ModReceiveOrder(
        {
            biblionumber     => $order->biblionumber,
            order            => $order->unblessed,
            quantityreceived => $copies,
            invoice          => { invoiceid => $invoice{$invoice_code} },
            budget_id        => $order->budget_id,
            datereceived     => $received,
            received_items   => \@items,
        }
    );
    if ( $basket->effective_create_items eq 'receiving' ) {
        add_item( Koha::Acquisition::Orders->find($new) ) for 1 .. $copies;
    }
    return $new;
}

# Sets a letter's texts, or adds a row of its own, as `tools/letter.pl` saves them.
sub letter {
    my ( $key, $module, $code, $branch, $transport, $lang, $html, $title, $content ) = @_;
    my ($id) = $dbh->selectrow_array(
        q{SELECT id FROM letter WHERE module = ? AND code = ? AND branchcode = ?
          AND message_transport_type = ? AND lang = ?},
        undef, $module, $code, $branch, $transport, $lang
    );
    if ($id) {
        $dbh->do( 'UPDATE letter SET is_html = ?, title = ?, content = ? WHERE id = ?',
            undef, $html, $title, $content, $id );
    } else {
        $dbh->do(
            q{INSERT INTO letter (module, code, branchcode, name, is_html, title, content,
                  message_transport_type, lang)
              VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)},
            undef, $module, $code, $branch, "Aviso ficticio $key", $html, $title, $content,
            $transport, $lang
        );
        $id = $dbh->last_insert_id( undef, undef, 'letter', 'id' );
    }
    $letter{$key} = $id;
}

# The table as Koha defines it and the rows `$where` picks, as `mysqldump` prints them.
sub dump_table {
    my ( $table, $where ) = @_;
    my ( undef, $create ) = $dbh->selectrow_array("SHOW CREATE TABLE `$table`");
    say "$create;";
    my $sth = $dbh->prepare("SELECT * FROM `$table` WHERE $where ORDER BY 1");
    $sth->execute;
    my @names = @{ $sth->{NAME} };
    my $rows  = $sth->fetchall_arrayref;
    return unless @$rows;
    say "INSERT INTO `$table` (", join( ',', map {"`$_`"} @names ), ') VALUES ',
        join( ",\n  ", map { '(' . join( ',', map { $dbh->quote($_) } @$_ ) . ')' } @$rows ),
        ';';
}

$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FIC', 'Biblioteca Ficticia')});
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, enrolmentperiod, category_type)
          VALUES ('FICAQ', 'Leitor ficticio', 12, 'A')}
    );
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICL', 'Livro ficticio')});
    $made{branches}   = q{branchcode = 'FIC'};
    $made{categories} = q{categorycode = 'FICAQ'};
    $made{itemtypes}  = q{itemtype = 'FICL'};

    # Readers who suggest, and staff: `flags` 4 is `catalogue`, 2048 the whole
    # `acquisition` module (bit 11).
    for my $person (
        [ 'reader1', 'FICA-L1', 0,    undef ],
        [ 'reader2', 'FICA-L2', 0,    undef ],
        [ 'staff1',  'FICA-S1', 4,    'fic.compras' ],
        [ 'staff2',  'FICA-S2', 2052, 'fic.chefe' ],
        [ 'staff3',  'FICA-S3', 4,    'fic.cadastros' ],
        )
    {
        my ( $key, $card, $flags, $userid ) = @$person;
        $dbh->do(
            q{INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode,
                  dateenrolled, dateexpiry, flags, userid)
              VALUES (?, 'Ficticia', ?, 'FIC', 'FICAQ', '2026-01-02', '2028-12-31', ?, ?)},
            undef, $card, $key, $flags, $userid
        );
        $borrower{$key} = $dbh->last_insert_id( undef, undef, 'borrowers', undef );
    }
    my %granted = (
        staff1 => [ map { [ 11, $_ ] } qw(order_manage order_receive edit_invoices budget_manage) ],
        staff3 => [
            ( map { [ 11, $_ ] }
                qw(currencies_manage vendors_manage contracts_manage period_manage group_manage
                delete_baskets reopen_closed_invoices merge_invoices) ),
            [ 12, 'suggestions_manage' ],
        ],
    );
    for my $key ( sort keys %granted ) {
        $dbh->do( 'INSERT INTO user_permissions (borrowernumber, module_bit, code) VALUES (?, ?, ?)',
            undef, $borrower{$key}, @$_ )
            for @{ $granted{$key} };
    }
    my $patrons = ids( values %borrower );
    $made{borrowers}        = "borrowernumber IN ($patrons)";
    $made{user_permissions} = "borrowernumber IN ($patrons)";

    # The other currency, beside the copy's active one.
    $dbh->do(q{INSERT INTO currency (currency, symbol, rate, active, archived) VALUES ('FICX', 'X$', 5.2, 0, 0)});
    $made{currency} = q{currency = 'FICX' OR active = 1};

    # V1 orders without tax and has contacts for orders and claims; V2 sells in FICX.
    my $v1 = Koha::Acquisition::Bookseller->new(
        { name => 'Livraria Ficticia', active => 1, listincgst => 0, invoiceincgst => 0, deliverytime => 10 } )->store;
    $v1->contacts(
        [   { name => 'Ana', email => 'ana@example.org', orderacquisition => 1, claimacquisition => 1, acqprimary => 1 },
            { name => 'Bia', email => 'bia@example.org', orderacquisition => 0, claimacquisition => 1, acqprimary => 0 },
        ]
    );
    my $v2 = Koha::Acquisition::Bookseller->new(
        { name => 'Distribuidora Ficticia', active => 1, listincgst => 1, invoiceincgst => 1, listprice => 'FICX', invoiceprice => 'FICX' } )
        ->store;
    my $vendors = ids( $v1->id, $v2->id );
    $made{aqbooksellers} = "id IN ($vendors)";
    $made{aqcontacts}    = "booksellerid IN ($vendors)";
    my $contract = AddContract(
        {   booksellerid => $v1->id, contractname => 'Livros 2027', contractstartdate => '2027-01-01',
            contractenddate => '2027-12-31',
        }
    );
    $made{aqcontract} = "booksellerid IN ($vendors)";

    # A budget with A > A1 > A1a and B.
    my $period = AddBudgetPeriod(
        {   budget_period_startdate => '2027-01-01', budget_period_enddate => '2027-12-31',
            budget_period_active => 1, budget_period_description => 'Compras 2027 (ficticio)',
            budget_period_total => 3000,
        }
    );
    for my $made ( [ 'A', undef, 1000 ], [ 'A1', 'A', 300 ], [ 'A1a', 'A1', 100 ], [ 'B', undef, 500 ] ) {
        my ( $code, $parent, $amount ) = @$made;
        $fund{$code} = AddBudget(
            {   budget_period_id => $period, budget_parent_id => ( defined $parent ? $fund{$parent} : undef ),
                budget_code => "FIC-$code", budget_name => "Fundo ficticio $code", budget_amount => $amount,
            }
        );
    }
    $made{aqbudgetperiods} = "budget_period_id = $period";
    $made{aqbudgets}       = "budget_period_id = $period";

    $record{$_} = record("Livro ficticio $_") for qw(R1 R2 R3 R4 R5 R6 R8);
    $record{R7} = record('Revista ficticia');
    my %subscribed = (
        auser => undef, branchcode => 'FIC', aqbooksellerid => $v1->id, biblionumber => $record{R7},
        startdate => '2027-01-15', periodicity => $monthly, numberlength => 12, weeklength => 0,
        monthlength => 0, lastvalue1 => 1, innerloop1 => 0, innerloop2 => 0, innerloop3 => 0,
        status => 1, firstacquidate => '2027-01-15', irregularity => '', numberpattern => $number,
        locale => 'pt-BR', serialsadditems => 0, graceperiod => 0, skip_serialseq => 0,
        manualhistory => 0, itemtype => 'FICL',
    );
    my $subscription = NewSubscription( map { $subscribed{$_} } qw(
        auser branchcode aqbooksellerid cost aqbudgetid biblionumber startdate periodicity
        numberlength weeklength monthlength lastvalue1 innerloop1 lastvalue2 innerloop2 lastvalue3
        innerloop3 status notes letter firstacquidate irregularity numberpattern locale callnumber
        manualhistory internalnotes serialsadditems staffdisplaycount opacdisplaycount graceperiod
        location enddate skip_serialseq itemtype previousitemtype mana_id ccode
        published_on_template preselect_issues_in_collections_table
    ) );

    # K1 closed, Items on ordering, grouped; K2 closed, Items on receiving; K3 standing,
    # open; K4 V2's, open.
    $basket{K1} = NewBasket( $v1->id, undef, 'Cesta ficticia K1', 'Sala infantil', 'Entregar de manha',
        $contract, undef, undef, 0, 'ordering' );
    $basket{K2} = NewBasket( $v1->id, undef, 'Cesta ficticia K2', undef, undef, undef, undef, undef, 0, 'receiving' );
    $basket{K3} = NewBasket( $v1->id, undef, 'Cesta ficticia K3', undef, undef, undef, undef, undef, 1 );
    $basket{K4} = NewBasket( $v2->id, undef, 'Cesta ficticia K4' );

    # A line: name, basket, record, fund, copies, retail price, estimated cost, discount,
    # tax rate on ordering.
    for my $made (
        [ 'L1', 'K1', 'R1', 'A',   2, '33.33', '29.99', '10',   '0.12' ],
        [ 'L2', 'K1', 'R2', 'A1',  3, '59.90', '52.41', '12.5', '0.2' ],
        [ 'L3', 'K1', 'R3', 'A1a', 1, '25.90', '23.95', '7.5',  '0.1234' ],
        [ 'L4', 'K1', 'R4', 'B',   2, '10.00', '10.00', '0',    '0' ],
        [ 'L5', 'K2', 'R5', 'A',   1, '45.00', '40.05', '11',   '0.05' ],
        [ 'L6', 'K2', 'R6', 'B',   2, '102.47', '87.09', '15',  '0.05' ],
        [ 'L8', 'K4', 'R8', 'B',   1, '20.00', '18.00', '10',   '0' ],
        )
    {
        my ( $code, $in, $record, $on, $copies, $retail, $estimated, $discount, $tax ) = @$made;
        my $order = order(
            {   basketno => $basket{$in}, biblionumber => $record{$record}, budget_id => $fund{$on},
                quantity => $copies, rrp => $retail, replacementprice => $retail, ecost => $estimated,
                unitprice => $estimated, discount => $discount, tax_rate_on_ordering => $tax,
                ( $in eq 'K4' ? ( currency => 'FICX', listprice => $retail ) : () ),
            }
        );
        $line{$code} = $order->ordernumber;
        if ( $in eq 'K1' ) { add_item($order) for 1 .. $copies }
    }
    # The standing line that pays the subscription.
    $line{L7} = order(
        {   basketno => $basket{K3}, biblionumber => $record{R7}, budget_id => $fund{A1},
            quantity => 1, rrp => '120.00', replacementprice => '120.00', ecost => '120.00',
            unitprice => '120.00', tax_rate_on_ordering => 0, subscriptionid => $subscription,
        }
    )->ordernumber;
    # L5 moves to the standing basket before its basket closes.
    TransferOrder( $line{L5}, $basket{K3} );
    Koha::Acquisition::Baskets->find( $basket{$_} )->close for qw(K1 K2);
    my $closed_group = NewBasketgroup(
        {   booksellerid => $v1->id, name => 'Remessa ficticia', closed => 1,
            deliverycomment => 'Portao lateral', basketlist => [ $basket{K1} ],
        }
    );
    my $open_group = NewBasketgroup( { booksellerid => $v2->id, name => 'Aberta ficticia', closed => 0 } );
    Koha::Acquisition::Orders->find( $line{L4} )->cancel( { reason => 'Esgotado na editora' } );
    $_->claim for map { Koha::Acquisition::Orders->find( $line{$_} ) } qw(L3 L3 L8);

    # I1 closed after receipts, shipping and adjustments; I2 open, with an adjustment that
    # encumbers while open and one that does not.
    for my $code (qw(I1 I2)) {
        $invoice{$code} = AddInvoice(
            invoicenumber => "NF-FIC-$code", booksellerid => $v1->id,
            shipmentdate  => '2027-03-09', billingdate => '2027-03-10',
        );
    }
    receive( 'L1', 'I1', 2 );
    receive( 'L2', 'I1', 1 );
    receive( 'L6', 'I2', 2 );
    ModInvoice( invoiceid => $invoice{I1}, shipmentcost => '8.00', shipmentcost_budgetid => $fund{A} );
    ModInvoice( invoiceid => $invoice{I2}, shipmentcost => '3.00', shipmentcost_budgetid => $fund{B} );
    for my $adjustment (
        [ 'I1', '5.00',  1, 'A1' ],
        [ 'I1', '-1.50', 0, 'B' ],
        [ 'I2', '2.25',  1, 'A' ],
        [ 'I2', '4.00',  0, 'A1a' ],
        )
    {
        my ( $on, $amount, $encumber, $charged ) = @$adjustment;
        Koha::Acquisition::Invoice::Adjustment->new(
            {   invoiceid => $invoice{$on}, adjustment => $amount, reason => '', note => 'Ajuste ficticio',
                budget_id => $fund{$charged}, encumber_open => $encumber,
            }
        )->store;
    }
    CloseInvoice( $invoice{I1} );

    # Suggestions in every status; the ordered one is for L3's record.
    for my $made (
        [ 'reader1', 'ASKED',     'Livro sugerido 1', undef,       undef ],
        [ 'reader1', 'CHECKED',   'Livro sugerido 2', undef,       undef ],
        [ 'reader2', 'ACCEPTED',  'Livro sugerido 3', undef,       'A' ],
        [ 'reader2', 'REJECTED',  'Livro sugerido 4', undef,       undef ],
        [ 'reader1', 'ORDERED',   'Livro ficticio R3', $record{R3}, 'A1a' ],
        [ 'reader2', 'AVAILABLE', 'Livro ficticio R1', $record{R1}, 'A' ],
        )
    {
        my ( $by, $status, $title, $biblio, $on ) = @$made;
        Koha::Suggestion->new(
            {   suggestedby => $borrower{$by}, STATUS => $status, title => $title, author => 'Autora Ficticia',
                branchcode => 'FIC', suggesteddate => '2027-02-20', biblionumber => $biblio,
                budgetid => ( defined $on ? $fund{$on} : undef ),
                ( $status eq 'REJECTED' ? ( reason => 'Fora do acervo' ) : () ),
            }
        )->store;
    }
    $made{suggestions} = "suggestedby IN ($patrons)";

    # The letters: each notice's default e-mail text in Elzevir's terms, and rows that stay
    # behind.
    letter( 'accepted', 'suggestions', 'ACCEPTED', '', 'email', 'default', 0,
        'Sugestao aceita: <<suggestions.title>>',
        "Ola <<borrowers.firstname>> <<borrowers.surname>>,\n\n<<suggestions.title>> de <<suggestions.author>> sera comprado.\n\n<<branches.branchname>>"
    );
    letter( 'rejected', 'suggestions', 'REJECTED', '', 'email', 'default', 0,
        'Sugestao recusada', "Ola [% borrower.firstname %] [% borrower.surname %],\n\n[% suggestion.title %]: [% suggestion.reason %]" );
    letter( 'ordered', 'suggestions', 'ORDERED', '', 'email', 'default', 0,
        'Sugestao pedida', "[% suggestion.title %] foi pedido.\n\n[% branch.branchname %]" );
    letter( 'available', 'suggestions', 'AVAILABLE', '', 'email', 'default', 0,
        'Sugestao disponivel', "[% suggestion.title %] chegou. Escreva para [% branch.branchemail %]." );
    letter( 'order', 'orderacquisition', 'ACQORDER', '', 'email', 'default', 0,
        'Pedido <<aqbasket.basketname>>',
        "Prezados de <<aqbooksellers.name>>, aos cuidados de <<aqcontacts.name>>:\n<order>Titulo: <<biblio.title>>, <<aqorders.quantity>> exemplares</order>\nObrigado." );
    letter( 'claim', 'claimacquisition', 'ACQCLAIM', '', 'email', 'default', 0,
        'Pedidos em atraso', "Prezados de <<aqbooksellers.name>>:\n<order><<biblio.title>></order>" );
    letter( 'accepted-branch', 'suggestions', 'ACCEPTED', 'FIC', 'email', 'default', 0, 'Aceita', 'Aceita.' );
    letter( 'rejected-sms', 'suggestions', 'REJECTED', '', 'sms', 'default', 0, 'Recusada', 'Recusada.' );
    letter( 'ordered-lang', 'suggestions', 'ORDERED', '', 'email', 'pt-BR', 0, 'Pedida', 'Pedida.' );
    letter( 'order-html', 'orderacquisition', 'ACQORDER', '', 'email', 'pt-BR', 1, 'Pedido', '<p>Pedido.</p>' );
    letter( 'claim-branch', 'claimacquisition', 'ACQCLAIM', 'FIC', 'email', 'default', 0, 'Atraso', 'Atraso.' );
    $made{letter} = 'id IN (' . ids( values %letter ) . ')';

    my $baskets = ids( values %basket );
    my $lines   = "SELECT ordernumber FROM aqorders WHERE basketno IN ($baskets)";
    my $records = ids( values %record );
    $made{$_} = "biblionumber IN ($records)" for qw(biblio biblioitems biblio_metadata items);
    $made{aqbasketgroups}             = 'id IN (' . ids( $closed_group, $open_group ) . ')';
    $made{aqbasket}                   = "basketno IN ($baskets)";
    $made{aqorders}                   = "basketno IN ($baskets)";
    $made{aqorders_items}             = "ordernumber IN ($lines)";
    $made{aqorders_transfers}         = "ordernumber_to IN ($lines)";
    $made{aqorders_claims}            = "ordernumber IN ($lines)";
    $made{aqinvoices}                 = 'invoiceid IN (' . ids( values %invoice ) . ')';
    $made{aqinvoice_adjustments}      = $made{aqinvoices};
    $made{subscription_frequencies}   = "id = $monthly";
    $made{subscription_numberpatterns} = "id = $number";
    $made{$_} = "subscriptionid = $subscription" for qw(subscription serial subscriptionhistory);

    say '-- Fictional acquisitions recorded on the Koha oracle by tools/koha-parity/acquisitions_whole_switch.pl';
    say '-- (docs/specs/migration/koha-verification.md, item 33); every row was undone afterwards.';
    my ($today) = $dbh->selectrow_array('SELECT CURDATE()');
    say "-- recorded $today";
    dump_table( $_, $made{$_} ) for qw(
        branches categories itemtypes borrowers user_permissions biblio biblioitems
        biblio_metadata items currency aqbooksellers aqcontacts aqcontract aqbudgetperiods
        aqbudgets subscription_frequencies subscription_numberpatterns subscription serial
        subscriptionhistory suggestions aqbasketgroups aqbasket aqorders aqorders_items
        aqorders_transfers aqorders_claims aqinvoices aqinvoice_adjustments letter
    );
    say 'CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);';
    say "INSERT INTO `systempreferences` VALUES ('CalculateFundValuesIncludingTax','"
        . $answer{calculatefundvaluesincludingtax}
        . "'),('OrderPriceRounding','$answer{orderpricerounding}');";

    # Each fund's figures as the funds page shows them: budget_id, code, ordered, spent,
    # the subtree's ordered and spent, and what is left.
    for my $budget ( @{ GetBudgetHierarchy($period) } ) {
        say join "\t", '-- fund', $budget->{budget_id}, $budget->{budget_code},
            map { sprintf '%.6f', $_ // 0 } $budget->{budget_ordered}, $budget->{budget_spent},
            $budget->{total_ordered}, $budget->{total_spent},
            $budget->{budget_amount} - $budget->{total_spent} - $budget->{total_ordered};
    }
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
