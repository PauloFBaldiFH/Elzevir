#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records when Koha charges the enrolment fee of a patron category
# (`categories.enrolmentfee`, `FeeOnChangePatronCategory`; evolution roadmap item W2-24),
# in `crates/elzevir-store/tests/data/koha-enrolment-fees-oracle.tsv`: the account lines that a
# registration (`Koha::Patron->store`), a renewal (`renew_account`), a change of category
# and a save that keeps the category write, for categories with and without a fee.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written. A fictional branch, two fictional categories and
# fictional patrons are inserted inside one transaction that is undone at the end, and the
# next ids are put back exactly where they were, so the copy keeps none of it; no other
# patron is read. The script prints one tab-separated line per case. Run it on the
# disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use Koha::Account::Lines;
use Koha::Database;
use Koha::Patron;
use Koha::Patrons;

my ( $branch, $from, $to ) = ( 'FICTFEE', 'FICTFEEA', 'FICTFEEB' );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my %next;
for my $table (qw( borrowers accountlines account_offsets action_logs )) {
    my $status = $dbh->selectrow_hashref( q{SHOW TABLE STATUS LIKE ?}, {}, $table );
    $next{$table} = $status->{Auto_increment};
}

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/enrolment_fees.pl";
say "# operation\tFeeOnChangePatronCategory\tfee of the category\tfee of the new category\tdebits, type and amount";

local $ENV{OVERRIDE_SYSPREF_BorrowersLog}              = 0;
local $ENV{OVERRIDE_SYSPREF_FinesLog}                  = 0;
local $ENV{OVERRIDE_SYSPREF_CardnumberLog}             = 0;
local $ENV{OVERRIDE_SYSPREF_autoMemberNum}             = 0;
local $ENV{OVERRIDE_SYSPREF_TrackLastPatronActivityTriggers} = '';
my $count = 0;

sub fee { my ( $category, $fee ) = @_; $dbh->do( q{UPDATE categories SET enrolmentfee = ? WHERE categorycode = ?}, {}, $fee, $category ); return; }

sub enrol {
    my ($category) = @_;
    $count++;
    return Koha::Patron->new(
        {
            cardnumber => "FICTFEE$count", surname => 'Ficticio', firstname => 'Leitor',
            userid     => "fictfee$count", branchcode => $branch, categorycode => $category,
        }
    )->store;
}

# What the operation wrote on the account since the last look.
sub written {
    my ( $patron, $seen ) = @_;
    my @lines = Koha::Account::Lines->search( { borrowernumber => $patron->borrowernumber }, { order_by => 'accountlines_id' } )->as_list;
    my @new = grep { !$seen->{ $_->accountlines_id }++ } @lines;
    return join( ' ', map { $_->debit_type_code . '=' . sprintf( '%.2f', $_->amount ) } @new ) || 'none';
}

sub text { my ($fee) = @_; return defined $fee ? $fee : 'NULL'; }

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $branch );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $_
    ) for ( $from, $to );
    my @fees = ( undef, '0.00', '0.01', '5.00', '12.34' );
    for my $on ( '', 0, 1 ) {
        local $ENV{OVERRIDE_SYSPREF_FeeOnChangePatronCategory} = $on;
        for my $fee (@fees) {
            fee( $from, $fee );
            my %seen;
            my $patron = enrol($from);
            say join "\t", 'enrol', $on, text($fee), '', written( $patron, \%seen );
            $patron = Koha::Patrons->find( $patron->borrowernumber );
            $patron->renew_account;
            say join "\t", 'renew', $on, text($fee), '', written( $patron, \%seen );
            $patron = Koha::Patrons->find( $patron->borrowernumber );
            $patron->set( { firstname => 'Outro' } )->store;
            say join "\t", 'save', $on, text($fee), '', written( $patron, \%seen );
            for my $other (@fees) {
                fee( $from, $fee );
                fee( $to,   $other );
                my %before;
                my $changed = enrol($from);
                written( $changed, \%before );
                $changed = Koha::Patrons->find( $changed->borrowernumber );
                $changed->set( { categorycode => $to } )->store;
                say join "\t", 'change', $on, text($fee), text($other), written( $changed, \%before );
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
for my $table ( sort keys %next ) {
    $dbh->do("ALTER TABLE $table AUTO_INCREMENT = $next{$table}") if defined $next{$table};
}
die $failure if $failure;
