#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha copies a budget with its funds (docs/specs/acquisitions/budgets.md,
# item 24): `C4::Budgets::AddBudgetPeriod`, `AddBudget` and `ModBudgetUsers` store a
# fictional budget with a three-level fund tree, owned and used by a fictional staff
# member, and a locked budget without a total; then `CloneBudgetPeriod` copies them with
# each option the copy form offers: as they are, a percentage up or down with and
# without a step to cut to, every fund set to zero, and the original marked inactive.
# The amounts are chosen so that Koha's floating point and its cut (`_round`) show: a
# third of a unit, a millionth, half a cent, and steps of a cent and five cents.
#
# The script prints one tab-separated line per copied budget and per copied fund
# (`crates/elzevir-domain/tests/data/koha-budget-copy-oracle.tsv`). Everything runs
# inside one transaction that is undone at the end, and the next ids are put back
# afterward, so the copy keeps none of it. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl budget_copy.pl' > koha-budget-copy-oracle.tsv`.
use Modern::Perl;
use C4::Context;
use C4::Budgets qw( AddBudgetPeriod AddBudget ModBudgetUsers GetBudgetUsers CloneBudgetPeriod GetBudgetPeriod );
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
            budget_period_startdate   => '2026-01-01', budget_period_enddate => '2026-12-31',
            budget_period_active      => 0, budget_period_locked => 1,
            budget_period_description => 'Travado 2026 (ficticio)',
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
            budget_amount => '333.33', budget_encumb => '90.125', budget_expend => '300',
            budget_notes  => 'Compras gerais', budget_owner_id => $staff, budget_permission => 2,
        }
    );
    ModBudgetUsers( $top, $staff, $reader );
    my $children = $fund->(
        $books,
        { budget_parent_id => $top, budget_code => 'LIV-INF', budget_name => 'Infantis', budget_amount => '10.5' }
    );
    $fund->(
        $books,
        {
            budget_parent_id => $children, budget_code => 'LIV-INF-PB', budget_name => 'Primeiros livros',
            budget_amount    => '0.000001', budget_permission => 3,
        }
    );
    $fund->( $books, { budget_code => 'PER', budget_name => 'Periodicos', budget_amount => '123.456789' } );
    $fund->( $books, { budget_code => 'MEIO', budget_name => 'Meio centavo', budget_amount => '0.005' } );
    $fund->( $books, { budget_code => 'ZERO', budget_name => 'Sem verba', budget_amount => '0' } );
    $fund->( $old, { budget_code => 'REV', budget_name => 'Revistas', budget_amount => '100', budget_permission => 1 } );

    my @cases = (
        [ 'as-is',          $books, {} ],
        [ 'up-16-step-5',   $books, { amount_change_percentage => '16', amount_change_round_increment => '5' } ],
        [ 'up-10-step-50',  $books, { amount_change_percentage => '10', amount_change_round_increment => '50' } ],
        [ 'up-10-step-0.05', $books, { amount_change_percentage => '10', amount_change_round_increment => '0.05' } ],
        [ 'up-7-step-0.1',  $books, { amount_change_percentage => '7', amount_change_round_increment => '0.1' } ],
        [ 'down-12.5-step-0.01', $books, { amount_change_percentage => '-12.5', amount_change_round_increment => '0.01' } ],
        [ 'up-33.33',       $books, { amount_change_percentage => '33.33' } ],
        [ 'step-only-5',    $books, { amount_change_round_increment => '5' } ],
        [ 'down-100',       $books, { amount_change_percentage => '-100' } ],
        [ 'zero-up-16-step-5', $books, { reset_all_budgets => 1, amount_change_percentage => '16', amount_change_round_increment => '5' } ],
        [ 'locked-no-total', $old, { amount_change_percentage => '10' } ],
        [ 'retire-original', $books, { mark_original_budget_as_inactive => 1 } ],
    );
    for my $case (@cases) {
        my ( $name, $from, $options ) = @$case;
        my $copy = CloneBudgetPeriod(
            {
                budget_period_id          => $from,
                budget_period_startdate   => '2028-01-01',
                budget_period_enddate     => '2028-12-31',
                budget_period_description => "Copia $name",
                %$options,
            }
        );
        my $period   = GetBudgetPeriod($copy);
        my $original = GetBudgetPeriod($from);
        say join "\t", 'budget', $name, map { $_ // 'NULL' } @$period{
            qw(budget_period_description budget_period_startdate budget_period_enddate budget_period_total
                budget_period_active budget_period_locked)
        }, $original->{budget_period_active};
        my $funds = $dbh->selectall_arrayref(
            q{SELECT f.budget_id, f.budget_code, p.budget_code, f.budget_name, f.budget_branchcode,
                     f.budget_amount, f.budget_encumb, f.budget_expend, f.budget_notes,
                     f.budget_owner_id, f.budget_permission
              FROM aqbudgets f LEFT JOIN aqbudgets p ON p.budget_id = f.budget_parent_id
              WHERE f.budget_period_id = ? ORDER BY f.budget_code},
            {}, $copy
        );
        for my $row (@$funds) {
            my ( $id, @fields ) = @$row;
            my $owner = $fields[8];
            $fields[8] = !defined $owner ? 'NULL' : $owner == $staff ? 'staff' : 'other';
            my @users = GetBudgetUsers($id);
            my $users = join ',', sort map { $_ == $staff ? 'staff' : $_ == $reader ? 'reader' : 'other' } @users;
            say join "\t", 'fund', $name, ( map { $_ // 'NULL' } @fields ), $users || 'NULL';
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the copy's highest one. `AcquisitionLog` may have written a log line.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1") for qw(borrowers aqbudgetperiods aqbudgets action_logs);
die $failure if $failure;
