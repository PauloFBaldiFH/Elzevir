#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha's own code applies `maxreserves`, the total of holds a patron may have
# (docs/specs/operations/policy-choices.md, item 31; evolution roadmap item W2-28), for
# `crates/elzevir-domain/tests/data/koha-total-holds-oracle.tsv`, through
# `Koha::Patron::can_place_holds`, which the OPAC, the API and the staff read.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so it is not written. A fictional branch, patron category, patron, records and
# holds are inserted inside one transaction that is undone at the end, and the next ids
# are put back. The script prints one tab-separated line per case: the preference's text, the holds the patron has, and
# Koha's answer. No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use Koha::Database;
use Koha::Hold;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

my $code   = 'FICTHOLD';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/total_holds.pl";
say "# preference\tholds\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $number = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store->borrowernumber;
    for my $holds ( 0 .. 3 ) {
        if ($holds) {
            my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
            Koha::Hold->new(
                {
                    borrowernumber => $number, biblionumber => $biblionumber, branchcode => $code,
                    priority       => 1,       reservedate  => '2026-01-01',
                }
            )->store;
        }
        for my $limit ( '', '0', '1', '2', '50' ) {
            local $ENV{OVERRIDE_SYSPREF_maxreserves} = $limit;
            my $result = Koha::Patrons->find($number)->can_place_holds;
            my $full   = grep { $_->message eq 'hold_limit' } @{ $result->messages };
            say join "\t", $limit, $holds, $full ? 'hold_limit' : 'places';
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata action_logs);
# Koha archives reserves under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE reserves AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(reserve_id), 0) FROM old_reserves") );
die $failure if $failure;
