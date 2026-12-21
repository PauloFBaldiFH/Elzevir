#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how a checkout goes when many patrons wait for the record (`HIGHHOLDS`, with
# `decreaseLoanHighHolds` on; docs/specs/circulation/high-holds.md, part c; evolution
# roadmap item W2-20), in `crates/elzevir-store/tests/hold_rules/koha-high-holds-checkout.tsv`.
#
# A fictional record has two Items of one fictional Item type, both on the shelf. The
# borrower holds the record first, and three more fictional patrons hold it after: the
# borrower's own hold is left out, so three holds wait, one more than the threshold of 2.
# The loan is 14 days counted in calendar days, and the shorter loan 3 days. Before each
# case the holds are put back as they were and every Item is on the shelf. The cases ask
# `CanBookBeIssued` at the desk (with and without "Don't decrease loan length based on
# holds", and on site), lend with the shorter due date the confirmation carries (what the
# desk form sends) and without it (the override), raise the threshold to the holds, and
# lend through SIP2 (`C4::SIP::ILS::Transaction::Checkout`). A fictional branch, patron
# category, Item type, patrons, the record, its Items, holds and loans are inserted inside
# one transaction that is undone at the end, and the next ids are put back, so the copy
# keeps none of it. One tab-separated line per case: the case, the confirmations and the
# alerts Koha names (`-` when none), the holds, the shorter loan, the due date as days
# after today and its time, and the SIP2 screen message (`-` when none). No patron data.
# Run it on the disposable oracle only, feeding it to `koha-shell library` on its
# standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddReturn CanBookBeIssued );
use C4::Context;
use C4::SIP::ILS::Item;
use C4::SIP::ILS::Patron;
use C4::SIP::ILS::Transaction::Checkout;
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Hold;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTHHC';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

$ENV{OVERRIDE_SYSPREF_decreaseLoanHighHolds}               = 1;
$ENV{OVERRIDE_SYSPREF_decreaseLoanHighHoldsControl}        = 'static';
$ENV{OVERRIDE_SYSPREF_decreaseLoanHighHoldsValue}          = 2;
$ENV{OVERRIDE_SYSPREF_decreaseLoanHighHoldsDuration}       = 3;
$ENV{OVERRIDE_SYSPREF_decreaseLoanHighHoldsIgnoreStatuses} = '';
$ENV{OVERRIDE_SYSPREF_CircControl}                         = 'ItemHomeLibrary';
$ENV{OVERRIDE_SYSPREF_OnSiteCheckouts}                     = 1;
$ENV{OVERRIDE_SYSPREF_AllowMultipleIssuesOnABiblio}        = 1;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/high_holds_checkout.pl";
say "# case\tconfirmations\talerts\tholds\tshorter loan\tdue days after today\tdue time\tSIP2 screen message";

my $days_after_today = sub {
    my ($due) = @_;
    return $due->clone->truncate( to => 'day' )->delta_days( dt_from_string->truncate( to => 'day' ) )
        ->in_units('days');
};
my $keys = sub {
    my ($map) = @_;
    my @names = sort grep { /^[A-Z_]+$/ } keys %{ $map // {} };
    return @names ? join( ',', @names ) : '-';
};

# Moving a hold or a loan to its history keeps its id, so the next ids must be past the
# history's too; this runs before the transaction, as `ALTER TABLE` commits.
for my $pair ( [qw( reserves old_reserves reserve_id )], [qw( issues old_issues issue_id )] ) {
    my ( $table, $history, $id ) = @$pair;
    my ($next) = $dbh->selectrow_array(
        "SELECT GREATEST(COALESCE((SELECT MAX($id) FROM $table), 0), COALESCE((SELECT MAX($id) FROM $history), 0)) + 1"
    );
    $dbh->do("ALTER TABLE $table AUTO_INCREMENT = $next");
}

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)},
        {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my @patrons = map {
        Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code-$_",
                dateexpiry   => '2099-12-31',
            }
        )->store
    } 0 .. 3;
    my $borrower = $patrons[0];
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my %items = map {
        $_ => Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code-$_",
            }
        )->store
    } qw( A B );
    Koha::CirculationRules->set_rules(
        {
            branchcode   => $code,
            categorycode => undef,
            itemtype     => undef,
            rules        => {
                reservesallowed => 10, holds_per_record => 10, issuelength => 14, daysmode => 'Days',
                onshelfholds    => 1,  maxissueqty      => 5,  maxonsiteissueqty => 5,
            },
        }
    );
    my $reset = sub {
        my ($threshold) = @_;
        for my $item ( values %items ) {
            AddReturn( $item->barcode, $code ) if Koha::Checkouts->find( { itemnumber => $item->itemnumber } );
        }
        $dbh->do( q{DELETE FROM reserves WHERE biblionumber = ?}, {}, $biblionumber );
        for my $place ( 0 .. $#patrons ) {
            Koha::Hold->new(
                {
                    borrowernumber => $patrons[$place]->borrowernumber, biblionumber => $biblionumber,
                    branchcode     => $code, priority => $place + 1, reservedate => dt_from_string->ymd,
                }
            )->store;
        }
        $ENV{OVERRIDE_SYSPREF_decreaseLoanHighHoldsValue} = $threshold;
        Koha::Cache::Memory::Lite->flush;
    };
    my $line = sub {
        my ( $case, $confirm, $alerts, $due, $message ) = @_;
        my $high = $confirm->{HIGHHOLDS} // $alerts->{HIGHHOLDS} // {};
        my $shown = $due // $high->{returndate};
        say join "\t", $case, $keys->($confirm), $keys->($alerts), $high->{num_holds} // '-',
            $high->{duration} // '-', $shown ? $days_after_today->($shown) : '-',
            $shown ? $shown->strftime('%H:%M') : '-', $message // '-';
    };
    my $ask = sub {
        my ($params) = @_;
        my ( undef, $confirm, $alerts ) = CanBookBeIssued( $borrower, $items{A}->barcode, undef, 0, 0, $params );
        return ( $confirm, $alerts );
    };

    $reset->(2);
    $line->( 'desk asks', $ask->() );
    $reset->(2);
    $line->( 'desk keeps the loan period', $ask->( { override_high_holds => 1 } ) );
    $reset->(2);
    $line->( 'desk on site asks', $ask->( { onsite_checkout => 1 } ) );

    $reset->(2);
    my ($confirm) = $ask->();
    my $shortened = AddIssue( $borrower, $items{A}->barcode, $confirm->{HIGHHOLDS}{returndate} );
    $line->( 'desk lends confirmed', {}, {}, dt_from_string( $shortened->date_due ) );

    $reset->(2);
    my $kept = AddIssue( $borrower, $items{A}->barcode );
    $line->( 'desk lends keeping the loan period', {}, {}, dt_from_string( $kept->date_due ) );

    $reset->(3);
    $line->( 'threshold equal to the holds', $ask->() );

    $reset->(2);
    my $sip = C4::SIP::ILS::Transaction::Checkout->new();
    $sip->patron( C4::SIP::ILS::Patron->new( $borrower->cardnumber ) );
    $sip->item( C4::SIP::ILS::Item->new( $items{A}->barcode ) );
    $sip->do_checkout( {} );
    my $sip_loan = Koha::Checkouts->find( { itemnumber => $items{A}->itemnumber } );
    $line->( 'SIP2 lends', {}, {}, $sip_loan ? dt_from_string( $sip_loan->date_due ) : undef, $sip->screen_msg );
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items reserves old_reserves issues old_issues
    circulation_rules action_logs statistics);
die $failure if $failure;
