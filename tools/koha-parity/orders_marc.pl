#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the lines Koha's own `Koha::MarcOrder` makes from a fictional MARC file
# (docs/specs/acquisitions/orders.md, items 15 and 28), for
# `crates/elzevir-app/tests/data/koha-marc-order.xml`.
#
# `MarcFieldsToOrder` and `MarcItemFieldsToOrder` are given to this process only, through
# Koha's `OVERRIDE_SYSPREF_` variables, so no preference is written. The file is staged
# with `C4::ImportBatch::BatchStageMarcRecords` and read with
# `Koha::MarcOrder->import_biblios_list`, as `addorderiso2709.pl` shows it. For each record
# the script posts what that page's form holds when staff change nothing but choose the
# default fund (fund LIV): the values the template writes into its inputs (prices through
# the `Price` filter for editing), each Item's fund filled by `checkOrderBudgets` from the
# record's fund, else the default; then it calls `Koha::MarcOrder::add_items_from_import_record`
# as `import_record_and_create_order_lines` does once the record is in the catalog. The
# record itself is a bare row inserted here, so no search index sees it.
#
# A vendor (list prices without tax, tax 5%, discount 10%), a budget with funds LIV and
# INF, a basket that makes its Items on receiving, two branches, an Item type, a shelving
# location and a collection are inserted inside one transaction that is undone at the end,
# and the next ids are put back exactly where they were, so the copy keeps none of it.
# The script prints, per record and fund, each line's stored values and its Items; no
# patron data. Run it on the disposable oracle only, with
# `perl orders_marc.pl koha-marc-order.xml > koha-marc-order-oracle.tsv` inside
# `koha-shell library`.
use Modern::Perl;

BEGIN {
    $ENV{OVERRIDE_SYSPREF_MarcFieldsToOrder} = join "\n",
        'price: 947$a|947$c', 'replacementprice: 947$r', 'quantity: 969$q', 'budget_code: 947$f',
        'discount: 947$d';
    $ENV{OVERRIDE_SYSPREF_MarcItemFieldsToOrder} = join "\n",
        'homebranch: 975$a', 'holdingbranch: 975$b', 'itype: 975$y', 'location: 975$c',
        'ccode: 975$8', 'itemcallnumber: 975$o', 'barcode: 975$x', 'copyno: 975$t',
        'price: 975$p', 'quantity: 975$q', 'budget_code: 975$f';
}
use C4::Context;
use C4::Biblio qw( GetMarcPrice GetMarcQuantity );
use C4::ImportBatch qw( BatchStageMarcRecords );
use Koha::Acquisition::Booksellers;
use Koha::Database;
use Koha::Import::Records;
use Koha::MarcOrder;
use Koha::Template::Plugin::Price;
use MARC::File::XML ( BinaryEncoding => 'utf8', RecordFormat => 'MARC21' );
use MARC::Batch;

binmode STDOUT, ':encoding(UTF-8)';

