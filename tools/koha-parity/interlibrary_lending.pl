#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does when a book of the library goes to a partner library, which there is
# an ordinary loan to a patron of the category `ILLPartnerCode`
# (`C4::Circulation::CanBookBeIssued`, `AddIssue`, `AddRenewal`, `AddReturn`), for the
# evolution roadmap item W6-03 (docs/specs/circulation/interlibrary-loan.md, section 5), in
# `crates/elzevir-domain/tests/data/koha-interlibrary-lending-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so none is written. Fictional branches, categories, Item types, rules, patrons,
# records, Items and holds are inserted inside one transaction that is undone at the end, and
# the next ids are put back. Nothing is sent: jobs, the index and the notices are cut off, and
# no request between libraries is made. It prints tab-separated lines:
#   ask <who> <case> <what refuses> <what asks to be confirmed>
#   lent <what> <value>
#   back <what> <value>
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddRenewal AddReturn CanBookBeIssued );
use C4::Context;
use C4::Reserves qw( AddReserve CanItemBeReserved );
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Holds;
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use MARC::Record;

my ( $code, $other ) = qw( FICTILLA FICTILLB );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
{
    no warnings qw( redefine once );
    require Koha::BackgroundJob;
    require Koha::SearchEngine::Indexer;
    *Koha::BackgroundJob::enqueue          = sub { return };
    *C4::Biblio::ModZebra                  = sub { return };
    *C4::Circulation::SendCirculationAlert = sub { return };
}
my %prefs = (
    SearchEngine => 'Zebra', RealTimeHoldsQueue => 0, ILLModule => 1, ILLPartnerCode => 'FICTILLA', IllLog => 0,
    AllowNotForLoanOverride => 1, IssueLostItem => 'confirm', AutoReturnCheckedOutItems => 0, IndependentBranches => 0,
    AllowReturnToBranch => 'anywhere', RecordStaffUserOnCheckout => 0, UpdateTotalIssuesOnCirc => 0,
    useDaysMode  => 'Calendar', ReturnBeforeExpiry => 0, ManualRenewalPeriodBase => 'date_due', UseRecalls => 0,
);
$ENV{"OVERRIDE_SYSPREF_$_"} = $prefs{$_} for keys %prefs;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/interlibrary_lending.pl';

