#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha lends to a patron who checks out by themselves in the OPAC
# (`OpacTrustedCheckout`, `Koha::REST::V1::Checkouts`; evolution roadmap item H-02): whether it is
# off, the library and the due date of the loan for each `CircControl`, and the answer to each
# thing that stops or asks at the desk. HOME lends for 7 days and AWAY for 21; the patron is of
# HOME. The requests run inside this process, on no network port.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable, so
# none is written. Every row is inserted inside one transaction that is undone at the end, notices
# included, so the copy keeps none of them; only the next ids move on. The patrons are fictional
# and have no address, no index is updated and no background job is queued. Run it on the
# disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( AddIssue );
use C4::Context;
use C4::Reserves    qw( AddReserve ModReserveAffect );
use Koha::Cache::Memory::Lite;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use MARC::Record;
use Test::Mojo;
use Test::More;
Test::More->builder->$_( \my $quiet ) for qw( output failure_output todo_output );

my ( $home, $away ) = qw( FICTTRH FICTTRA );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    require Koha::BackgroundJob;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}
my %preference = (
    AllowItemsOnHoldCheckoutSCO  => 0,
    AllowTooManyOverride         => 1,
    AutoReturnCheckedOutItems    => 0,
    checkPrevCheckout            => 'hardno',
    CircControl                  => 'ItemHomeLibrary',
    EnhancedMessagingPreferences => 0,
    HomeOrHoldingBranch          => 'homebranch',
    OpacTrustedCheckout          => 1,
    RealTimeHoldsQueue           => 0,
    RESTBasicAuth                => 1,
    RESTPublicAPI                => 1,
    UseRecalls                   => 0,
    AllFinesNeedOverride         => 0,
    AllowFineOverride            => 1,
    noissuescharge               => 5,
    useDaysMode                  => 'Days',
    'item-level_itypes'          => 1,
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;
my $today = dt_from_string()->truncate( to => 'day' );
my $fresh = sub { Koha::Cache::Memory::Lite->get_instance->flush };
my $word  = 'Ficticia123!';
my $mojo  = Test::Mojo->new('Koha::REST::V1');

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/trusted_checkout.pl";
$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)}, {}, $_ )
        for $home, $away;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $home
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description, rentalcharge) VALUES (?, 'Ficticio', ?)}, {}, @$_ )
        for [ $home, 0 ], [ $away, 2 ];
    my $rule = sub {
        my %changed = @_;
        for ( [ $home, 7 ], [ $away, 21 ] ) {
            my ( $branch, $days ) = @$_;
            for my $type ( $home, $away ) {
                Koha::CirculationRules->set_rules(
                    {
                        branchcode => $branch, categorycode => $home, itemtype => $type,
                        rules      => {
                            issuelength => $days, lengthunit => 'days', renewalsallowed => 5, renewalperiod => $days,
                            reservesallowed => 99, holds_per_record => 99, %changed
                        }
                    }
                );
            }
            Koha::CirculationRules->set_rules(
                { branchcode => $branch, categorycode => $home, itemtype => undef, rules => { maxissueqty => 99, %changed } } )
                if exists $changed{maxissueqty};
        }
        $fresh->();
    };
    $rule->( maxissueqty => 99 );
    my $number = 0;
    my $patron = sub {
        my %changed = @_;
        $number++;
        my $patron = Koha::Patron->new(
            {
                categorycode => $home, branchcode => $home, surname => 'Ficticio', cardnumber => "$home$number",
                userid       => "$home$number", dateexpiry => '2099-12-31', %changed,
            }
        )->store->get_from_storage;
        $patron->set_password( { password => $word, skip_validation => 1 } );
        return $patron;
    };
    my $item = sub {
        my %changed = @_;
        $number++;
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        return Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $home, holdingbranch => $home, itype => $home,
                barcode      => "$home$number", %changed,
            }
        )->store->get_from_storage;
    };
    my $desk = sub {
        C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $_[0], 'Ficticia', 0, '', '', '' );
    };
    my $hold = sub {
        my ( $item, $patron, $waiting ) = @_;
        my $id = AddReserve(
            {
                branchcode => $home, borrowernumber => $patron->borrowernumber, biblionumber => $item->biblionumber,
                priority   => 1, $waiting ? ( itemnumber => $item->itemnumber ) : (),
            }
        );
        ModReserveAffect( $item->itemnumber, $patron->borrowernumber, 0, $id ) if $waiting;
        return;
    };
    my $ask = sub {
        my ( $named, $item, $patron ) = @_;
        $fresh->();
        my $who  = $patron->userid . ":$word@";
        my $id   = $patron->borrowernumber;
        $mojo->get_ok( "//$who/api/v1/public/checkouts/availability?item_id=" . $item->itemnumber . "&patron_id=$id" );
        my $told = $mojo->tx->res->json // {};
        my $keys = sub { join( ',', sort grep { /^[A-Z_]+$/ } keys %{ $told->{ $_[0] } // {} } ) || '-' };
        my $asks = $told->{confirmation_token} // '';
        my $send = sub {
            my ($token) = @_;
            $fresh->();
            $mojo->post_ok( "//$who/api/v1/public/patrons/$id/checkouts$token" => json =>
                    { item_id => $item->itemnumber, patron_id => $id } );
            return $mojo->tx->res->code;
        };
        my $plain = $send->('');
        my $with  = $plain == 412 ? $send->("?confirmation=$asks") : '-';
        my $loan  = Koha::Checkouts->find( { itemnumber => $item->itemnumber } );
        my $theirs = $loan && $loan->borrowernumber == $id;
        say join "\t", $named, $keys->('blockers'), $keys->('confirms'), $keys->('warnings'), $plain, $with,
            $loan ? ( $theirs ? 'theirs' : 'other' ) : 'none',
            $theirs ? ( $loan->branchcode eq $home ? 'HOME' : 'AWAY' ) : '-',
            $theirs
            ? dt_from_string( $loan->date_due )->truncate( to => 'day' )->delta_days($today)->in_units('days')
            : '-';
    };
    $desk->($home);
    say "# case\tblockers\tconfirms\twarnings\tlent\twith the token\tloan of\tloan at\tdays";
    {
        local $ENV{OVERRIDE_SYSPREF_OpacTrustedCheckout} = 0;
        $ask->( 'off', $item->(), $patron->() );
    }
    for my $control (qw( ItemHomeLibrary PatronLibrary PickupLibrary )) {
        local $ENV{OVERRIDE_SYSPREF_CircControl} = $control;
        $ask->( "$control, item of HOME at HOME", $item->(), $patron->() );
        $ask->( "$control, item of AWAY at AWAY", $item->( homebranch => $away, holdingbranch => $away ), $patron->() );
        $ask->( "$control, item of HOME at AWAY", $item->( holdingbranch => $away ), $patron->() );
    }
    for my $pref ( 0, 1, 2 ) {
        local $ENV{OVERRIDE_SYSPREF_AllowItemsOnHoldCheckoutSCO} = $pref;
        my $queued = $item->();
        $hold->( $queued, $patron->() );
        $ask->( "holds $pref, another one in the queue", $queued, $patron->() );
        my $waiting = $item->();
        $hold->( $waiting, $patron->(), 1 );
        $ask->( "holds $pref, waiting for another", $waiting, $patron->() );
    }
    my $reader = $patron->();
    my $mine   = $item->();
    $hold->( $mine, $reader, 1 );
    $ask->( 'waiting for the patron', $mine, $reader );
    my $taken = $item->();
    AddIssue( $patron->(), $taken->barcode );
    $ask->( 'lent to another', $taken, $patron->() );
    $ask->( 'lent to the patron', $mine, $reader );
    $ask->( 'not for loan', $item->( notforloan => 1 ), $patron->() );
    $ask->( 'with a rental charge', $item->( itype => $away ), $patron->() );
    $ask->( 'with parts', $item->( materials => 'CD' ), $patron->() );
    $ask->( 'enrolment over', $item->(), $patron->( dateexpiry => '2020-01-01' ) );
    my $owes = $patron->();
    $owes->account->add_debit( { amount => 20, type => 'MANUAL', interface => 'intranet' } );
    $ask->( 'owes more than the limit', $item->(), $owes );
    my $small = $patron->();
    $small->account->add_debit( { amount => 1, type => 'MANUAL', interface => 'intranet' } );
    $ask->( 'owes less than the limit', $item->(), $small );
    my $late = $patron->();
    AddIssue( $late, $item->()->barcode, $today->clone->subtract( days => 3 ) );
    $ask->( 'has a loan late', $item->(), $late );
    {
        local $ENV{OVERRIDE_SYSPREF_checkPrevCheckout} = 'hardyes';
        my $again = $patron->();
        my $same  = $item->();
        AddIssue( $again, $same->barcode );
        C4::Circulation::AddReturn( $same->barcode, $home );
        $ask->( 'had the title before', $same, $again );
    }
    $rule->( maxissueqty => 1 );
    my $full = $patron->();
    AddIssue( $full, $item->()->barcode );
    $ask->( 'as many loans as allowed', $item->(), $full );
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
done_testing();
