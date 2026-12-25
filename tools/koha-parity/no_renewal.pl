#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records whether the loan of an Item is renewed under `ItemsDeniedRenewal`
# (docs/specs/circulation/renewal.md, item 9b; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-no-renewal-oracle.tsv`.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# item type, rule, patron, record, Item and loan are inserted inside one transaction that
# is undone at the end, and the next ids are put back. The script prints one tab-separated
# line per case: the preference, the Item's location, collection, item type, lost, damaged,
# withdrawn and "not for loan" ("-" is none; `A` and `B` are fictional), whether the loan
# is on-site, and the answer to a renewal without and with the limit override. No patron
# data. Run it on the disposable oracle only, feeding it to `koha-shell library` on its
# standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue CanBookBeRenewed );
use C4::Context;
use Koha::Checkouts;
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

my @rules = (
    '', 'location: [A]', 'location: [NULL]', 'location: [A,null]', 'location: [Null]', "location: [A, '~']", "location:\n  -", "ccode: [B]", 'ccode: [~]', "itype: [$code]",
    'itype: [B]', 'itemlost: [1]', 'damaged: [1]', 'withdrawn: [1]', 'notforloan: [-1]', "ccode: [B]\ndamaged: [1]",
    "location:\n  - A\n  - B", "location: ['A']", 'nosuchcolumn: [A]',
);
my @columns = qw( location ccode itemlost damaged withdrawn notforloan );
my @items   = (
    [ undef, undef, 0, 0, 0, 0 ],  [ 'A', undef, 0, 0, 0, 0 ], [ 'B', 'B', 0, 0, 0, 0 ], [ 'A', 'B', 0, 1, 0, 0 ],
    [ undef, 'A', 1, 0, 0, -1 ], [ 'B', 'A', 0, 2, 1, 1 ],
);

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/no_renewal.pl";
say "# rules\tlocation\tcollection\titem type\tlost\tdamaged\twithdrawn\tnot for loan\ton-site\trenewal\twith override";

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
        {
            branchcode => $code, categorycode => $code, itemtype => $code,
            rules => { renewalsallowed => 5, issuelength => 14, renewalperiod => 7, lengthunit => 'days', norenewalbefore => '' },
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
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store->itemnumber;
    AddIssue( $patron, $code, dt_from_string->add( days => 5 ) );
    my $answer = sub {
        my ($override) = @_;
        my ( $can, $why ) = CanBookBeRenewed( $patron, Koha::Checkouts->find( { itemnumber => $number } ), $override );
        return $can ? 'yes' : $why;
    };
    for my $onsite ( 0, 1 ) {
        $dbh->do( q{UPDATE issues SET onsite_checkout = ? WHERE itemnumber = ?}, {}, $onsite, $number );
        for my $rules ( $onsite ? ( '', 'location: [NULL]' ) : @rules ) {
            local $ENV{OVERRIDE_SYSPREF_ItemsDeniedRenewal} = $rules;
            for my $item ( $onsite ? $items[0] : @items ) {
                $dbh->do( 'UPDATE items SET ' . join( ', ', map { "$_ = ?" } @columns ) . ' WHERE itemnumber = ?',
                    {}, @$item, $number );
                my ( $location, $ccode, @statuses ) = map { $_ // '-' } @$item;
                ( my $written = $rules || 'none' ) =~ s/\n/;/g;
                $written =~ s/$code/T/;
                say join "\t", $written, $location, $ccode, 'T', @statuses, $onsite, $answer->(0), $answer->(1);
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items statistics action_logs message_queue accountlines circulation_rules);
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(issue_id), 0) FROM old_issues") );
die $failure if $failure;