my $file = shift or die "usage: $0 koha-marc-order.xml\n";
my $batch_of_file = MARC::Batch->new( 'XML', $file );
my @records;
while ( my $record = $batch_of_file->next ) { push @records, $record }

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(
    aqbooksellers aqbudgetperiods aqbudgets aqbasket aqorders biblio biblioitems items
    import_batches import_records authorised_values action_logs zebraqueue background_jobs
);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
my @out;
$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('BIBA', 'Biblioteca A'), ('BIBB', 'Biblioteca B')});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('LIVRO', 'Livro')});
    $dbh->do(
        q{INSERT INTO authorised_values (category, authorised_value, lib)
          VALUES ('LOC', 'ACERVO', 'Acervo'), ('CCODE', 'FICT', 'Ficção')}
    );
    # The copy's sample patron stands for the staff member (`aqorders.created_by`).
    my $patron = $dbh->selectrow_array(q{SELECT MIN(borrowernumber) FROM borrowers});
    C4::Context->set_userenv( $patron, 'orders_marc', '', '', '', 'BIBA', 'Biblioteca A', 0 );

    $dbh->do(
        q{INSERT INTO aqbooksellers (name, active, listincgst, invoiceincgst, tax_rate, discount)
          VALUES ('Livraria Ficticia', 1, 0, 0, 0.05, 10)}
    );
    my $vendor_id = $dbh->last_insert_id( undef, undef, 'aqbooksellers', 'id' );
    my $vendor    = Koha::Acquisition::Booksellers->find($vendor_id);
    $dbh->do(
        q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate,
          budget_period_active, budget_period_description, budget_period_total)
          VALUES ('2027-01-01', '2027-12-31', 1, 'Ficticio', 1000)}
    );
    my $period = $dbh->last_insert_id( undef, undef, 'aqbudgetperiods', 'budget_period_id' );
    my %fund_id;
    for my $code (qw( LIV INF )) {
        $dbh->do(
            q{INSERT INTO aqbudgets (budget_period_id, budget_code, budget_name, budget_amount)
              VALUES (?, ?, ?, 500)}, undef, $period, $code, $code
        );
        $fund_id{$code} = $dbh->last_insert_id( undef, undef, 'aqbudgets', 'budget_id' );
    }
    my %code_of = reverse %fund_id;
    my $default = $fund_id{LIV};
    $dbh->do(
        q{INSERT INTO aqbasket (basketname, booksellerid, create_items) VALUES ('Cesta ficticia', ?, 'receiving')},
        undef, $vendor_id
    );
    my $basket = $dbh->last_insert_id( undef, undef, 'aqbasket', 'basketno' );

    my $editing = sub { Koha::Template::Plugin::Price->filter( $_[0], undef, { on_editing => 1 } ) };
    my $order_record = sub {
        my ( $cell, $marcrecord, $name ) = @_;
        $dbh->do( q{INSERT INTO biblio (title, datecreated) VALUES (?, '2027-01-02')}, undef, $name );
        my $biblio = $dbh->last_insert_id( undef, undef, 'biblio', 'biblionumber' );
        $dbh->do( q{INSERT INTO biblioitems (biblionumber) VALUES (?)}, undef, $biblio );
        my $record_fund = $cell->{budget_id} || $default;
        my @items       = @{ $cell->{iteminfos} || [] };
        my $column      = sub {
            my ($key) = @_;
            return [ map { $_->{$key} // '' } @items ];
        };
        my $posted = {
            quantity                  => scalar(@items),
            homebranches              => $column->('homebranch'),
            holdingbranches           => $column->('holdingbranch'),
            itypes                    => $column->('itype'),
            nonpublic_notes           => [ map { '' } @items ],
            public_notes              => [ map { '' } @items ],
            locs                      => $column->('location'),
            ccodes                    => $column->('ccode'),
            notforloans               => [ map { '' } @items ],
            uris                      => $column->('uri'),
            copynos                   => $column->('copyno'),
            budget_codes              => [ map { $_->{budget_id} || $record_fund } @items ],
            itemprices                => [ map { $editing->( $_->{price} ) } @items ],
            replacementprices         => [ map { $editing->( $_->{replacementprice} ) } @items ],
            itemcallnumbers           => $column->('itemcallnumber'),
            coded_location_qualifiers => [ map { '' } @items ],
            barcodes                  => $column->('barcode'),
            enumchrons                => [ map { '' } @items ],
            c_quantity                => ( length( $cell->{quantity} // q{} ) ? $cell->{quantity} : 1 )
                || GetMarcQuantity( $marcrecord, 'MARC21' ) || 1,
            c_budget_id         => $record_fund,
            c_discount          => $cell->{discount},
            c_sort1             => '',
            c_sort2             => '',
            c_replacement_price => $editing->( $cell->{replacementprice} ),
            c_price             => $editing->( $cell->{price} ) || GetMarcPrice( $marcrecord, 'MARC21' ),
        };
        Koha::MarcOrder::add_items_from_import_record(
            {
                record_result      => { biblionumber => $biblio, marcrecord => $marcrecord },
                basket_id          => $basket,
                vendor             => $vendor,
                budget_id          => $default,
                agent              => 'client',
                client_item_fields => $posted,
            }
        );
        my $lines = $dbh->selectall_arrayref(
            q{SELECT * FROM aqorders WHERE biblionumber = ? ORDER BY ordernumber}, { Slice => {} }, $biblio );
        my @rows;
        for my $line (@$lines) {
            my $fund = $code_of{ $line->{budget_id} };
            my @values = (
                [ quantity     => $line->{quantity} ],
                [ discount     => sprintf( '%.4f', $line->{discount} // 0 ) ],
                [ uncertain    => $line->{uncertainprice} // 'null' ],
                [ replacement  => $line->{replacementprice} // 'null' ],
                [ retail       => "$line->{rrp_tax_included} / $line->{rrp_tax_excluded}" ],
                [ estimated    => "$line->{ecost_tax_included} / $line->{ecost_tax_excluded}" ],
                [ unit         => "$line->{unitprice_tax_included} / $line->{unitprice_tax_excluded}" ],
                [ tax_value    => $line->{tax_value_on_ordering} ],
            );
            my $items = $dbh->selectall_arrayref(
                q{SELECT i.* FROM items i JOIN aqorders_items o USING (itemnumber)
                  WHERE o.ordernumber = ? ORDER BY i.itemnumber}, { Slice => {} }, $line->{ordernumber}
            );
            for my $item (@$items) {
                push @values, [
                    item => join ', ',
                    map { $item->{$_} // '-' }
                        qw( homebranch holdingbranch itype location ccode itemcallnumber copynumber barcode price )
                ];
            }
            push @rows, map { join "\t", $name, $fund, @$_ } @values;
        }
        return @rows;
    };

    # The first four records in one batch; the fifth alone, since Koha stops the page.
    my %name_of;
    my @named = qw( romance guia atlas revista mapa );
    for my $part ( [ 0 .. 3 ], [4] ) {
        my ($batch_id) = BatchStageMarcRecords(
            'biblio', 'UTF-8', [ @records[@$part] ], 'koha-marc-order.xml', undef, 'ficticio', '', 0, 0
        );
        my @staged = Koha::Import::Records->search( { import_batch_id => $batch_id }, { order_by => 'record_sequence' } )->as_list;
        @name_of{ map { $_->import_record_id } @staged } = @named[@$part];
        my $list = eval { Koha::MarcOrder->import_biblios_list($batch_id) };
        if ( my $error = $@ ) {
            my ($why) = $error =~ /^(Invalid number of fields detected)/;
            push @out, join "\t", $named[$_], '-', 'refused', $why // 'other' for @$part;
            next;
        }
        my %marc_of = map { $_->import_record_id => $_->get_marc_record } @staged;
        my %rows;
        for my $cell ( @{ $list->{import_biblio_list} } ) {
            my $id = $cell->{import_record_id};
            $rows{ $name_of{$id} } = [ $order_record->( $cell, $marc_of{$id}, $name_of{$id} ) ];
        }
        push @out, sort map { @{ $rows{$_} } } keys %rows;
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
say for @out;
