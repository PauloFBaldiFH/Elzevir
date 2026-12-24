#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's `C4::Circulation::CanBookBeIssued` answers when the patron already has
# another copy of the title, under each value of `AllowMultipleIssuesOnABiblio`, with a
# record that has a subscription and one that has not, for the block matrix row of a title
# already on loan (docs/specs/circulation/desk-exceptions.md, items 33 and 34; evolution
# roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-several-copies-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# Item type, patron, record, two Items and a subscription, and the loans, are inserted
# inside one transaction that is undone at the end, and the next ids are put back. The
# script prints one tab-separated line per case: the value, whether the record has a
# subscription, whether the patron has the other copy, whether they have this one, and the
# reasons Koha refuses and asks about. No patron data. Run it on the disposable oracle only,
# feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( CanBookBeIssued );
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}       = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue} = 0;

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/several_copies.pl";
say "# value\tsubscribed\tother copy on loan\tthis copy on loan\timpossible\tconfirm";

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
    my ( $item, $copy ) = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$_"
            }
        )->store->itemnumber
    } 1, 2;
    for my $value ( 1, 0 ) {
        local $ENV{OVERRIDE_SYSPREF_AllowMultipleIssuesOnABiblio} = $value;
        for my $subscribed ( 0, 1 ) {
            $dbh->do( q{DELETE FROM subscription WHERE biblionumber = ?},     {}, $biblionumber );
            $dbh->do( q{INSERT INTO subscription (biblionumber) VALUES (?)}, {}, $biblionumber ) if $subscribed;
            for my $case ( [ 0, 0 ], [ 1, 0 ], [ 0, 1 ], [ 1, 1 ] ) {
                my ( $other_out, $this_out ) = @$case;
                $dbh->do( q{DELETE FROM issues WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
                $dbh->do(
                    q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
                      VALUES (?, ?, ?, NOW(), ?)}, {}, $patron->borrowernumber, $_, $code,
                    dt_from_string->add( days => 5 )->strftime('%F 23:59:00')
                ) for ( ($copy) x $other_out, ($item) x $this_out );
                my ( $impossible, $confirm ) = CanBookBeIssued( $patron->get_from_storage, "${code}1" );
                my $keys = sub { join( ',', sort grep { $_[0]->{$_} } keys %{ $_[0] || {} } ) || 'none' };
                say join "\t", $value, $subscribed, $other_out, $this_out, $keys->($impossible), $keys->($confirm);
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules statistics action_logs
    subscription);
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(issue_id), 0) FROM old_issues") );
die $failure if $failure;
