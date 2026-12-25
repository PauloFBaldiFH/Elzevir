#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's `C4::Circulation::CanBookBeIssued` answers to a checkout, on-site or
# not, of a patron with one other loan of each kind at most, whose limits are one loan and
# one on-site loan, under each value of `ConsiderOnSiteCheckoutsAsNormalCheckouts` and of
# `SwitchOnSiteCheckouts`, for the choices about on-site loans
# (docs/specs/circulation/checkout.md, items 4 and 23; evolution roadmap item W2-29), in
# `crates/elzevir-domain/tests/data/koha-on-site-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# Item type, patron, record and three Items, and the loans, are inserted inside one
# transaction that is undone at the end, and the next ids are put back. The script prints
# one tab-separated line per case: whether on-site loans count as normal, whether they are
# switched, whether the patron has another loan, another on-site loan and this Item on
# site, whether the checkout is on-site, the reasons Koha refuses and asks about, the limit
# passed and the messages. No patron data. Run it on the disposable oracle only, feeding it
# to `koha-shell library` on its standard input.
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

local $ENV{OVERRIDE_SYSPREF_SearchEngine}         = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}   = 0;
local $ENV{OVERRIDE_SYSPREF_AllowTooManyOverride} = 0;
local $ENV{OVERRIDE_SYSPREF_OnSiteCheckouts}      = 1;

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/on_site.pl";
say "# counts as normal\tswitches\tother loan\tother on-site loan\tthis one on site\ton-site checkout"
    . "\timpossible\tconfirm\tlimit passed\tmessages";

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
            rules        => {
                issuelength => 14, maxissueqty => 1, maxonsiteissueqty => 1, lengthunit => 'days',
                renewalsallowed => 5, renewalperiod => 14,
            },
        }
    );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    my @items = map {
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$_"
            }
        )->store->itemnumber
    } 1 .. 3;
    my $lend = sub {
        my ( $item, $on_site ) = @_;
        $dbh->do(
            q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due, onsite_checkout)
              VALUES (?, ?, ?, NOW(), ?, ?)}, {}, $patron->borrowernumber, $item, $code,
            dt_from_string->add( days => 5 )->strftime('%F 23:59:00'), $on_site
        );
    };
    for my $case ( 0 .. 63 ) {
        my ( $normal, $switch, $loan, $on_site_loan, $this, $on_site ) = map { ( $case >> $_ ) & 1 } reverse 0 .. 5;
        local $ENV{OVERRIDE_SYSPREF_ConsiderOnSiteCheckoutsAsNormalCheckouts} = $normal;
        local $ENV{OVERRIDE_SYSPREF_SwitchOnSiteCheckouts}                    = $switch;
        $dbh->do( q{DELETE FROM issues WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
        $lend->( $items[0], 1 ) if $this;
        $lend->( $items[1], 0 ) if $loan;
        $lend->( $items[2], 1 ) if $on_site_loan;
        my ( $impossible, $confirm, $alerts, $messages ) =
            CanBookBeIssued( $patron->get_from_storage, "${code}1", undef, undef, undef, { onsite_checkout => $on_site } );
        my $keys = sub {
            my ($found) = @_;
            join( ',', sort grep { /^[A-Z_]+$/ && $found->{$_} } keys %{ $found || {} } ) || 'none';
        };
        say join "\t", $normal, $switch, $loan, $on_site_loan, $this, $on_site,
            $keys->($impossible), $keys->($confirm), $impossible->{TOO_MANY} || 'none', $keys->($messages);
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
