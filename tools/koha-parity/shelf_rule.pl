#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the location an Item has after it is checked in or lent, under
# `UpdateItemLocationOnCheckin` and `UpdateItemLocationOnCheckout`
# (docs/specs/circulation/lost-items.md, item 2b; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-shelf-rule-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# item type, patron, record and Item are inserted inside one transaction that is undone at
# the end, and the next ids are put back. The script prints one tab-separated line per
# case: the moment, the rules, the location and the permanent location before, and both
# after ("-" is none; `A` and `B` are fictional locations). No patron data. Run it on the
# disposable oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddReturn );
use C4::Context;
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

my @rules = (
    '', '_ALL_: CART', '_ALL_: _BLANK_', '_ALL_: _PERM_', 'A: B', 'A: _BLANK_', '_BLANK_: A',
    'CART: _PERM_', 'PROC: _PERM_', 'A: CART', '_BLANK_: PROC', "A: B\nB: A", "_ALL_: B\nA: _BLANK_",
);
my @before = ( [ undef, undef ], [ 'A', 'A' ], [ 'B', 'B' ], [ 'CART', 'A' ], [ 'CART', undef ], [ 'PROC', 'A' ] );

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/shelf_rule.pl";
say "# moment\trules\tlocation\tpermanent\tlocation after\tpermanent after";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $number = Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store->itemnumber;
    my $shown = sub { join "\t", map { defined $_ && $_ ne '' ? $_ : '-' } @_ };
    for my $moment ( 'in', 'out' ) {
        for my $rules (@rules) {
            local $ENV{OVERRIDE_SYSPREF_UpdateItemLocationOnCheckin}  = $moment eq 'in'  ? $rules : '';
            local $ENV{OVERRIDE_SYSPREF_UpdateItemLocationOnCheckout} = $moment eq 'out' ? $rules : '';
            for my $before (@before) {
                $dbh->do( q{UPDATE items SET location = ?, permanent_location = ? WHERE itemnumber = ?},
                    {}, @$before, $number );
                if ( $moment eq 'in' ) {
                    AddReturn( $code, $code );
                } else {
                    AddIssue( $patron, $code, dt_from_string('2030-01-02 23:59:00') );
                    $dbh->do( q{DELETE FROM issues WHERE itemnumber = ?}, {}, $number );
                }
                my @after = $dbh->selectrow_array(
                    q{SELECT location, permanent_location FROM items WHERE itemnumber = ?}, {}, $number );
                ( my $written = $rules || 'none' ) =~ s/\n/;/g;
                say join "\t", $moment, $written, $shown->(@$before), $shown->(@after);
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items statistics action_logs message_queue accountlines);
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(issue_id), 0) FROM old_issues") );
die $failure if $failure;