my @counted = qw(
    borrowers biblio biblioitems biblio_metadata items statistics action_logs message_queue accountlines
    circulation_rules reserves branchtransfers zebraqueue checkout_renewals
);
my %next = map {
    $_ => $dbh->selectrow_array(
        'SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?', {}, $_
    )
} @counted, 'issues';

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod) VALUES (?, 'Ficticia', 'A', 12)},
        {}, $_
    ) for $code, $other;
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => undef, itemtype => $code,
            rules      => { maxissueqty => 50, reservesallowed => 5, holds_per_record => 5, holds_per_day => 5, onshelfholds => 1, renewalsallowed => 5, issuelength => 14, renewalperiod => 7, lengthunit => 'days' },
        }
    );
    my $new_patron = sub {
        my ( $card, $category ) = @_;
        return Koha::Patron->new(
            {
                categorycode => $category, branchcode => $code, surname => 'Ficticio', cardnumber => $card,
                dateexpiry   => '2099-12-31',
            }
        )->store;
    };
    # The first one is of the category of the partners.
    my ( $partner, $patron ) = map { $new_patron->( $_, $_ ) } $code, $other;
    my $made     = 0;
    my $new_item = sub {
        my (%fields) = @_;
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        return Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => 'FICTILL' . ++$made, %fields,
            }
        )->store->get_from_storage;
    };
    my $say = sub { say join "\t", @_ };
    my $keys = sub { my %h = %{ $_[0] }; return join( ' ', sort grep { $h{$_} && /^[A-Z_]+$/ } keys %h ) || '-' };
    my $hold = sub {
        my ( $item, $found ) = @_;
        my $id = AddReserve(
            {
                branchcode => $code, borrowernumber => $patron->borrowernumber, biblionumber => $item->biblionumber,
                priority   => $found ? 0 : 1, itemnumber => $found ? $item->itemnumber : undef, found => $found,
            }
        );
        return Koha::Holds->find($id);
    };
    my $third = $new_patron->( 'FICTILLC', $other );

    # What the checkout says of each Item, for a partner and for any other patron.
    for my $who ( [ 'partner', $partner ], [ 'patron', $third ] ) {
        my $ask = sub {
            my ( $case, $item ) = @_;
            my ( $impossible, $confirm ) = CanBookBeIssued( $who->[1], $item->barcode );
            $say->( 'ask', $who->[0], $case, $keys->($impossible), $keys->($confirm) );
        };
        $ask->( 'free',                      $new_item->() );
        $ask->( 'not for loan',              $new_item->( notforloan => 1 ) );
        $ask->( 'restricted',                $new_item->( restricted => 1 ) );
        $ask->( 'withdrawn',                 $new_item->( withdrawn => 1 ) );
        $ask->( 'lost',                      $new_item->( itemlost => 1 ) );
        $ask->( 'damaged',                   $new_item->( damaged => 1 ) );
        my $lent = $new_item->();
        AddIssue( $patron, $lent->barcode );
        $ask->( 'lent to a patron', $lent );
        my $asked = $new_item->();
        $hold->($asked);
        $ask->( 'a hold waits for the title', $asked );
        my $aside = $new_item->();
        $hold->( $aside, 'W' );
        $ask->( 'set aside for a hold', $aside );
        my $going = $new_item->();
        $going->request_transfer( { to => Koha::Libraries->search( { branchcode => { '!=' => $code } } )->next, reason => 'Manual', ignore_limits => 1 } )->transit;
        $ask->( 'in transit', $going );
    }

    # The loan to the partner.
    my $item = $new_item->();
    AddIssue( $partner, $item->barcode );
    my $again = sub { return Koha::Items->find( $item->itemnumber ) };
    my $due   = sub {
        my $date = dt_from_string( Koha::Checkouts->find( { itemnumber => $item->itemnumber } )->date_due );
        return $date->delta_days(dt_from_string)->in_units('days') . $date->strftime(' %H:%M');
    };
    $say->( 'lent', 'days until it is due', $due->() );
    $say->( 'lent', 'on loan',              $again->()->onloan ? 'yes' : 'no' );
    $say->( 'lent', 'times lent',           $again->()->issues // 0 );
    $say->( 'lent', 'may be deleted',       $again->()->safe_to_delete ? 'yes' : 'no: ' . $again->()->safe_to_delete->messages->[0]->message );
    $say->( 'lent', 'a patron may ask for it', CanItemBeReserved( $patron, $again->() )->{status} );
    {
        my ( $impossible, $confirm ) = CanBookBeIssued( $third, $item->barcode );
        $say->( 'lent', 'to another patron', $keys->($impossible), $keys->($confirm) );
    }
    AddRenewal( { borrowernumber => $partner->borrowernumber, itemnumber => $item->itemnumber, branch => $code } );
    $say->( 'lent', 'days until it is due once renewed', $due->() );
    AddIssue( $third, $item->barcode );
    $say->( 'lent', 'once lent to another patron, who has it',
        Koha::Checkouts->find( { itemnumber => $item->itemnumber } )->borrowernumber == $third->borrowernumber ? 'that patron' : 'the partner' );

    # The return.
    $item = $new_item->();
    AddIssue( $partner, $item->barcode );
    my $waits = $hold->($item);
    my ( $done, $messages ) = AddReturn( $item->barcode, $code );
    $say->( 'back', 'returned', $done ? 'yes' : 'no' );
    $say->( 'back', 'what the desk is told', $keys->( { map { uc($_) => $messages->{$_} } keys %$messages } ) );
    $say->( 'back', 'on loan', $again->()->onloan ? 'yes' : 'no' );
    1;
} or warn $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for grep { $next{$_} } keys %next;
