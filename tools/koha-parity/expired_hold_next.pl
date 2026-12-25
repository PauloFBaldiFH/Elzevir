#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what the run that cancels expired holds does with the Item of a waiting one, under
# `ExpireReservesAutoFill` (docs/specs/circulation/holds.md, item 18b; evolution roadmap item
# W2-28), in `crates/elzevir-store/tests/data/koha-expired-hold-next-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so no preference is written; the search engine and the holds queue are given too,
# so no job is queued outside the transaction. Two fictional branches, a patron category, an
# item type, two patrons, a record and two Items are inserted inside one transaction that is
# undone at the end, and the next ids are put back. The run is not called whole, for it would
# read every hold of the instance: each fictional hold past its day is cancelled as
# `C4::Reserves::CancelExpiredReserves` does, in the order of its search. No message is sent:
# they are rows of the same transaction. The script prints one tab-separated line per case:
# the preference, the next hold in the queue, the Item, then the state of that hold (`-` in
# the queue, `W` waiting, `T` in transit, `gone` cancelled), whether it has the Item, whether
# its last day to pick up is counted, where the Item is sent, and how many messages were
# queued for its patron and for the staff. No patron data. Run it on the disposable oracle
# only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use Koha::Database;
use Koha::Holds;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                 = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}           = 0;
local $ENV{OVERRIDE_SYSPREF_ExpireReservesMaxPickUpDelay} = 1;
local $ENV{OVERRIDE_SYSPREF_ExpireReservesAutoFillEmail}  = 'staff@example.org';

my @codes  = ( 'FICTBLCK', 'FICTBLC2' );
my $code   = $codes[0];
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/expired_hold_next.pl";
say "# passes on\tnext hold\tItem\tstate\thas the Item\tlast day\tsent to\tto the patron\tto the staff";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ ) for @codes;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    $dbh->do(
        q{INSERT INTO circulation_rules (branchcode, categorycode, itemtype, rule_name, rule_value)
          VALUES (?, NULL, ?, 'holdallowed', 'from_any_library')}, {}, $code, $code
    );
    my @patrons = map {
        Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code$_",
                dateexpiry   => '2099-12-31',
            }
        )->store->borrowernumber
    } ( 1, 2 );
    my $next = $patrons[1];
    $dbh->do(
        q{INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, wants_digest)
          SELECT ?, message_attribute_id, 0 FROM message_attributes WHERE message_name = 'Hold_Filled'}, {}, $next
    );
    $dbh->do(
        q{INSERT INTO borrower_message_transport_preferences (borrower_message_preference_id, message_transport_type)
          SELECT borrower_message_preference_id, 'email' FROM borrower_message_preferences WHERE borrowernumber = ?},
        {}, $next
    );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my @items = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$_"
            }
        )->store->itemnumber
    } ( 1, 2 );
    my @days = $dbh->selectrow_array(
        q{SELECT CURDATE() - INTERVAL 1 DAY, CURDATE() + INTERVAL 5 DAY, CURDATE()}
    );
    my $place = sub {
        my (%hold) = ( priority => 1, suspend => 0, branchcode => $code, reservedate => $days[2], @_ );
        $dbh->do(
            sprintf(
                'INSERT INTO reserves (biblionumber, %s) VALUES (?, %s)',
                join( ', ', sort keys %hold ),
                join( ', ', map { '?' } keys %hold )
            ),
            {}, $biblionumber,
            map { $hold{$_} } sort keys %hold
        );
    };
    my @next = (
        [ 'none' ],
        [ 'here' ],
        [ 'elsewhere', branchcode => $codes[1] ],
        [ 'suspended', suspend => 1 ],
        [ 'starts later', reservedate => $days[1] ],
        [ 'this Item', itemnumber => $items[0], item_level_hold => 1 ],
        [ 'another Item', itemnumber => $items[1], item_level_hold => 1 ],
        [ 'expires too', patron_expiration_date => $days[0] ],
    );
    my %state = (
        'on the shelf' => [],
        'lost'         => [ itemlost => 1 ],
        'withdrawn'    => [ withdrawn => 1 ],
        'damaged'      => [ damaged => 1 ],
        'not for loan' => [ notforloan => 1 ],
        'on order'     => [ notforloan => -1 ],
    );
    for my $passes ( 0, 1 ) {
        for my $next_hold (@next) {
            for my $item ( sort keys %state ) {
                next if $item ne 'on the shelf' && $next_hold->[0] ne 'here';
                $schema->storage->svp_begin('oracle');
                local $ENV{OVERRIDE_SYSPREF_ExpireReservesAutoFill} = $passes;
                C4::Context->interface('commandline');
                C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
                my ( $column, $value ) = @{ $state{$item} };
                $dbh->do( "UPDATE items SET $column = ? WHERE itemnumber = ?", {}, $value, $items[0] ) if $column;
                $place->(
                    borrowernumber => $patrons[0], priority => 0, found => 'W', itemnumber => $items[0],
                    waitingdate    => $days[0], expirationdate => $days[0]
                );
                my ( $name, @hold ) = @$next_hold;
                $place->( borrowernumber => $next, @hold ) if $name ne 'none';
                my $expired = Koha::Holds->search(
                    {
                        biblionumber => $biblionumber,
                        -or          => [
                            { expirationdate         => { '<', $days[2] } },
                            { patron_expiration_date => { '<', $days[2] } },
                        ],
                    },
                    { order_by => 'reserve_id' }
                );
                while ( my $hold = $expired->next ) {
                    $hold->cancel( { autofill => C4::Context->preference('ExpireReservesAutoFill') } );
                }
                my ( $id, $found, $has, $last ) = $dbh->selectrow_array(
                    q{SELECT reserve_id, found, itemnumber, expirationdate FROM reserves WHERE borrowernumber = ?}, {},
                    $next
                );
                my ($sent) = $dbh->selectrow_array(
                    q{SELECT CONCAT(IF(frombranch = ?, 'from here', 'from elsewhere'), IF(tobranch = ?, ' to here', ' to elsewhere'))
                      FROM branchtransfers WHERE itemnumber = ? AND datearrived IS NULL AND datecancelled IS NULL},
                    {}, $code, $code, $items[0]
                );
                my ( $to_patron, $to_staff ) = map {
                    $dbh->selectrow_array(
                        "SELECT COUNT(*) FROM message_queue WHERE borrowernumber = ? AND letter_code $_ 'HOLD_CHANGED'",
                        {}, $next
                    )
                } ( '<>', '=' );
                say join "\t", $passes ? 'yes' : 'no', $name, $item, $id ? $found // '-' : 'gone',
                    $id && ( $has // 0 ) == $items[0] ? 'yes' : 'no', $last ? 'yes' : 'no', $sent // '-', $to_patron,
                    $to_staff;
                $schema->storage->svp_rollback('oracle');
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules action_logs
    branchtransfers message_queue borrower_message_preferences);
# Koha archives holds under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE reserves AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(reserve_id), 0) FROM old_reserves") );
die $failure if $failure;
