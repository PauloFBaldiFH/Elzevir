#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records fictional vendors and contacts stored by Koha's own code
# (docs/specs/acquisitions/vendors.md, item 13): `Koha::Acquisition::Bookseller->store`
# and `contacts`, as the REST API's `Vendors.pm` `add` stores them. The script then prints
# the rows the switch reads, in the shape of a dump: `SHOW CREATE TABLE` and one `INSERT`
# per table, holding only the fictional rows. Koha accepts what the Elzevir fits: a vendor
# without `active`, one with an empty name, notes past 2,000 characters, two addresses in
# one field, a claims contact without an address, two contacts primary for serials, a
# contact with only a fax, and the acquisitions fields of task 11.2. Everything runs inside
# one transaction that is undone at the end, and the next ids are put back exactly where
# they were, so the copy keeps none of it. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl vendors_switch.pl' > koha-vendors-oracle.sql`.
use Modern::Perl;
use C4::Context;
use Koha::Acquisition::Bookseller;
use Koha::Database;

binmode STDOUT, ':encoding(UTF-8)';

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(aqbooksellers aqcontacts action_logs);
my %next    = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
$schema->storage->txn_begin;
eval {
    my $vendor = sub {
        my ( $fields, $contacts ) = @_;
        my $stored = Koha::Acquisition::Bookseller->new($fields)->store;
        $stored->contacts( $contacts // [] );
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
    );
    my $ids = join ',', @ids;
    dump_table( 'aqbooksellers', "id IN ($ids)" );
    dump_table( 'aqcontacts',    "booksellerid IN ($ids)" );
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
