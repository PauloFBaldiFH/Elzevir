#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the patron's request to cancel a waiting hold in Koha (docs/specs/circulation/
# holds.md; evolution roadmap item W2-22, PR 3), in
# `crates/elzevir-store/tests/hold_rules/koha-hold-cancellation-requests.tsv`.
#
# Two kinds of line. `rule`: whether the OPAC lets the patron ask
# (`Koha::Hold::cancellation_requestable_from_opac`), under one value of the circulation
# rule `waiting_hold_cancellation` at one scope, for a waiting hold of an Item of another
# branch than the patron's; `state` tells a hold not waiting apart. `checkin`: what the
# check-in does to a waiting hold, computed as `circ/returns.pl` does before `AddReturn`
# (cancel every waiting hold of the Item with a request, then return it).
#
# Fictional branches, category, Item type, patrons, record, Item and holds are inserted
# inside one transaction that is undone at the end, and the next ids are put back. No
# patron data. Run it on the disposable oracle only, feeding it to `koha-shell library`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddReturn );
use C4::Context;
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Hold;
use Koha::Holds;
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTREQ';
my ( $lives, $owns ) = ( "${code}P", "${code}I" );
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

say "# Koha " . C4::Context->preference('Version')
    . " on the oracle: tools/koha-parity/hold_cancellation_requests.pl";

