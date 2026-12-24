#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records whether Koha's `Koha::Item::store` withdraws an Item on loan or in transit under
# each value of `PreventWithdrawingItemsStatus` (docs/specs/circulation/lost-items.md, item 6;
# evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-withdrawal-blocks-oracle.tsv`.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable,
# so none is written. Two fictional branches, a patron category, an Item type, a patron, a
# record, an Item, its loan and its transfer are inserted inside one transaction that is
# undone at the end, and the next ids are put back. No patron data. Run it on the disposable
# oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use Koha::Cache::Memory::Lite;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use MARC::Record;
use Scalar::Util qw( blessed );

local $ENV{OVERRIDE_SYSPREF_SearchEngine}       = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue} = 0;
local $ENV{OVERRIDE_SYSPREF_CataloguingLog}     = 0;

my $code   = 'FICTAWAY';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha "
    . C4::Context->preference('Version')
    . " on the oracle: tools/koha-parity/withdrawal_blocks.pl";
say "# preference\ton loan\ttransfer\tfrom\tto\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ )
        for $code, "${code}2";
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $borrower =
        Koha::Patron->new( { categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code } )
        ->store->borrowernumber;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        {
            biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
            barcode      => $code
        }
    )->store->itemnumber;

    # The transfer: none, asked for and not sent, on its way, or arrived.
    my %sent = ( none => undef, asked => [ undef, undef ], sent => [ 1, undef ], arrived => [ 1, 1 ] );
    for my $preference ( '', 'checkedout', 'intransit', 'intransit,checkedout' ) {
        local $ENV{OVERRIDE_SYSPREF_PreventWithdrawingItemsStatus} = $preference;
        for my $lent ( 0, 1 ) {
            for my $transfer (qw( none asked sent arrived )) {
                for my $change ( [ 0, 1 ], [ 1, 2 ], [ 1, 0 ] ) {
                    my ( $from, $to ) = @$change;
                    $dbh->do( q{DELETE FROM issues WHERE itemnumber = ?},          {}, $item );
                    $dbh->do( q{DELETE FROM branchtransfers WHERE itemnumber = ?}, {}, $item );
                    if ($lent) {
                        $dbh->do(
                            q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
                              VALUES (?, ?, ?, NOW(), ?)}, {}, $borrower, $item, $code,
                            dt_from_string->add( days => 5 )->strftime('%F 23:59:00')
                        );
                    }
                    if ( my $moments = $sent{$transfer} ) {
                        $dbh->do(
                            q{INSERT INTO branchtransfers
                                  (itemnumber, daterequested, datesent, datearrived, frombranch, tobranch, reason)
                              VALUES (?, NOW(), IF(?, NOW(), NULL), IF(?, NOW(), NULL), ?, ?, 'Manual')}, {},
                            $item, @$moments, $code, "${code}2"
                        );
                    }
                    $dbh->do(
                        q{UPDATE items SET withdrawn = ?, onloan = IF(?, CURDATE(), NULL) WHERE itemnumber = ?},
                        {}, $from, $lent, $item
                    );
                    Koha::Cache::Memory::Lite->flush;
                    my $answer = 'ok';
                    eval { Koha::Items->find($item)->withdrawn($to)->store( { skip_record_index => 1 } ); 1 } or do {
                        my $error = $@;
                        die $error unless blessed $error && $error->isa('Koha::Exceptions::Item::Transfer');
                        $answer = $error->error;
                    };
                    my $now = $dbh->selectrow_array( q{SELECT withdrawn FROM items WHERE itemnumber = ?}, {}, $item );
                    die "withdrawn is $now after $answer" if $now != ( $answer eq 'ok' ? $to : $from );
                    say join "\t", $preference || '-', $lent, $transfer, $from, $to, $answer;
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
    for qw(borrowers biblio biblioitems biblio_metadata items branchtransfers action_logs);
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( 'ALTER TABLE issues AUTO_INCREMENT = '
        . $dbh->selectrow_array('SELECT 1 + GREATEST((SELECT COALESCE(MAX(issue_id), 0) FROM old_issues),
                                                     (SELECT COALESCE(MAX(issue_id), 0) FROM issues))') );
die $failure if $failure;
