#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the "not for loan" status an Item has after it is checked in or lent, under
# `UpdateNotForLoanStatusOnCheckin` and `UpdateNotForLoanStatusOnCheckout`
# (docs/specs/circulation/lost-items.md, item 2a; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-desk-status-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# two Item types, a patron, a record and two Items are inserted inside one transaction that
# is undone at the end, and the next ids are put back. The script prints one tab-separated
# line per case: the moment, the rules, the Item's type ("1" or "2"), the status before and
# after, and what `AddReturn` tells the desk ("-" is nothing). No patron data. Run it on the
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

my @codes  = ( 'FICTBLCK', 'FICTBLC2' );
my $code   = $codes[0];
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

# The rules of each case, as the preference is written, and as the recording names them.
my @in = (
    [ 'none',             '' ],
    [ 'all:-1>0',         "_ALL_:\n  -1: 0\n" ],
    [ 'all:-1>0,1>2',     "_ALL_:\n  -1: 0\n  1: 2\n" ],
    [ 'all:0>3',          "_ALL_:\n  0: 3\n" ],
    [ 'all:1>msg',        "_ALL_:\n  1: ONLYMESSAGE\n" ],
    [ 'all:-1>0;1:2>0',   "_ALL_:\n  -1: 0\n$codes[0]:\n  2: 0\n" ],
    [ '1:-1>0',           "$codes[0]:\n  -1: 0\n" ],
);
my @out = ( [ 'none', '' ], [ 'all:-1>0', "-1: 0\n" ], [ 'all:-1>0,0>3', "-1: 0\n0: 3\n" ] );

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/desk_status.pl";
say "# moment\trules\titem type\tbefore\tafter\ttold";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $_ ) for @codes;
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my @numbers = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $_,
                barcode      => $_,
            }
        )->store->itemnumber
    } @codes;
    my $set = sub {
        my ( $number, $status ) = @_;
        $dbh->do( q{UPDATE items SET notforloan = ? WHERE itemnumber = ?}, {}, $status, $number );
    };
    my $after = sub { $dbh->selectrow_array( q{SELECT notforloan FROM items WHERE itemnumber = ?}, {}, shift ) };
    for my $case (@in) {
        for my $which ( 0, 1 ) {
            for my $status ( -1, 0, 1, 2 ) {
                local $ENV{OVERRIDE_SYSPREF_UpdateNotForLoanStatusOnCheckin} = $case->[1];
                $set->( $numbers[$which], $status );
                my ( undef, $messages ) = AddReturn( $codes[$which], $code );
                my $told = $messages->{NotForLoanStatusUpdated};
                say join "\t", 'in', $case->[0], $which + 1, $status, $after->( $numbers[$which] ),
                    $told ? "$told->{from}>" . ( $told->{to} eq 'ONLYMESSAGE' ? 'msg' : $told->{to} ) : '-';
            }
        }
    }
    for my $case (@out) {
        for my $status ( -1, 0, 2 ) {
            local $ENV{OVERRIDE_SYSPREF_UpdateNotForLoanStatusOnCheckout} = $case->[1];
            $set->( $numbers[0], $status );
            AddIssue( $patron, $codes[0], dt_from_string('2030-01-02 23:59:00') );
            say join "\t", 'out', $case->[0], 1, $status, $after->( $numbers[0] ), '-';
            $dbh->do( q{DELETE FROM issues WHERE itemnumber = ?}, {}, $numbers[0] );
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
