#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha answers to the renewal of a loan with one reason against it, or two,
# asked plainly, with the override of the limits (`override_limit`), and with the override
# of the debt, for the renewal rows of the block matrix
# (docs/specs/circulation/desk-exceptions.md, item 44), in
# `crates/elzevir-domain/tests/data/koha-renewal-overrides-oracle.tsv`.
#
# The plain question and the first override go to `C4::Circulation::CanBookBeRenewed`, as
# `circ/renew.pl` and `svc/renew` send them. The override of the debt is asked of Koha's own
# `POST /api/v1/checkouts/{id}/renewal` with `x-koha-override: debt_limit`, under
# `AllowFineOverrideRenewing` off and on; it follows the same steps as those two pages.
#
# Preferences are given to this process only, through `OVERRIDE_SYSPREF_`, so none is
# written. The fictional rows are inserted inside one transaction that is undone at the
# end, and the next ids are put back. It prints one tab-separated line per case: the
# reasons, what was asked, and Koha's answer. No patron data. Run it on the disposable
# oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( AddIssue CanBookBeRenewed );
use C4::Reserves    qw( AddReserve );
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use Koha::Patron::Debarments qw( AddDebarment );
use MARC::Record;
use Test::Mojo;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                   = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}             = 0;
local $ENV{OVERRIDE_SYSPREF_RESTBasicAuth}                  = 1;
local $ENV{OVERRIDE_SYSPREF_HoldsLog}                       = 0;
local $ENV{OVERRIDE_SYSPREF_RenewalLog}                     = 0;
local $ENV{OVERRIDE_SYSPREF_RenewalSendNotice}              = 0;
local $ENV{OVERRIDE_SYSPREF_emailLibrarianWhenHoldIsPlaced} = 0;
local $ENV{OVERRIDE_SYSPREF_FineNoRenewals}                 = 5;
local $ENV{OVERRIDE_SYSPREF_OverduesBlockRenewing}          = 'block';
local $ENV{OVERRIDE_SYSPREF_RestrictionBlockRenewing}       = 1;
local $ENV{OVERRIDE_SYSPREF_AllowRenewalIfOtherItemsAvailable} = 0;

my $code   = 'FICTRNOV';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my $out    = '';

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $new = sub {
        my ( $card, $flags ) = @_;
        return Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $card,
                userid       => $card, dateexpiry => '2099-12-31', flags => $flags,
            }
        )->store;
    };
    my $staff  = $new->( 'FICTSTAFF', 1 );
    my $secret = 'Senha-ficticia-1';
    $staff->set_password( { password => $secret, skip_validation => 1 } );
    my $patron  = $new->( 'FICTREADER', 0 );
    my $waiting = $new->( 'FICTWAITS',  0 );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store;
    my $rules = sub {
        Koha::CirculationRules->set_rules(
            { branchcode => $code, categorycode => $code, itemtype => undef, rules => {@_} } );
    };
    my $now = dt_from_string;
    $rules->(
        issuelength     => 14, maxissueqty => 5, lengthunit => 'days', renewalsallowed => 5, renewalperiod => 14,
        norenewalbefore => undef, auto_renew => 0, reservesallowed => 5, holds_per_record => 5, onshelfholds => 1,
    );
    AddIssue( $patron, $code, $now->clone->add( days => 10 ) );
    my $loan = Koha::Checkouts->find( { itemnumber => $item->itemnumber } );
    my $t    = Test::Mojo->new('Koha::REST::V1');
    my %against = (
        count      => sub { $rules->( renewalsallowed => 0 ) },
        early      => sub { $rules->( norenewalbefore => 2 ) },
        restricted => sub { AddDebarment( { borrowernumber => $patron->borrowernumber, type => 'MANUAL' } ) },
        overdue    => sub {
            $dbh->do( q{UPDATE issues SET date_due = ? WHERE issue_id = ?}, {},
                $now->clone->subtract( days => 3 )->strftime('%F %T'), $loan->issue_id );
        },
        debt => sub { $patron->account->add_debit( { amount => 50, interface => 'intranet', type => 'MANUAL' } ) },
        hold => sub {
            AddReserve(
                {
                    branchcode   => $code, borrowernumber => $waiting->borrowernumber,
                    biblionumber => $biblionumber, itemnumber => $item->itemnumber, priority => 1,
                }
            );
        },
    );
    for my $case (
        'none',           'count',      'early',      'restricted', 'overdue', 'debt', 'hold',
        'count+debt',     'count+hold', 'early+hold', 'debt+hold',  'debt+early', 'overdue+debt'
        )
    {
        $schema->storage->svp_begin('one');
        $against{$_}->() for grep { $_ ne 'none' } split /\+/, $case;
        my $asked = Koha::Checkouts->find( $loan->issue_id );
        my $who   = Koha::Patrons->find( $patron->borrowernumber );
        for my $override ( 0, 1 ) {
            my ( $ok, $error ) = CanBookBeRenewed( $who, $asked, $override );
            $out .= join( "\t", $case, $override ? 'limit' : 'plain', $ok ? 'renews' : $error ) . "\n";
        }
        for my $allowed ( 0, 1 ) {
            $schema->storage->svp_begin('two');
            local $ENV{OVERRIDE_SYSPREF_AllowFineOverrideRenewing} = $allowed;
            my $tx = $t->ua->build_tx( POST => "//FICTSTAFF:$secret@"
                    . '/api/v1/checkouts/'
                    . $loan->issue_id
                    . '/renewal' => { 'x-koha-override' => 'debt_limit' } );
            $tx = $t->ua->start($tx);
            my $why = ( $tx->res->json // {} )->{error} // '-';
            $why =~ s/^.*\((\w+)\)$/$1/;
            $out .= join( "\t",
                $case, $allowed ? 'debt' : 'debt not allowed',
                ( $tx->res->code // 0 ) == 201 ? 'renews' : $why )
                . "\n";
            $schema->storage->svp_rollback('two');
        }
        $schema->storage->svp_rollback('one');
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items statistics action_logs message_queue accountlines
    account_offsets circulation_rules borrower_debarments checkout_renewals);
# Koha archives holds and loans under the same ids, so the next one goes past those too.
$dbh->do( "ALTER TABLE reserves AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(reserve_id), 0) FROM old_reserves") );
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(issue_id), 0) FROM old_issues") );
die $failure if $failure;
say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/renewal_overrides.pl";
say "# against the renewal\tasked\tanswer";
print $out;
