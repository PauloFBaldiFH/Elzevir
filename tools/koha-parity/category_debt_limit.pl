#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha's own code reads the debt limit of a patron category
# (`categories.noissuescharge`) beside the preference `noissuescharge`
# (docs/specs/operations/policy-choices.md, items 109 to 113; evolution roadmap item R-03), in
# `crates/elzevir-domain/tests/data/koha-category-debt-limit-oracle.tsv`, through
# `Koha::Patron::is_patron_inside_charge_limits`, which the checkout and SIP2 read.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable,
# so no preference is written. A fictional branch, patron category, patron and account line
# are written inside one transaction that is undone at the end; the ids they took are left
# as a gap. The script prints one tab-separated line per case: the category's column
# (`null` for none), the preference's text, the debt in cents, and Koha's answer. No patron
# data. Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Context;
use Koha::Database;
use Koha::Patron;
use Koha::Patrons;

my $code   = 'FICTCATD';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/category_debt_limit.pl';
say "# category\tpreference\tdebt\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $id = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store->borrowernumber;
    for my $category ( undef, 0, 2, 20 ) {
        $dbh->do( q{UPDATE categories SET noissuescharge = ? WHERE categorycode = ?}, {}, $category, $code );
        for my $preference ( '', '0', '5' ) {
            for my $debt ( 0, 200, 201, 500, 501, 2000, 2001 ) {
                $dbh->do( q{DELETE FROM accountlines WHERE borrowernumber = ?}, {}, $id );
                $dbh->do(
                    q{INSERT INTO accountlines (borrowernumber, amount, amountoutstanding, debit_type_code, status, date, interface)
                      VALUES (?, ?, ?, 'MANUAL', NULL, NOW(), 'intranet')}, {}, $id, $debt / 100, $debt / 100
                ) if $debt;
                local $ENV{OVERRIDE_SYSPREF_noissuescharge} = $preference;
                my $over = Koha::Patrons->find($id)->is_patron_inside_charge_limits->{noissuescharge}->{overlimit};
                say join "\t", $category // 'null', $preference, $debt, $over ? 'over' : 'inside';
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
