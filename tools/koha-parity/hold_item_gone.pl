#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha leaves of a hold when the Item set aside for it is lent to someone else, is
# lost, is sent elsewhere by hand or has its trip cancelled, and what an Item does that arrives
# for a hold cancelled on the way (docs/specs/circulation/holds.md, items 16a and 16b;
# transfers.md, items 8a and 8b), in
# `crates/elzevir-store/tests/data/koha-hold-item-gone-oracle.tsv`.
#
# Each case is a hold of a fictional patron on a title with one Item of the branch FICTGONE,
# picked up `here` or at `there`, the branch FICTGON2, set aside for it, and the steps after:
#   lend revert      lent to another fictional patron, with "Revert waiting status" (or
#                    "Revert hold transfer status"), which the form of `circ/circulation.pl`
#                    brings ticked
#   back             the Item returned here
#   cancel           the hold is cancelled
#   arrive           the Item is read at the pickup branch
#   lose             the staff mark the Item as lost (`Koha::Item::store` and `LostItem`)
#   send             the staff send it to the other branch and ignore the hold (`transferbook`)
#   stop             the staff cancel its open transfer (`circ/returns.pl`)
# The script prints one tab-separated line for each case: its name, where the hold is picked up,
# its steps, the hold (its state, its place, whether it has the Item and whether it has a day it
# waits since and a last day), the open transfers with their reasons, and where the last
# reading sent the Item.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable,
# so none is written. Every row is inserted inside one transaction that is undone at the end, so
# the copy keeps none of them; only the next ids move on. No patron data, and nothing is sent:
# the fictional patrons have no address and no message preference, and no background job is
# queued. Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddReturn LostItem transferbook );
use C4::Context;
use C4::Reserves qw( AddReserve ModReserveAffect );
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Holds;
use Koha::Item;
use Koha::Items;
use Koha::Libraries;
use Koha::Patron;
use MARC::Record;

my ( $here, $there ) = ( 'FICTGONE', 'FICTGON2' );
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
    AllowReturnToBranch          => 'anywhere',
    AutomaticItemReturn          => 1,
    BlockReturnOfLostItems       => 0,
    CircControl                  => 'ItemHomeLibrary',
    ConfirmFutureHolds           => 0,
    EnhancedMessagingPreferences => 0,
    HoldsLog                     => 0,
    HomeOrHoldingBranch          => 'homebranch',
    IssueLog                     => 0,
    ReturnLog                    => 0,
    MarkLostItemsAsReturned      => 'moredetail',
    RealTimeHoldsQueue           => 0,
    RecordLocalUseOnReturn       => 0,
    ReservesControlBranch        => 'ItemHomeLibrary',
    ReservesMaxPickUpDelay       => 7,
    SearchEngine                 => 'Zebra',
    TransfersBlockCirc           => 0,
    UseBranchTransferLimits      => 0,
    UseRecalls                   => 0,
    WhenLostChargeReplacementFee => 0,
    finesMode                    => 'off',
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;

