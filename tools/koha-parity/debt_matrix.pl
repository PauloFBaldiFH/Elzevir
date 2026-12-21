#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha's `C4::Circulation::CanBookBeIssued` answers a patron's debt under the
# four combinations of `AllowFineOverride` and `AllFinesNeedOverride`, with no debt, a debt
# below `noissuescharge` and one above it, for the debt rows of the block matrix
# (docs/specs/circulation/desk-exceptions.md; evolution roadmap item W1-8c), in
# `crates/elzevir-domain/tests/data/koha-debt-matrix-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written; `noissuescharge` is 5 and `IssuingInProcess` off, Koha's defaults. A fictional
# branch, patron category, Item type, patron, record, Item and account line are inserted
# inside one transaction that is undone at the end, and the next ids are put back, so the
# copy keeps none of it. The script prints one tab-separated line per case: the two
# preferences, the debt in cents and where `DEBT` lands (`impossible`, `confirm` or
# `none`). No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( CanBookBeIssued );
use Koha::CirculationRules;
use Koha::Database;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTDEBT';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/debt_matrix.pl";
say "# AllowFineOverride\tAllFinesNeedOverride\tdebt\tDEBT";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        {
            branchcode   => $code,
            categorycode => $code,
            itemtype     => undef,
            rules        => { issuelength => 14, maxissueqty => 5, lengthunit => 'days' },
        }
    );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store;
    local $ENV{OVERRIDE_SYSPREF_noissuescharge}   = '5';
    local $ENV{OVERRIDE_SYSPREF_IssuingInProcess} = '0';
    for my $allow ( 0, 1 ) {
        for my $all ( 0, 1 ) {
            for my $debt ( 0, 300, 700 ) {
                $dbh->do( q{DELETE FROM accountlines WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
                if ($debt) {
                    $dbh->do(
                        q{INSERT INTO accountlines (borrowernumber, amount, amountoutstanding, debit_type_code, status, date, interface)
                          VALUES (?, ?, ?, 'MANUAL', NULL, NOW(), 'intranet')}, {}, $patron->borrowernumber,
                        $debt / 100, $debt / 100
                    );
                }
                local $ENV{OVERRIDE_SYSPREF_AllowFineOverride}    = $allow;
                local $ENV{OVERRIDE_SYSPREF_AllFinesNeedOverride} = $all;
                my ( $impossible, $confirm ) = CanBookBeIssued( $patron, $code );
                my $answer =
                      exists $impossible->{DEBT} ? 'impossible'
                    : exists $confirm->{DEBT}    ? 'confirm'
                    :                              'none';
                say join "\t", $allow, $all, $debt, $answer;
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items accountlines account_offsets
    circulation_rules statistics action_logs);
die $failure if $failure;
