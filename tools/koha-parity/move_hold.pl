#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records moving a hold in the queue of a title in Koha (docs/specs/circulation/holds.md,
# items 55 to 58; evolution roadmap item W2-21), in
# `crates/elzevir-store/tests/hold_rules/koha-move-hold.tsv`.
#
# The queue has five holds: W waits for pickup, at priority 0, and A, B, C, D follow at 1
# to 4; C is suspended. `move`: the queue after the hold at one position gets another, as
# `reserve/request.pl` (`cud-move`) and the REST API's `update_priority` do through
# `C4::Reserves::FixPriority`, and the hold that a second Item of the title answers at
# check-in then (`C4::Reserves::CheckReserves`). `button`: the queue after each button of
# the screen (`C4::Reserves::AlterPriority`) on the hold at each position.
#
# Fictional branch, category, Item type, patrons, record, Items and holds are inserted
# inside one transaction that is undone at the end; only the next ids stay further ahead.
# No patron data. Run it on the disposable oracle only, feeding it to `koha-shell library`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Reserves qw( AlterPriority CheckReserves FixPriority );
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Hold;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTQUE';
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/move_hold.pl";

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
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => undef, itemtype => undef,
            rules      => { reservesallowed => 5, holds_per_record => 5 },
        }
    );
    Koha::Cache::Memory::Lite->flush;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my @items = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code-$_",
            }
        )->store
    } 1, 2;

    my ( %patron, %name );
    my @names = qw( W A B C D );
    for my $name (@names) {
        $patron{$name} = Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code-$name",
                dateexpiry   => '2099-12-31',
            }
        )->store;
    }
    my %hold;
    my $reset = sub {
        $dbh->do( q{DELETE FROM reserves WHERE biblionumber = ?}, {}, $biblionumber );
        my $priority = 0;
        for my $name (@names) {
            my $waits = $name eq 'W';
            $hold{$name} = Koha::Hold->new(
                {
                    borrowernumber => $patron{$name}->borrowernumber, biblionumber => $biblionumber,
                    branchcode     => $code, priority => $priority++, reservedate => dt_from_string->ymd,
                    found          => $waits ? 'W' : undef,
                    itemnumber     => $waits ? $items[0]->itemnumber : undef,
                    waitingdate    => $waits ? dt_from_string->ymd : undef,
                    suspend        => $name eq 'C' ? 1 : 0,
                }
            )->store->get_from_storage;
        }
        %name = map { $hold{$_}->reserve_id => $_ } @names;
        return;
    };
    my $queue = sub {
        my $rows = $dbh->selectall_arrayref(
            q{SELECT reserve_id, priority FROM reserves WHERE biblionumber = ? ORDER BY priority}, {}, $biblionumber );
        return join ' ', map { "$name{ $_->[0] }$_->[1]" } @$rows;
    };
    my $answers = sub {
        my ( $status, $hold ) = CheckReserves( $items[1]->get_from_storage );
        return $status ? $name{ $hold->{reserve_id} } : 'none';
    };

    say "# move\tfrom\tto\tqueue\tcheck-in answers";
    for my $from ( 1 .. 4 ) {
        for my $to ( 1 .. 4, 9 ) {
            $reset->();
            FixPriority( { reserve_id => $hold{ $names[$from] }->reserve_id, rank => $to } );
            say join "\t", 'move', $from, $to, $queue->(), $answers->();
        }
    }
    say "# button\tposition\tbutton\tqueue";
    for my $from ( 1 .. 4 ) {
        for my $where (qw( up down top bottom )) {
            $reset->();
            # As the screen fills them in: 0 before the first and after the last.
            my ( $previous, $next ) = ( $from - 1, $from < 4 ? $from + 1 : 0 );
            AlterPriority( $where, $hold{ $names[$from] }->reserve_id, $previous, $next, 1, 4 );
            say join "\t", 'button', $from, $where, $queue->();
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
