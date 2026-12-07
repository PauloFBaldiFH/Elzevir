#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with fictional currencies (docs/specs/acquisitions/budgets.md,
# item 7): Koha's own code stores them (`Koha::Acquisition::Currency->store`, which takes
# the active flag from every other currency when it stores an active one), the script
# prints which currency is active after each store, then prints the rows the switch
# reads, in the shape of a dump: `SHOW CREATE TABLE` and one `INSERT`, after one fictional
# patron, since a dump without patrons is refused. Everything runs inside one
# transaction that is undone at the end, so the copy keeps its own currencies. Run it on
# the disposable oracle only, with `koha-shell library -c 'perl currencies_switch.pl'`.
use Modern::Perl;
use C4::Context;
use Koha::Database;
use Koha::Acquisition::Currencies;
use Koha::Acquisition::Currency;

binmode STDOUT, ':encoding(UTF-8)';

# Name, then the columns Koha's form sets. REAL has no ISO code, as on the copy; PESO has
# none either; DOLAR repeats USD's code; LIBRA has no rate; JPY has neither code nor
# symbol but is named by its code; FRANCO is made active and then REAL again.
my @stores = (
    [ REAL  => { symbol => 'R$',  rate => 1,       active => 1, p_sep_by_space => 1 } ],
    [ USD   => { symbol => 'US$', isocode => 'USD', rate => 5.4321, p_sep_by_space => 1 } ],
    [ EURO  => { symbol => '€', isocode => 'EUR', rate => 6.12, p_cs_precedes => 0, p_sep_by_space => 1 } ],
    [ PESO  => { symbol => '$',   rate => 0.0058,  archived => 1 } ],
    [ DOLAR => { symbol => 'U$',  isocode => 'USD', rate => 5.5 } ],
    [ LIBRA => { symbol => '£',   isocode => 'GBP' } ],
    [ JPY   => { rate => 0.03621 } ],
    [ FRANCO => { symbol => 'CHF', isocode => 'CHF', rate => 1, active => 1, p_sep_by_space => 1 } ],
    [ REAL  => { symbol => 'R$',  rate => 1,       active => 1, p_sep_by_space => 1 } ],
);

my $schema = Koha::Database->schema;
$schema->storage->txn_begin;
my $dbh = C4::Context->dbh;
eval {
    $dbh->do('DELETE FROM currency');
    for my $store (@stores) {
        my ( $name, $columns ) = @$store;
        my $currency = Koha::Acquisition::Currencies->find($name)
            // Koha::Acquisition::Currency->new( { currency => $name } );
        $currency->set($columns)->store;
        my $active = join ',', map { $_->currency }
            Koha::Acquisition::Currencies->search( { active => 1 }, { order_by => 'currency' } )->as_list;
        say "-- stored: $name; active: ", $active || 'none';
    }
    say 'CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);';
    say "INSERT INTO `borrowers` VALUES (1,'Ficticia');";
    dump_table( 'currency', '1' );
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;

# Prints a table as a dump does: its definition, then its rows, numbers bare.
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
