#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha charges for a lost Item, and where it stops a fine capped at the
# replacement price, under `useDefaultReplacementCost` and `ProcessingFeeNote`
# (docs/specs/circulation/lost-items.md, item 4a; evolution roadmap item W2-28), in
# `crates/elzevir-store/tests/data/koha-default-replacement-cost-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# Item type, patron, record and Item and the account lines are inserted inside one
# transaction that is undone at the end, and the next ids are put back. The script prints
# one tab-separated line per case: whether the default is used, the Item's price, the Item
# type's price ("-" is NULL), the note, the lines `C4::Accounts::chargelostitem` writes
# (type, amount and note), and the fine of ten days at 10.00 that `C4::Overdues::CalcFine`
# gives with `cap_fine_to_replacement_price`; amounts in cents. No patron data. Run it on
# the disposable oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Accounts qw( chargelostitem );
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Overdues qw( CalcFine );
use Koha::Account::Lines;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}       = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue} = 0;

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/default_replacement_cost.pl";
say "# use default\titem price\ttype price\tnote\tlines\tcapped fine";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        { branchcode => $code, itemtype => $code, rules => { lost_item_processing_fee => 3 } } );
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => $code, itemtype => $code,
            rules => { fine => 10, chargeperiod => 1, lengthunit => 'days', cap_fine_to_replacement_price => 1 },
        }
    );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $number = Koha::Item->new(
        {
            biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
            barcode      => $code,
        }
    )->store->itemnumber;
    my $due = dt_from_string('2026-11-02 23:59:00');
    my $end = dt_from_string('2026-11-12 23:59:00');
    for my $use ( 0, 1 ) {
        for my $price ( undef, 0, 45 ) {
            for my $default ( undef, 0, 60 ) {
                for my $note ( '', 'Etiqueta e capa' ) {
                    local $ENV{OVERRIDE_SYSPREF_useDefaultReplacementCost} = $use;
                    local $ENV{OVERRIDE_SYSPREF_ProcessingFeeNote}         = $note;
                    $dbh->do( q{DELETE FROM accountlines WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
                    $dbh->do( q{UPDATE itemtypes SET defaultreplacecost = ? WHERE itemtype = ?}, {}, $default, $code );
                    $dbh->do( q{UPDATE items SET replacementprice = ? WHERE itemnumber = ?},     {}, $price,   $number );
                    chargelostitem( $patron->borrowernumber, $number, $price, 'Lost Item' );
                    my @lines = Koha::Account::Lines->search( { borrowernumber => $patron->borrowernumber },
                        { order_by => 'accountlines_id' } )->as_list;
                    my ($fine) = CalcFine( Koha::Items->find($number)->unblessed, $code, $code, $due, $end );
                    say join "\t", $use, ( map { defined $_ ? $_ * 100 : '-' } $price, $default ), $note || '-',
                        join( ', ',
                        map { join ' ', $_->debit_type_code, sprintf( '%.0f', 100 * $_->amount ), $_->note || '-' } @lines )
                        || 'none',
                        sprintf( '%.0f', 100 * $fine );
                }
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules action_logs accountlines account_offsets);
die $failure if $failure;
