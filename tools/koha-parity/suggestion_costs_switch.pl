#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records fictional purchase suggestions with a fund, a price and a currency, stored by
# Koha's own code (docs/specs/acquisitions/budgets.md, items 21 and 22): `AddBudgetPeriod`
# and `AddBudget` store a budget and its funds, and `Koha::Suggestion->store` stores each
# suggestion with what the staff form sends, the total as the form's `calcNewsuggTotal`
# computes it (copies times price times rate, to the cent, no copies when the quantity is
# empty). The cases: a fund, a price in another currency and copies; a currency without
# a price (the form always sends one); a price of zero; a price in an archived currency
# without copies; a fund the Elzevir leaves out (a negative amount); and a currency name
# Koha no longer has. Then the script prints the rows the switch reads, in the shape of a
# dump: `SHOW CREATE TABLE` and one `INSERT` per table, holding only the fictional rows
# and the copy's two currencies the suggestions name. Everything runs inside one
# transaction that is undone at the end, and the next ids are put back afterward, so the
# copy keeps none of it. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl suggestion_costs_switch.pl' > koha-suggestion-costs-oracle.sql`.
use Modern::Perl;
use C4::Context;
use C4::Budgets qw( AddBudgetPeriod AddBudget );
use Koha::Database;
use Koha::Suggestion;

binmode STDOUT, ':encoding(UTF-8)';

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICT', 'Biblioteca Ficticia')});
    $dbh->do(
        q{INSERT INTO currency (currency, symbol, isocode, rate, active, archived)
          VALUES ('FICEUR', 'E', 'EUR', 6.25, 0, 1)}
    );
    my $books = AddBudgetPeriod(
        {
            budget_period_startdate   => '2027-01-01', budget_period_enddate => '2027-12-31',
            budget_period_active      => 1, budget_period_description => 'Livros 2027 (ficticio)',
            budget_period_total       => '1000', budget_period_locked => 0,
        }
    );
    my %fund;
    for my $fields (
        { budget_code => 'LIV', budget_name => 'Livros',     budget_amount => '600' },
        { budget_code => 'PER', budget_name => 'Periodicos', budget_amount => '300' },
        { budget_code => 'NEG', budget_name => 'Negativo',   budget_amount => '-1' },
        )
    {
        $fund{ $fields->{budget_code} } =
            AddBudget( { budget_period_id => $books, budget_permission => 0, %$fields } );
    }
    my %rate = map { $_->[0] => $_->[1] }
        @{ $dbh->selectall_arrayref(q{SELECT currency, rate FROM currency}) };
    # The total the staff form's `calcNewsuggTotal` puts in its read-only field.
    my $total = sub {
        my ( $quantity, $price, $currency ) = @_;
        return sprintf '%.2f', ( $quantity // 0 ) * $price * ( $rate{$currency} // 0 );
    };
    my @suggestions = (
        [ 'Atlas fictício dos rios', 3, 'LIV', 'USD', '12.50' ],
        [ 'Contos sem preço', undef, undef, 'REAL', undef ],
        [ 'Revista doada', 1, 'PER', 'REAL', '0' ],
        [ 'Guia em moeda arquivada', undef, undef, 'FICEUR', '10' ],
        [ 'Mapa de fundo recusado', 1, 'NEG', 'REAL', '5' ],
        [ 'Livro em moeda extinta', 2, undef, 'FICXXX', '7.25' ],
    );
    my @ids;
    for my $suggestion (@suggestions) {
        my ( $title, $quantity, $code, $currency, $price ) = @$suggestion;
        my $stored = Koha::Suggestion->new(
            {
                title    => $title, suggesteddate => '2026-12-01', branchcode => 'FICT',
                quantity => $quantity, currency => $currency,
                budgetid => defined $code ? $fund{$code} : undef,
                price    => $price // '',
                total    => defined $price ? $total->( $quantity, $price, $currency ) : '',
            }
        )->store;
        push @ids, $stored->suggestionid;
    }

    my $funds = join ',', values %fund;
    dump_table( 'branches',        q{branchcode = 'FICT'} );
    dump_table( 'currency',        q{currency IN ('REAL', 'USD', 'FICEUR')} );
    dump_table( 'aqbudgetperiods', "budget_period_id = $books" );
    dump_table( 'aqbudgets',       "budget_id IN ($funds)" );
    dump_table( 'suggestions',     'suggestionid IN (' . join( ',', @ids ) . ')' );
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the copy's highest one. `AcquisitionLog` may have written a log line.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1") for qw(aqbudgetperiods aqbudgets suggestions action_logs);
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
