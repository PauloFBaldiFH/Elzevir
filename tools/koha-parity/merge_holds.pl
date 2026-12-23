#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the hold queue Koha leaves when one title is merged into another
# (docs/specs/catalog/record-merge.md, item 6; evolution roadmap item W3-04), in
# `crates/elzevir-store/tests/record_bin/koha-merge-holds.tsv`.
#
# Each case places holds on two titles, the kept one and the absorbed one, and calls
# `C4::Reserves::MergeHolds` as `Koha::Biblio::merge_with` does, with the Items already
# moved. A hold is written `name@day`, in the order placed: the letter is its patron (`A`
# and `A2` are the same one); day 1 is the oldest; `:W`, `:T` and `:P` wait for pickup, are
# in transit and in processing; `:s` is suspended; `:i` asks for the Item of its title. The
# number before the name is its place in the queue of its title. The script prints the case,
# the two queues, the queue after the merge (`name` and priority, the holds out of the count
# at 0), and the hold that an Item of the kept title, free, answers at check-in then
# (`C4::Reserves::CheckReserves`).
#
# Fictional branch, category, Item type, patrons, records, Items and holds are inserted
# inside one transaction that is undone at the end; only the next ids stay further ahead.
# No patron data. Run it on the disposable oracle only, feeding it to `koha-shell library`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Reserves qw( CheckReserves MergeHolds );
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::Hold;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTMRG';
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

my @cases = (
    [ 'by date',                        '1A@1 2C@3',         '1B@2 2D@4' ],
    [ 'the absorbed one is older',      '1C@3 2D@4',         '1A@1 2B@2' ],
    [ 'the same day',                   '1A@1 2B@2',         '1C@1 2D@2' ],
    [ 'the same day, placed after',     '1C@2',              '1A@2 2B@2' ],
    [ 'waiting, in transit, processing', '0A@5:W 1B@3 2C@4', '0D@1:T 0E@2:P 1F@2' ],
    [ 'suspended',                      '1A@2:s 2B@3',       '1C@1:s 2D@4' ],
    [ 'for one Item',                   '1A@2:i 2B@3',       '1C@1:i 2D@4:i' ],
    [ 'moved by the staff',             '1B@2 2A@1',         '1D@4 2C@3' ],
    [ 'one patron on both',             '1A@1 2B@2',         '1A2@3 2C@4' ],
    [ 'one patron on both, one waits',  '0A@1:W 1B@2',       '1A2@1 2C@4' ],
    [ 'one patron on both, for Items',  '1A@1:i 2B@1',       '1A2@1:i' ],
    [ 'one patron on both, same day',   '1A@1 2B@1',         '1A2@1 2C@2' ],
    [ 'nothing on the absorbed one',    '1B@2 2A@1',         '' ],
    [ 'nothing on the kept one',        '',                  '1B@2 2A@1' ],
);

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/merge_holds.pl";
say "# case\tkept\tabsorbed\tqueue\tcheck-in answers";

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
            rules      => { reservesallowed => 9, holds_per_record => 9 },
        }
    );
    Koha::Cache::Memory::Lite->flush;
    my %patron = map {
        $_ => Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code-$_",
                dateexpiry   => '2099-12-31',
            }
        )->store->borrowernumber
    } 'A' .. 'F';

    my $number = 0;
    for my $case (@cases) {
        my ( $what, @queues ) = @$case;
        $number++;
        my ( @titles, %name );
        for my $title ( 0, 1 ) {
            my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
            my $item = Koha::Item->new(
                {
                    biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                    barcode      => "$code-$number-$title",
                }
            )->store;
            for my $hold ( split ' ', $queues[$title] ) {
                my ( $priority, $name, $day, $flag ) = $hold =~ /^(\d)(\w+)@(\d)(?::(\w))?$/ or die $hold;
                $flag //= '';
                my $found = $flag =~ /^[WTP]$/ ? $flag : undef;
                my $row   = Koha::Hold->new(
                    {
                        borrowernumber => $patron{ substr $name, 0, 1 }, biblionumber => $biblionumber,
                        branchcode     => $code, priority => $priority, reservedate => "2026-01-0$day",
                        found          => $found, itemnumber => $found || $flag eq 'i' ? $item->itemnumber : undef,
                        waitingdate    => $flag eq 'W' ? '2026-01-09' : undef, suspend => $flag eq 's' ? 1 : 0,
                    }
                )->store->get_from_storage;
                $name{ $row->reserve_id } = $name;
            }
            push @titles, { biblionumber => $biblionumber, item => $item };
        }
        my ( $kept, $absorbed ) = @titles;
        $dbh->do(
            q{UPDATE items SET biblionumber = ?, biblioitemnumber =
              (SELECT biblioitemnumber FROM biblioitems WHERE biblionumber = ?) WHERE biblionumber = ?},
            {}, $kept->{biblionumber}, $kept->{biblionumber}, $absorbed->{biblionumber}
        );
        MergeHolds( $dbh, $kept->{biblionumber}, $absorbed->{biblionumber} );
        my $rows = $dbh->selectall_arrayref(
            q{SELECT reserve_id, priority FROM reserves WHERE biblionumber = ? ORDER BY priority, reserve_id},
            {}, $kept->{biblionumber}
        );
        my $free = Koha::Item->new(
            {
                biblionumber => $kept->{biblionumber}, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code-$number-free",
            }
        )->store->get_from_storage;
        my ( $status, $hold ) = CheckReserves($free);
        say join "\t", $what, map( { $_ || '-' } @queues ),
            join( ' ', map { "$_->[1]$name{ $_->[0] }" } @$rows ), $status ? $name{ $hold->{reserve_id} } : 'none';
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
