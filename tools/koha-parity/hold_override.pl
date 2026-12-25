#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which holds the staff place against the rules under `AllowHoldPolicyOverride`
# (docs/specs/circulation/desk-exceptions.md, item 27; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-hold-override-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so none is written. The holds are asked of Koha's own API inside this process
# (`POST /api/v1/holds`), which uses the same database handle: a fictional branch, patron
# category, item type, rule, two patrons, record, Item and holds are inserted inside one
# transaction that is undone at the end, and the next ids are put back. The script prints
# one tab-separated line per case: why the rules refuse, the preference, whether the staff
# asked to go past the rules, the status of the answer, and its reason. No patron data. Run
# it on the disposable oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Reserves qw( AddReserve CanItemBeReserved );
use Koha::CirculationRules;
use Koha::Database;
use Koha::Holds;
use Koha::Item;
use Koha::Patron;
use Koha::Patron::Debarments qw( AddDebarment );
use MARC::Record;
use Test::Mojo;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}       = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue} = 0;
local $ENV{OVERRIDE_SYSPREF_RESTBasicAuth}      = 1;
local $ENV{OVERRIDE_SYSPREF_HoldsLog}           = 0;
local $ENV{OVERRIDE_SYSPREF_emailLibrarianWhenHoldIsPlaced} = 0;

my $code   = 'FICTBLCK';
my $other  = 'FICTOTHR';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my $out    = '';

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)}, {}, $code );
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Outra Ficticia', 0)}, {}, $other );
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
    my $patron = $new->( 'FICTREADER', 0 );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store;
    my $t     = Test::Mojo->new('Koha::REST::V1');
    my $rules = sub {
        Koha::CirculationRules->set_rules(
            { branchcode => $code, categorycode => $code, itemtype => $code, rules => {@_} } );
    };
    my %cases = (
        '0 none'              => sub { },
        '1 no holds'          => sub { $rules->( reservesallowed => 0 ) },
        '2 not for loan'      => sub { $dbh->do( q{UPDATE items SET notforloan = 1 WHERE itemnumber = ?}, {}, $item->itemnumber ) },
        '3 expired'           => sub {
            $dbh->do( q{UPDATE borrowers SET dateexpiry = '2020-01-31' WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
        },
        '4 restricted'        => sub { AddDebarment( { borrowernumber => $patron->borrowernumber, type => 'MANUAL' } ) },
        '5 debt'              => sub { $patron->account->add_debit( { amount => 50, interface => 'intranet', type => 'MANUAL' } ) },
        '6 pickup'            => sub { },
        '7 already on hold'   => sub {
            AddReserve(
                {
                    branchcode => $code, borrowernumber => $patron->borrowernumber,
                    biblionumber => $biblionumber, itemnumber => $item->itemnumber, priority => 1,
                }
            );
        },
    );
    for my $case ( sort keys %cases ) {
        for my $allowed ( 0, 1 ) {
            for my $asked ( 0, 1 ) {
                $schema->storage->svp_begin('one');
                local $ENV{OVERRIDE_SYSPREF_AllowHoldPolicyOverride} = $allowed;
                local $ENV{OVERRIDE_SYSPREF_maxoutstanding}          = 5;
                local $ENV{OVERRIDE_SYSPREF_BlockExpiredPatronOpacActions} = 'hold';
                $rules->( reservesallowed => 5, holds_per_record => 5, onshelfholds => 1, holds_per_day => undef );
                $cases{$case}->();
                my $tx = $t->ua->build_tx(
                    POST => "//FICTSTAFF:$secret@" . '/api/v1/holds' => { $asked ? ( 'x-koha-override' => 'any' ) : () } =>
                        json => {
                        patron_id => $patron->borrowernumber, biblio_id => $biblionumber, item_id => $item->itemnumber,
                        pickup_library_id => $case =~ /pickup/ ? $other : $code,
                        }
                );
                $tx = $t->ua->start($tx);
                my $answer = $tx->res->json // {};
                ( my $name = $case ) =~ s/^\d //;
                my $why = $answer->{error} // '-';
                $why =~ s/^.*Reason: //;
                $out .= join( "\t", $name, $allowed, $asked, $tx->res->code // 'none', $why ) . "\n";
                $schema->storage->svp_rollback('one');
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items statistics action_logs message_queue accountlines
    circulation_rules borrower_debarments);
# Koha archives holds under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE reserves AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(reserve_id), 0) FROM old_reserves") );
die $failure if $failure;
say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/hold_override.pl";
say "# rule against it\tAllowHoldPolicyOverride\tasked to override\tstatus\treason";
print $out;
