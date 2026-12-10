#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records fictional budgets and funds stored by Koha's own code
# (docs/specs/acquisitions/budgets.md, item 22): `C4::Budgets::AddBudgetPeriod`,
# `AddBudget` and `ModBudgetUsers` store them, in a fictional branch with a fictional
# staff member and a fictional reader, then the script prints the rows the switch reads,
# in the shape of a dump: `SHOW CREATE TABLE` and one `INSERT` per table, holding only
# the fictional rows. Koha accepts what the Elzevir refuses or leaves out: a budget that
# ends before it starts, a code repeated with another case, a fund without code or name,
# a negative amount, a threshold above 1,000%, a parent in another budget, and children
# given more than their parent. Everything runs inside one transaction that is undone at
# the end, and the next ids are put back afterward, so the copy keeps none of it. Run it
# on the disposable oracle only, with
# `koha-shell library -c 'perl budgets_switch.pl' > koha-budgets-oracle.sql`.
use Modern::Perl;
use C4::Context;
use C4::Budgets qw( AddBudgetPeriod AddBudget ModBudgetUsers );
use Koha::Database;

binmode STDOUT, ':encoding(UTF-8)';

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICT', 'Biblioteca Ficticia')});
    $dbh->do(q{INSERT INTO categories (categorycode, description, category_type) VALUES ('FICT', 'Ficticia', 'A')});
    $dbh->do(
        q{INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode, flags, userid)
          VALUES ('FICT-1', 'Compradora', 'Ana', 'FICT', 'FICT', 1, 'compras-ficticia')}
    );
    my $staff = $dbh->last_insert_id( undef, undef, 'borrowers', 'borrowernumber' );
    $dbh->do(
        q{INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode, flags)
          VALUES ('FICT-2', 'Leitora', 'Bia', 'FICT', 'FICT', 0)}
    );
    my $reader = $dbh->last_insert_id( undef, undef, 'borrowers', 'borrowernumber' );

    my $books = AddBudgetPeriod(
        {
            budget_period_startdate   => '2027-01-01', budget_period_enddate => '2027-12-31',
            budget_period_active      => 1, budget_period_description => 'Livros 2027 (ficticio)',
            budget_period_total       => '1000', budget_period_locked => 0,
        }
    );
    my $old = AddBudgetPeriod(
        {
            budget_period_startdate => '2026-01-01', budget_period_enddate => '2026-12-31',
            budget_period_active    => 0, budget_period_locked => 1,
        }
    );
    my $backwards = AddBudgetPeriod(
        {
            budget_period_startdate   => '2027-12-31', budget_period_enddate => '2027-01-01',
            budget_period_description => 'Ao contrario',
        }
    );
    my $fund = sub {
        my ( $period, $fields ) = @_;
        return AddBudget( { budget_period_id => $period, budget_permission => 0, %$fields } );
    };
    my $top = $fund->(
        $books,
        {
            budget_code   => 'LIV', budget_name => 'Livros', budget_branchcode => 'FICT',
            budget_amount => '600', budget_encumb => '90.125', budget_expend => '550',
            budget_notes  => 'Compras gerais', budget_owner_id => $staff, budget_permission => 2,
        }
    );
    ModBudgetUsers( $top, $staff, $reader );
    $fund->(
        $books,
        {
            budget_parent_id => $top, budget_code => 'liv-inf', budget_name => 'Infantis',
            budget_amount    => '700', budget_permission => 3,
        }
    );
    my $repeated = $fund->(
        $books,
        { budget_parent_id => $top, budget_code => 'LIV-INF', budget_name => 'Repetido', budget_amount => '1' }
    );
    $fund->(
        $books,
        { budget_parent_id => $repeated, budget_code => 'SOB', budget_name => 'Sob o repetido', budget_amount => '1' }
    );
    $fund->( $books, { budget_amount => '50', budget_expend => '-3' } );
    $fund->( $books, { budget_code => 'NEG', budget_name => 'Negativo', budget_amount => '-1' } );
    $fund->(
        $books,
        { budget_code => 'PER', budget_name => 'Periodicos', budget_amount => '500', budget_encumb => '2000' }
    );
    my $magazines = $fund->(
        $old,
        { budget_code => 'REV', budget_name => 'Revistas', budget_amount => '10.123456', budget_permission => 1 }
    );
    $fund->(
        $books,
        { budget_parent_id => $magazines, budget_code => 'FORA', budget_name => 'Pai em outro', budget_amount => '1' }
    );
    $fund->( $backwards, { budget_code => 'X', budget_name => 'Orcamento ao contrario', budget_amount => '1' } );

    my $periods = join ',', $books, $old, $backwards;
    dump_table( 'branches',        q{branchcode = 'FICT'} );
    dump_table( 'categories',      q{categorycode = 'FICT'} );
    dump_table( 'borrowers',       "borrowernumber IN ($staff, $reader)" );
    dump_table( 'aqbudgetperiods', "budget_period_id IN ($periods)" );
    dump_table( 'aqbudgets',       "budget_period_id IN ($periods)" );
    dump_table( 'aqbudgetborrowers', "budget_id = $top" );
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the copy's highest one. `AcquisitionLog` may have written a log line.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1") for qw(borrowers aqbudgetperiods aqbudgets action_logs);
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
