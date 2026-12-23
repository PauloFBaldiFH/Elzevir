#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha's `C4::Circulation::CanBookBeIssued` answers the loan limit, an Item not
# for loan and a lost Item, under each value of `AllowTooManyOverride`,
# `AllowNotForLoanOverride` and `IssueLostItem`, for the checkout rows of the block matrix
# (docs/specs/circulation/desk-exceptions.md, items 21 to 24; evolution roadmap item
# W2-28), in `crates/elzevir-domain/tests/data/koha-checkout-blocks-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written. A fictional branch, patron category, Item type,
# patron, record and Items, and one loan when the limit is reached, are inserted inside one
# transaction that is undone at the end, and the next ids are put back. The script prints
# one tab-separated line per case: the key, the preference's value, whether the Item or the
# patron is in the situation, and where the key lands (`impossible`, `confirm`, `alert` or
# `none`). No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell library` on its standard input.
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

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/checkout_blocks.pl";
say "# key\tpreference\tsituation\tanswer";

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
            rules        => { issuelength => 14, maxissueqty => 1, lengthunit => 'days' },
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
    my $status = sub {
        my ( $column, $value ) = @_;
        $dbh->do( "UPDATE items SET $column = ? WHERE itemnumber = ?", {}, $value, $asked->itemnumber );
    };
    my $answer = sub {
        my ($keys) = @_;
        my ( $impossible, $confirm, $alerts ) = CanBookBeIssued( $patron, $asked->barcode );
        for my $key (@$keys) {
            return 'impossible' if exists $impossible->{$key};
            return 'confirm'    if exists $confirm->{$key};
            return 'alert'      if exists $alerts->{$key};
        }
        return 'none';
    };
    for my $reached ( 0, 1 ) {
        $dbh->do(
            q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
              VALUES (?, ?, ?, NOW(), ?)}, {}, $patron->borrowernumber, $lent->itemnumber, $code,
            dt_from_string->add( days => 5 )->strftime('%F 23:59:00')
        ) if $reached;
        for my $value ( 0, 1 ) {
            local $ENV{OVERRIDE_SYSPREF_AllowTooManyOverride} = $value;
            say join "\t", 'TOO_MANY', $value, $reached, $answer->( ['TOO_MANY'] );
        }
    }
    $dbh->do( q{DELETE FROM issues WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
    for my $not ( 0, 1 ) {
        $status->( 'notforloan', $not );
        for my $value ( 0, 1 ) {
            local $ENV{OVERRIDE_SYSPREF_AllowNotForLoanOverride} = $value;
            say join "\t", 'NOT_FOR_LOAN', $value, $not, $answer->( [ 'NOT_FOR_LOAN', 'NOT_FOR_LOAN_FORCING' ] );
        }
    }
    $status->( 'notforloan', 0 );
    for my $lost ( 0, 1 ) {
        $status->( 'itemlost', $lost );
        for my $value (qw( confirm alert nothing )) {
            local $ENV{OVERRIDE_SYSPREF_IssueLostItem} = $value;
            say join "\t", 'ITEM_LOST', $value, $lost, $answer->( ['ITEM_LOST'] );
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
