#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what a check-in at a self-service terminal does to the hold the Item answers, and
# what the check-in of the staff does after it, under `HoldsNeedProcessingSIP`
# (docs/specs/circulation/holds.md, item 14b; evolution roadmap item W2-28), in
# `crates/elzevir/tests/data/koha-terminal-hold-oracle.tsv`.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable,
# so no preference is written; the search engine and the holds queue are given too, so no job
# is queued outside the transaction. Two fictional branches, a patron category, an item type,
# a patron, a record and an Item are inserted inside one transaction that is undone at the
# end, and the next ids are put back. No message is sent: they are rows of the same
# transaction. The script prints one tab-separated line per case: the preference, whether the
# hold is picked up at the terminal's branch, the state of the hold after the terminal (`W`
# waiting, `T` in transit, `P` in processing) and the messages queued so far, then both after
# the staff read the Item in and confirm. No patron data. Run it on the disposable oracle
# only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddReturn );
use C4::Context;
use C4::Reserves qw( CheckReserves ModReserveAffect );
use Koha::Database;
use Koha::Holds;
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/terminal_hold.pl";
say "# waits for the staff\tpickup\tafter the terminal\tmessages\tafter the staff\tmessages";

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
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store->borrowernumber;
    # The patron asks to be told of a hold that is ready, one message for each and no digest.
    $dbh->do(
        q{INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, wants_digest)
          SELECT ?, message_attribute_id, 0 FROM message_attributes WHERE message_name = 'Hold_Filled'}, {}, $patron
    );
    $dbh->do(
        q{INSERT INTO borrower_message_transport_preferences (borrower_message_preference_id, message_transport_type)
          SELECT borrower_message_preference_id, 'email' FROM borrower_message_preferences WHERE borrowernumber = ?},
        {}, $patron
    );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $number = Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store->itemnumber;
    my $confirm = sub {
        my ( $found, $hold ) = CheckReserves( Koha::Items->find($number) );
        return unless $hold;
        my $away = $hold->{branchcode} ne $code;
        ModReserveAffect( $number, $patron, $away, $hold->{reserve_id} );
    };
    for my $waits ( 0, 1 ) {
        for my $pickup (@codes) {
            local $ENV{OVERRIDE_SYSPREF_HoldsNeedProcessingSIP} = $waits;
            $dbh->do( q{DELETE FROM reserves WHERE borrowernumber = ?},                 {}, $patron );
            $dbh->do( q{DELETE FROM branchtransfers WHERE itemnumber = ?},              {}, $number );
            $dbh->do( q{DELETE FROM message_queue WHERE borrowernumber = ?},            {}, $patron );
            $dbh->do(
                q{INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority, suspend)
                  VALUES (?, CURDATE(), ?, ?, 1, 0)}, {}, $patron, $biblionumber, $pickup
            );
            my $state = sub {
                my ($found) =
                    $dbh->selectrow_array( q{SELECT found FROM reserves WHERE borrowernumber = ?}, {}, $patron );
                my ($messages) =
                    $dbh->selectrow_array( q{SELECT COUNT(*) FROM message_queue WHERE borrowernumber = ?}, {}, $patron );
                return ( $found // '-', $messages );
            };
            my @shown;
            for my $where ( 'sip', 'intranet' ) {
                C4::Context->interface($where);
                C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
                AddReturn( $code, $code );
                $confirm->();
                push @shown, $state->();
            }
            say join "\t", $waits ? 'yes' : 'no', $pickup eq $code ? 'here' : 'elsewhere', @shown;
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
