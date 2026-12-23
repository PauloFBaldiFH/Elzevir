#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha answers a patron with an overdue loan at checkout
# (`C4::Circulation::CanBookBeIssued`, under each value of `OverduesBlockCirc`) and a
# suspended patron at renewal (`C4::Circulation::CanBookBeRenewed`, under each value of
# `RestrictionBlockRenewing`), for the patron rows of the block matrix
# (docs/specs/circulation/desk-exceptions.md, items 28 to 30; evolution roadmap item
# W2-28), in `crates/elzevir-domain/tests/data/koha-patron-blocks-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written. A fictional branch, patron category, Item type,
# patron, record and Items, one loan and one suspension are inserted inside one transaction
# that is undone at the end, and the next ids are put back. The script prints one
# tab-separated line per case: the preference, its value, whether the patron has an overdue
# loan, whether they are suspended, whether the staff override the limits, and the answer:
# `impossible`, `confirm` or `none` for a checkout, `renews` or Koha's reason for a
# renewal. No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( CanBookBeIssued CanBookBeRenewed );
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/patron_blocks.pl";
say "# preference\tvalue\toverdue\tsuspended\toverride\tanswer";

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
            rules        => { issuelength => 14, maxissueqty => 5, renewalsallowed => 3, renewalperiod => 14, lengthunit => 'days' },
        }
    );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my @items = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$_"
            }
        )->store
    } 1 .. 2;
    my ( $asked, $lent ) = @items;
    my $id     = $patron->borrowernumber;
    $dbh->do(
        q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
          VALUES (?, ?, ?, NOW(), NOW())}, {}, $id, $lent->itemnumber, $code
    );
    my $set = sub {
        my ( $overdue, $suspended ) = @_;
        $dbh->do(
            q{UPDATE issues SET date_due = ? WHERE borrowernumber = ?}, {},
            dt_from_string->add( days => $overdue ? -5 : 5 )->strftime('%F 23:59:00'), $id
        );
        $dbh->do( q{UPDATE borrowers SET debarred = ? WHERE borrowernumber = ?}, {}, $suspended ? '9999-12-31' : undef, $id );
        return Koha::Patrons->find($id);
    };
    for my $value (qw( noblock confirmation block )) {
        local $ENV{OVERRIDE_SYSPREF_OverduesBlockCirc} = $value;
        for my $suspended ( 0, 1 ) {
            for my $overdue ( 0, 1 ) {
                my ( $impossible, $confirm ) =
                    CanBookBeIssued( $set->( $overdue, $suspended ), $asked->barcode );
                my $key    = 'USERBLOCKEDOVERDUE';
                my $answer = exists $impossible->{$key} ? 'impossible' : exists $confirm->{$key} ? 'confirm' : 'none';
                say join "\t", 'OverduesBlockCirc', $value, $overdue, $suspended, 0, $answer;
            }
        }
    }
    for my $value ( 0, 1 ) {
        local $ENV{OVERRIDE_SYSPREF_RestrictionBlockRenewing} = $value;
        for my $suspended ( 0, 1 ) {
            for my $override ( 0, 1 ) {
                my $renewing = $set->( 0, $suspended );
                my $loan     = Koha::Checkouts->search( { itemnumber => $lent->itemnumber } )->next;
                my ( $ok, $reason ) = CanBookBeRenewed( $renewing, $loan, $override );
                say join "\t", 'RestrictionBlockRenewing', $value, 0, $suspended, $override,
                    $ok ? 'renews' : $reason;
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules statistics action_logs);
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(issue_id), 0) FROM old_issues") );
die $failure if $failure;
