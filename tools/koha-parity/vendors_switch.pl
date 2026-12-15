#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records fictional vendors and contacts stored by Koha's own code
# (docs/specs/acquisitions/vendors.md, items 13 and 27): `Koha::Acquisition::Bookseller->store`,
# `contacts` and `aliases`, as the REST API's `Vendors.pm` `add` stores them, and contracts
# through `C4::Contract::AddContract`, as `admin/aqcontract.pl` adds them. The script then prints
# the rows the switch reads, in the shape of a dump: `SHOW CREATE TABLE` and one `INSERT`
# per table, holding only the fictional rows. Koha accepts what the Elzevir fits: a vendor
# without `active`, one with an empty name, notes past 2,000 characters, two addresses in
# one field, a claims contact without an address, two contacts primary for serials, a
# contact with only a fax, and the acquisitions fields of task 11.2: a vendor with every
# column, three aliases (one equal to its name), two payment method codes, a `VENDOR_TYPE`
# value, contacts with the acquisitions flags (a second primary among them), a currency the
# switch leaves out (`FICT`, without an ISO code), a negative discount, and two contracts,
# one without an end day. The `currency` rows and the vendors' authorised values are
# printed too. Everything runs inside
# one transaction that is undone at the end, and the next ids are put back exactly where
# they were, so the copy keeps none of it. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl vendors_switch.pl' > koha-vendors-oracle.sql`.
use Modern::Perl;
use C4::Context;
use C4::Contract qw( AddContract );
use Koha::Acquisition::Bookseller;
use Koha::AuthorisedValue;
use Koha::Database;

binmode STDOUT, ':encoding(UTF-8)';

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(aqbooksellers aqcontacts aqbookseller_aliases aqcontract authorised_values action_logs);
my %next    = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
$schema->storage->txn_begin;
eval {
    Koha::AuthorisedValue->new(
        { category => 'VENDOR_TYPE', authorised_value => 'dist', lib => 'Distribuidora' } )->store;
    $dbh->do(q{INSERT INTO currency (currency, symbol, rate, active, archived)
               VALUES ('FICT', 'F$', 2.5, 0, 0)});
    my $vendor = sub {
        my ( $fields, $contacts, $aliases ) = @_;
        my $stored = Koha::Acquisition::Bookseller->new($fields)->store;
        $stored->contacts( $contacts // [] );
        $stored->aliases($aliases) if $aliases;
        return $stored->id;
    };
    my @ids = (
        $vendor->(
            {
                name => 'Agencia Ficticia de Periodicos', active => 1, notes => 'Assinaturas anuais',
                phone => '5555-0100', url => 'https://example.org', address1 => 'Rua Ficticia, 1',
            },
            [
                {
                    name  => 'Ana Ficticia', position => 'Periodicos', phone => '5555-0101',
                    altphone => '5555-0109', email => 'ana@example.org', notes => 'Manhas',
                    claimissues => 1, serialsprimary => 1,
                },
                {
                    name => 'Bia Ficticia', email => 'bia@example.org, caio@example.org',
                    claimissues => 1, orderacquisition => 1,
                },
                { name => 'Caio Ficticio', email => 'caio@example.org', serialsprimary => 1 },
                { name => 'Dora Ficticia', phone => '5555-0104', claimissues => 1 },
                { fax => '5555-0108' },
            ]
        ),
        $vendor->( { name => 'Livraria Ficticia' } ),
        $vendor->(
            { name => 'Editora Ficticia', active => 0, notes => 'x' x 2010 },
            [ { name => 'Edu Ficticio', email => 'edu@example.org', acqprimary => 1 } ]
        ),
        $vendor->( { name => '', active => 1 }, [ { name => 'Sem fornecedor' } ] ),
        $vendor->(
            {
                name => 'Distribuidora Ficticia', active => 1, postal => 'Caixa Postal 9',
                address1 => 'Rua Dois, 20', address2 => 'Sala 3', address3 => '',
                address4 => 'Centro', phone => '5555-0200', fax => '5555-0201',
                url => 'https://example.org/loja', accountnumber => 'C-778', type => 'dist',
                listprice => 'REAL', invoiceprice => 'FICT', listincgst => 1,
                invoiceincgst => 0, tax_rate => 0.12, discount => 12.5, deliverytime => 15,
                gstreg => 1, external_id => 'X-1', payment_method => 'bacs|card',
            },
            [
                {
                    name => 'Gil Ficticio', email => 'gil@example.org', fax => '5555-0202',
                    orderacquisition => 1, claimacquisition => 1, acqprimary => 1,
                },
                { name => 'Hel Ficticia', email => 'hel@example.org', acqprimary => 1 },
            ],
            [
                { alias => 'Edicoes Serra' }, { alias => 'Distribuidora Ficticia' },
                { alias => 'Acao Cultural' },
            ]
        ),
        $vendor->( { name => 'Sebo Ficticio', active => 1, discount => -2, type => 'Sebo' } ),
    );
    AddContract(
        {
            booksellerid => $ids[4], contractname => 'Periodicos 2027',
            contractdescription => 'Desconto de 10%', contractstartdate => '2027-01-01',
            contractenddate => '2027-12-31',
        }
    );
    AddContract(
        {
            booksellerid => $ids[4], contractname => 'Sem fim',
            contractstartdate => '2026-01-01',
        }
    );
    my $ids = join ',', @ids;
    dump_table( 'currency',             '1' );
    dump_table( 'authorised_values',    "category IN ('VENDOR_PAYMENT_METHOD', 'VENDOR_TYPE')" );
    dump_table( 'aqbooksellers',        "id IN ($ids)" );
    dump_table( 'aqcontacts',           "booksellerid IN ($ids)" );
    dump_table( 'aqbookseller_aliases', "vendor_id IN ($ids)" );
    dump_table( 'aqcontract',           "booksellerid IN ($ids)" );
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