# Before the transaction, as `ALTER TABLE` commits: a hold moved to the history keeps its id.
my ($next) = $dbh->selectrow_array(
    q{SELECT GREATEST(COALESCE((SELECT MAX(reserve_id) FROM reserves), 0),
                      COALESCE((SELECT MAX(reserve_id) FROM old_reserves), 0)) + 1}
);
$dbh->do("ALTER TABLE reserves AUTO_INCREMENT = $next");

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)},
        {}, $_ )
        for $lives, $owns;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $owns, 'Ficticia', 0, '', '', '' );
    my @patrons = map {
        Koha::Patron->new(
            {
                categorycode => $code, branchcode => $lives, surname => 'Ficticio', cardnumber => "$code-$_",
                dateexpiry   => '2099-12-31',
            }
        )->store
    } 1, 2;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        {
            biblionumber => $biblionumber, homebranch => $owns, holdingbranch => $owns, itype => $code,
            barcode      => $code,
        }
    )->store;

    my $place = sub {
        my ( $patron, $found ) = @_;
        return Koha::Hold->new(
            {
                borrowernumber => $patron->borrowernumber, biblionumber => $biblionumber, branchcode => $owns,
                priority       => $found ? 0 : 1, reservedate => dt_from_string->ymd, found => $found,
                itemnumber     => $found ? $item->itemnumber : undef,
                ( ( $found // '' ) eq 'W' ? ( waitingdate => dt_from_string->ymd ) : () ),
            }
        )->store->get_from_storage;
    };
    my $clear = sub {
        $dbh->do( q{DELETE FROM reserves WHERE biblionumber = ?},     {}, $biblionumber );
        $dbh->do( q{DELETE FROM old_reserves WHERE biblionumber = ?}, {}, $biblionumber );
    };
    my $rules = sub {
        my @set = @_;
        $dbh->do( q{DELETE FROM circulation_rules WHERE branchcode IN (?, ?) OR categorycode = ? OR itemtype = ?},
            {}, $lives, $owns, $code, $code );
        Koha::CirculationRules->set_rules(
            {
                branchcode => $_, categorycode => undef, itemtype => undef,
                rules      => { reservesallowed => 5, holds_per_record => 5 },
            }
        ) for $lives, $owns;
        for my $rule (@set) {
            my ( $branch, $category, $type, $value ) = @$rule;
            Koha::CirculationRules->set_rule(
                {
                    branchcode => $branch, categorycode => $category, itemtype => $type,
                    rule_name  => 'waiting_hold_cancellation', rule_value => $value,
                }
            );
        }
        Koha::Cache::Memory::Lite->flush;
    };
    my $asks = sub {
        my ($hold) = @_;
        my $answer = eval { $hold->cancellation_requestable_from_opac };
        return $answer unless $@;
        return ref $@ && $@->can('invalid_status') ? $@->invalid_status : die $@;
    };

    say "# rule\tcase\tcontrol branch\tmay ask";
    my $waiting = $place->( $patrons[0], 'W' );
    my @cases = (
        [ 'none' ],
        [ 'patron branch 0', [ $lives, undef, undef, '0' ] ],
        [ 'patron branch 1', [ $lives, undef, undef, '1' ] ],
        [ 'item branch 1',   [ $owns,  undef, undef, '1' ] ],
        [ 'category 1',      [ $lives, $code, undef, '1' ] ],
        [ 'type 1',          [ $lives, undef, $code, '1' ] ],
        [ 'category 1, type 0', [ $lives, $code, undef, '1' ], [ $lives, undef, $code, '0' ] ],
        [ 'blank value',     [ $lives, undef, undef, '' ] ],
    );
    for my $control (qw( PatronLibrary ItemHomeLibrary )) {
        local $ENV{OVERRIDE_SYSPREF_ReservesControlBranch} = $control;
        for my $case (@cases) {
            my ( $name, @set ) = @$case;
            $rules->(@set);
            say join "\t", 'rule', $name, $control, $asks->($waiting);
        }
    }

    say "# state\tfound\tmay cancel\tmay ask";
    $rules->( [ $lives, undef, undef, '1' ] );
    for my $found ( undef, 'T', 'W' ) {
        $clear->();
        my $hold = $place->( $patrons[0], $found );
        say join "\t", 'state', $found // 'queued', $hold->is_cancelable_from_opac, $asks->($hold);
    }

    say "# checkin\tcase\trequests\tfirst hold\tnext hold\tresfound";
    my $state = sub {
        my ($hold) = @_;
        my $now = Koha::Holds->find( $hold->reserve_id );
        return $now ? ( $now->found // 'queued' ) : 'ended';
    };
    my $checkin = sub {
        my ( $case, $first, $second ) = @_;
        my $requests = $first->cancellation_requests->count;
        my $asked = $item->get_from_storage->holds->waiting->filter_by_has_cancellation_requests;
        while ( my $hold = $asked->next ) { $hold->cancel }
        my ( undef, $messages ) = AddReturn( $code, $owns );
        say join "\t", 'checkin', $case, $requests, $state->($first), $second ? $state->($second) : '-',
            $messages->{ResFound} ? $messages->{ResFound}->{ResFound} : '-';
    };
    for my $case (
        [ 'no request',            0, 0 ],
        [ 'request',               1, 0 ],
        [ 'request, another hold', 1, 1 ],
        )
    {
        my ( $name, $requests, $another ) = @$case;
        $clear->();
        my $first  = $place->( $patrons[0], 'W' );
        my $second = $another ? $place->( $patrons[1], undef ) : undef;
        $first->add_cancellation_request for 1 .. $requests;
        $checkin->( $name, $first, $second );
    }

    # The request stays with a hold sent back to the queue, and counts again once it waits.
    say "# reverted\tstep\trequested\tlisted as waiting with a request";
    $clear->();
    my $hold = $place->( $patrons[0], 'W' );
    $hold->add_cancellation_request;
    my $listed = sub {
        return Koha::Holds->search( { biblionumber => $biblionumber } )->waiting->filter_by_has_cancellation_requests
            ->count;
    };
    my $show = sub {
        my ($step) = @_;
        $hold = $hold->get_from_storage;
        say join "\t", 'reverted', $step, $hold->cancellation_requested ? 1 : 0, $listed->();
    };
    $show->('waiting');
    $hold->revert_found;
    $show->('back in the queue');
    $hold->set( { itemnumber => $item->itemnumber, priority => 0 } )->store;
    $hold->set_waiting;
    $show->('waiting again');
    # The join counts a hold once per request; `circ/returns.pl` would then cancel it twice,
    # and the second `cancel` dies on the missing row, so the check-in is not run here.
    $hold->add_cancellation_request;
    $show->('asked twice');
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items reserves old_reserves
    hold_cancellation_requests circulation_rules action_logs statistics);
die $failure if $failure;