my @cases = (
    [ 'waiting, lent and put back',     'here',  'lend revert' ],
    [ 'waiting, lent, put back, home',  'here',  'lend revert, back' ],
    [ 'travelling, lent and put back',  'there', 'lend revert' ],
    [ 'travelling, cancelled, arrives', 'there', 'cancel, arrive' ],
    [ 'travelling, arrives',            'there', 'arrive' ],
    [ 'waiting, lost',                  'here',  'lose' ],
    [ 'waiting, sent elsewhere',        'here',  'send' ],
    [ 'travelling, trip cancelled',     'there', 'stop' ],
);

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/hold_item_gone.pl";
say "# case\tpickup\tsteps\thold\ttransfers\tsent to";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)},
        {}, $_ )
        for $here, $there;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $here
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $here );
    for my $branch ( $here, $there ) {
        Koha::CirculationRules->set_rules(
            {
                branchcode => $branch, categorycode => $here, itemtype => $here,
                rules      => {
                    maxissueqty     => 50, issuelength => 14, lengthunit => 'days', reservesallowed => 5,
                    holds_per_record => 5, onshelfholds => 1, holds_pickup_period => 7,
                },
            }
        );
        Koha::CirculationRules->set_rules(
            { branchcode => $branch, itemtype => $here, rules => { returnbranch => 'homebranch' } } );
    }
    my $number = 0;
    my $person = sub {
        $number++;
        return Koha::Patron->new(
            {
                categorycode => $here, branchcode => $here, surname => 'Ficticio',
                cardnumber   => "$here$number", dateexpiry => '2099-12-31',
            }
        )->store->get_from_storage;
    };
    my $staff = $person->()->borrowernumber;
    C4::Context->set_userenv( $staff, 'oracle', 0, 'Oracle', 'Oracle', $here, 'Ficticia', 0, '', '', '' );
    for my $case (@cases) {
        my ( $name, $where, $steps ) = @$case;
        my $pickup = $where eq 'here' ? $here : $there;
        my ( $reader, $other ) = ( $person->(), $person->() );
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        my $barcode        = "$here-B$number";
        my $itemnumber     = Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $here, holdingbranch => $here,
                itype        => $here,         barcode    => $barcode,
            }
        )->store->itemnumber;
        my $reserve = AddReserve(
            {
                branchcode   => $pickup,       borrowernumber => $reader->borrowernumber,
                biblionumber => $biblionumber, priority       => 1,
            }
        );
        # As the check-in screen does it on confirming: aside here, or on its way there.
        my $away = $pickup ne $here;
        ModReserveAffect( $itemnumber, $reader->borrowernumber, $away, $reserve );
        if ($away) {
            my $transfer = Koha::Items->find($itemnumber)
                ->request_transfer( { to => Koha::Libraries->find($there), reason => 'Reserve' } );
            $transfer->transit;
        }
        my $sent = '-';
        my $read = sub {
            my ($branch) = @_;
            my ( undef, $messages ) = AddReturn( $barcode, $branch );
            $sent = $messages->{TransferTo} || $messages->{NeedsTransfer} || '-';
        };
        my %step = (
            lend => sub {
                AddIssue( $other, $barcode, undef, $_[0] );
            },
            back   => sub { $read->($here) },
            arrive => sub { $read->($pickup) },
            cancel => sub { Koha::Holds->find($reserve)->cancel },
            lose   => sub {
                Koha::Items->find($itemnumber)->itemlost(1)->store;
                LostItem( $itemnumber, 'moredetail' );
            },
            send => sub {
                transferbook(
                    {
                        from_branch => $here, to_branch => $there, barcode => $barcode, ignore_reserves => 1,
                        trigger     => 'Manual',
                    }
                );
            },
            stop => sub {
                Koha::Items->find($itemnumber)->get_transfer->cancel( { reason => 'Manual', force => 1 } );
            },
        );
        for my $asked ( split /, /, $steps ) {
            my ( $what, @values ) = split / /, $asked;
            $step{$what}->(@values);
        }
        my $hold = Koha::Holds->find($reserve);
        my $told = $hold
            ? join ' ', $hold->found || 'queue', $hold->priority, $hold->itemnumber ? 'item' : 'title',
            $hold->waitingdate ? 'since' : '-', $hold->expirationdate ? 'until' : '-'
            : 'gone';
        my $open = $dbh->selectall_arrayref(
            q{SELECT frombranch, tobranch, reason FROM branchtransfers
              WHERE itemnumber = ? AND datearrived IS NULL AND datecancelled IS NULL ORDER BY branchtransfer_id},
            {}, $itemnumber
        );
        my $line = join "\t", $name, $where, $steps, $told,
            join( ', ', map { "$_->[0] > $_->[1] $_->[2]" } @$open ) || '-', $sent;
        $line =~ s/\Q$there\E/there/g;
        $line =~ s/\Q$here\E/here/g;
        say $line;
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
