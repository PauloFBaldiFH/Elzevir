#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha answers a request for the copy of an article of its own collection (evolution
# roadmap item W7-11): which titles and Items may be asked for
# (`Koha::Biblio::can_article_request`, `Koha::Item::can_article_request`), how many a patron may
# have (`Koha::Patron::can_request_article`), what it costs
# (`Koha::Patron::add_article_request_fee_if_needed`), and what becomes of the charge and of the
# letters in each step (`Koha::ArticleRequest`).
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable, so
# none is written. Every row is inserted inside one transaction that is undone at the end, letters
# included, so the copy keeps none of them and none is ever sent; only the next ids move on. The
# patrons are fictional and have no address, no index is updated and no background job is queued.
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use Koha::ArticleRequest;
use Koha::ArticleRequests;
use Koha::Biblios;
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Notice::Messages;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

my $code   = 'FICTCOPA';
my $away   = 'FICTCOPB';
my $third  = 'FICTCOPC';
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
    ArticleRequests                 => 1,
    ArticleRequestsSupportedFormats => 'PHOTOCOPY',
    HomeOrHoldingBranch             => 'homebranch',
    RealTimeHoldsQueue              => 0,
    'item-level_itypes'             => 1,
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;
my $fresh = sub { Koha::Cache::Memory::Lite->get_instance->flush };

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/article_copies.pl";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ )
        for $code, $away, $third;
    my $number   = 0;
    my $category = sub {
        $number++;
        my $made = "FICTC$number";
        $dbh->do(
            q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
              VALUES (?, 'Ficticia', 'A', 12)}, {}, $made
        );
        return $made;
    };
    my $type = sub {
        $number++;
        my $made = "FICTT$number";
        $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $made );
        return $made;
    };
    my $patron = sub {
        my ($of) = @_;
        $number++;
        return Koha::Patron->new(
            {
                categorycode => $of, branchcode => $code, surname => 'Ficticio', cardnumber => "$code$number",
                dateexpiry   => '2099-12-31',
            }
        )->store->get_from_storage;
    };
    my $record = sub {
        my ($of) = @_;
        my $id = ( AddBiblio( MARC::Record->new, '' ) )[0];
        $dbh->do( q{UPDATE biblioitems SET itemtype = ? WHERE biblionumber = ?}, {}, $of, $id ) if $of;
        return $id;
    };
    my $item = sub {
        my ( $biblionumber, $of, %changed ) = @_;
        $number++;
        return Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $of,
                barcode      => "$code$number", %changed,
            }
        )->store->get_from_storage;
    };
    my $desk = sub {
        my ( $branch, $who ) = @_;
        C4::Context->set_userenv( $who, 'oracle', 0, 'Oracle', 'Oracle', $branch, 'Ficticia', 0, '', '', '' );
    };
    my $staff = $patron->( $category->() )->borrowernumber;
    $desk->( $code, $staff );

    # What may be asked for. Each Item has a type of its own with the rule given; `-` is no rule.
    say "# may\trecord\tItems\tthe record answers\tmay ask for the record\tmay ask for each Item";
    my $may = sub {
        my ( $of_record, @of_items ) = @_;
        my $of   = $category->();
        my $ruled = sub {
            my ($answer) = @_;
            my $made = $type->();
            Koha::CirculationRules->set_rules(
                { branchcode => undef, categorycode => $of, itemtype => $made, rules => { article_requests => $answer } } )
                unless $answer eq '-';
            return $made;
        };
        my $id    = $record->( $ruled->($of_record) );
        my @items = map { $item->( $id, $ruled->($_) ) } @of_items;
        $fresh->();
        my $who    = $patron->($of);
        my $biblio = Koha::Biblios->find($id);
        say join "\t", 'may', $of_record, join( ' ', @of_items ) || 'none',
            $biblio->article_request_type($who) || '-', $biblio->can_article_request($who) ? 'yes' : 'no',
            join( ' ', map { $_->can_article_request($who) ? 'yes' : 'no' } @items ) || '-';
    };
    for my $answer (qw( - no yes bib_only item_only )) {
        $may->($answer);
        $may->( '-', $answer );
        $may->( 'yes', $answer );
        $may->( 'no', $answer );
    }
    $may->( '-', @$_ )
        for [qw( yes no )], [qw( - yes )], [qw( - no )], [qw( item_only yes )], [qw( bib_only item_only )],
        [qw( item_only bib_only )], [qw( no item_only )], [qw( no bib_only )], [qw( yes yes )];

    # How many: the requests a patron has, with their states, against a limit.
    my $ask = sub {
        my ( $who, %changed ) = @_;
        return Koha::ArticleRequest->new(
            {
                borrowernumber => $who->borrowernumber, biblionumber => $record->(), branchcode => $code,
                title          => 'Artigo ficticio', format => 'PHOTOCOPY', %changed,
            }
        );
    };
    my $limited = sub {
        my ( $branch, $of, $limit ) = @_;
        Koha::CirculationRules->set_rules(
            { branchcode => $branch, categorycode => $of, rules => { open_article_requests_limit => $limit } } );
        $fresh->();
    };
    say "# limit\tcase\tlimit\tmay ask";
    my $counted = sub {
        my ( $case, $limit, @states ) = @_;
        my $of = $category->();
        $limited->( undef, $of, $limit ) if defined $limit;
        my $who = $patron->($of);
        for (@states) {
            my ( $state, $days ) = split ' ';
            my $made = $ask->( $who, status => $state )->store;
            $dbh->do( q{UPDATE article_requests SET updated_on = NOW() - INTERVAL ? DAY WHERE id = ?}, {}, $days // 0, $made->id );
        }
        say join "\t", 'limit', $case, $limit // '-', $who->can_request_article ? 'yes' : 'no';
    };
    $counted->( 'no rule, three open', undef, ('REQUESTED') x 3 );
    $counted->( 'an empty rule',       '' );
    $counted->( 'the limit zero',      0 );
    $counted->( 'one, none asked',     1 );
    $counted->( "one, one $_", 1, $_ )
        for 'REQUESTED', 'PENDING', 'PROCESSING', 'COMPLETED', 'COMPLETED 1', 'CANCELED', 'REQUESTED 40';
    $counted->( 'two, one open and one completed today',     2, 'REQUESTED', 'COMPLETED' );
    $counted->( 'two, one open and one completed yesterday', 2, 'REQUESTED', 'COMPLETED 1' );
    $counted->( 'two, one open and one canceled',            2, 'PENDING',   'CANCELED' );

    # Whose branch the limit and the fee are of: the patron is of A, the desk of B, the copy is
    # picked up at C.
    say "# branch\trule of A\tof B\tof C\tof all\tmay ask at B\tthe fee at B\tmay ask with no desk\tthe fee with no desk";
    my $feed = sub {
        my ( $branch, $of, $fee ) = @_;
        Koha::CirculationRules->set_rules(
            { branchcode => $branch, categorycode => $of, rules => { article_request_fee => $fee } } );
        $fresh->();
    };
    for my $ruled ( [ 0, 9, 9, 9 ], [ 9, 0, 9, 9 ], [ 9, 9, 0, 9 ], [ 9, undef, 9, 0 ], [ undef, undef, undef, 0 ] ) {
        my $of = $category->();
        my @at = ( $code, $away, $third, undef );
        for my $place ( 0 .. 3 ) {
            next unless defined $ruled->[$place];
            $limited->( $at[$place], $of, $ruled->[$place] );
            $feed->( $at[$place], $of, $place + 1 );
        }
        my $who = $patron->($of);
        $desk->( $away, $staff );
        my @with = ( $who->can_request_article ? 'yes' : 'no', $who->article_request_fee );
        C4::Context->unset_userenv;
        my @without = ( $who->can_request_article ? 'yes' : 'no', $who->article_request_fee );
        $desk->( $code, $staff );
        say join "\t", 'branch', ( map { $_ // '-' } @$ruled ), @with, @without;
    }

    # What it costs, and what becomes of it.
    my $account = sub {
        my ($who) = @_;
        my @lines = $who->account->lines->search( {}, { order_by => 'accountlines_id' } )->as_list;
        return join( ', ', map {
            ( $_->debit_type_code // $_->credit_type_code ) . ' ' . sprintf( '%.2f', $_->amount ) . ' left '
                . sprintf( '%.2f', $_->amountoutstanding ) . ( $_->status ? ' ' . $_->status : '' )
                . ( $_->branchcode ? ' at ' . ( { $code => 'A', $away => 'B', $third => 'C' }->{ $_->branchcode } // '?' ) : '' )
        } @lines ) || '-';
    };
    my $letters = sub {
        my ($who) = @_;
        return join( ' ', map { $_->letter_code . '/' . $_->message_transport_type }
                Koha::Notice::Messages->search( { borrowernumber => $who->borrowernumber }, { order_by => 'message_id' } )->as_list ) || '-';
    };
    say "# step\tcase\tstate\taccount\tbalance\tletters";
    my $say = sub {
        my ( $case, $request, $who ) = @_;
        my $now = Koha::ArticleRequests->find( $request->id );
        say join "\t", 'step', $case, $now ? $now->status : 'gone', $account->($who), sprintf( '%.2f', $who->account->balance ),
            $letters->($who);
    };
    my $asked = sub {
        my ( $fee, %changed ) = @_;
        my $of = $category->();
        $feed->( undef, $of, $fee ) if defined $fee;
        my $who = $patron->($of);
        $desk->( $away, $staff );
        my $request = $ask->( $who, branchcode => $third, %changed )->request;
        return ( Koha::ArticleRequests->find( $request->id ), $who );
    };
    for my $fee ( undef, '', 0, '2.50' ) {
        my ( $request, $who ) = $asked->($fee);
        $say->( 'asked, fee ' . ( $fee // 'without a rule' ), $request, $who );
    }
    {
        my ( $request, $who ) = $asked->('2.50');
        $request->set_pending;
        $say->( 'pending', $request, $who );
        $request->process;
        $say->( 'processing', $request, $who );
        $request->complete;
        $say->( 'completed', $request, $who );
        $request->cancel( {} );
        $say->( 'canceled after completed', $request, $who );
    }
    # Koha may die in the middle of a cancellation: what it threw is told beside the case.
    my $cancel = sub {
        my ( $request, %with ) = @_;
        return eval { $request->cancel( {%with} ); 1 } ? '' : ', died: ' . ( ref $@ || 'error' );
    };
    my $paid = sub {
        my ( $who, $amount, $kind ) = @_;
        $who->account->pay( { amount => $amount, library_id => $code, interface => 'intranet', $kind ? ( type => $kind ) : () } );
    };
    {
        my ( $request, $who ) = $asked->('2.50');
        $request->cancel( { cancellation_reason => 'FICT', notes => 'Ficticio' } );
        $say->( 'canceled, nothing paid', $request, $who );
        for my $case ( [ 'paid whole', '2.50' ], [ 'paid in part', '1.00' ], [ 'forgiven', '2.50', 'WRITEOFF' ] ) {
            my ( $one, $of ) = $asked->('2.50');
            $paid->( $of, @$case[ 1 .. $#$case ] );
            my $died = $cancel->($one);
            $say->( "canceled, $case->[0]$died", $one, $of );
        }
        my ( $one, $of ) = $asked->('2.50');
        $paid->( $of, '2.50' );
        $of->account->lines->search( { credit_type_code => 'PAYMENT' } )->next->void( { interface => 'intranet', staff_id => $staff, branch => $code } );
        my $died = $cancel->($one);
        $say->( "canceled, the payment voided$died", $one, $of );
    }
    {
        my ( $request, $who ) = $asked->('2.50');
        $request->cancel( {} );
        my $died = $cancel->($request);
        $say->( "canceled twice$died", $request, $who );
        my ( $second, $of ) = $asked->('2.50');
        $second->complete;
        $second->process;
        $say->( 'processing after completed', $second, $of );
    }
    {
        my $of = $category->();
        $limited->( undef, $of, 0 );
        $feed->( undef, $of, '2.50' );
        my $who  = $patron->($of);
        my $done = eval { $ask->($who)->request; 1 };
        say join "\t", 'step', 'over the limit', $done ? 'asked' : 'refused: ' . ( ref $@ || 'error' ), $account->($who),
            sprintf( '%.2f', $who->account->balance ), $letters->($who);
        my $wrong = $patron->( $category->() );
        $done = eval { $ask->( $wrong, format => 'SCAN' )->request; 1 };
        say join "\t", 'step', 'a format not offered', $done ? 'asked' : 'refused: ' . ( ref $@ || 'error' ),
            $account->($wrong), sprintf( '%.2f', $wrong->account->balance ), $letters->($wrong);
    }
    {
        # A patron or a title that goes.
        my ( $request, $who ) = $asked->('2.50');
        my $item = $item->( $request->biblionumber, $type->() );
        $request->itemnumber( $item->itemnumber )->store;
        $item->delete;
        $say->( 'the Item is gone', $request, $who );
        Koha::Biblios->find( $request->biblionumber )->delete;
        $say->( 'the record is gone', $request, $who );
    }
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
