#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# What Koha writes as the EDIFACT order of a basket, and what it does to the order lines when the
# vendor answers (evolution roadmap item W7-07, parts 3 and 4).
#
# The preferences are given to this process only. Every row is inserted inside one transaction
# that is undone at the end, so none is kept; only the next ids move on. Nothing is sent: the
# order is written to text and no account has an address, no index is updated and no background
# job is queued. Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on
# its standard input. Every name and number is invented.
use Modern::Perl;
use utf8;
use C4::Context;
use Koha::Acquisition::Order;
use Koha::Acquisition::Orders;
use Koha::Biblio;
use Koha::Biblioitem;
use Koha::Database;
use Koha::EDI ();
use Koha::Edifact::Order;
use Koha::Item;

binmode STDOUT, ':encoding(UTF-8)';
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
my %preference = ( EdifactLSQ => 'location', EdifactLSL => 'ccode', 'item-level_itypes' => 1 );
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;
say "# Koha " . C4::Context->preference('Version') . ', tools/koha-parity/edifact_order.pl';

$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICTEDI', 'Biblioteca Ficticia')});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICTEDT', 'Ficticio')});
    my $insert = sub { $dbh->do(@_); return $dbh->last_insert_id( undef, undef, undef, undef ) };
    my $vendor = $insert->(q{INSERT INTO aqbooksellers (name, active) VALUES ('Livraria Ficticia', 1)});
    my $period = $insert->(
        q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate, budget_period_active, budget_period_description)
          VALUES ('2027-01-01', '2027-12-31', 1, 'Ficticio')}
    );
    my $fund = $insert->(
        q{INSERT INTO aqbudgets (budget_code, budget_name, budget_amount, budget_period_id) VALUES ('FIC+27', 'Ficcao', 1000, ?)}, {}, $period
    );
    my $account = $schema->resultset('VendorEdiAccount')->create(
        { description => 'Ficticio', vendor_id => $vendor, san => '7890000000017', id_code_qualifier => '14', po_is_basketname => 0 }
    )->get_from_storage;
    my $ean = $schema->resultset('EdifactEan')->create( { description => 'Ficticio', ean => '7890000000024', id_code_qualifier => '14' } );
    my $title = sub {
        my (%of) = @_;
        my $biblio = Koha::Biblio->new( { title => $of{title}, author => $of{author}, frameworkcode => q{}, datecreated => '2027-01-05' } )->store;
        my $item = Koha::Biblioitem->new(
            {
                biblionumber    => $biblio->biblionumber, isbn => $of{isbn}, itemtype => 'FICTEDT',
                publishercode   => $of{publisher},        publicationyear => $of{year}, cn_class => $of{class},
            }
        )->store;
        return ( $biblio->biblionumber, $item->biblioitemnumber );
    };
    my $basket = sub {
        my ( $name, $when ) = @_;
        return $insert->(
            q{INSERT INTO aqbasket (booksellerid, basketname, creationdate, closedate, deliveryplace, create_items) VALUES (?, ?, '2027-01-05', '2027-01-06', 'FICTEDI', ?)},
            {}, $vendor, $name, $when
        );
    };
    my %name;
    my $line = sub {
        my ( $basketno, $name, $biblionumber, %of ) = @_;
        my $order = Koha::Acquisition::Order->new(
            { basketno => $basketno, biblionumber => $biblionumber, budget_id => $fund, orderstatus => 'ordered', %of }
        )->store;
        $name{ $order->ordernumber } = $name;
        return $order;
    };
    my $written = sub {
        my ( $case, $basketno ) = @_;
        my @lines = $schema->resultset('Aqorder')->search( { basketno => $basketno }, { order_by => 'ordernumber' } )->all;
        my $order = Koha::Edifact::Order->new( { orderlines => \@lines, vendor => $account, ean => $ean } );
        my $text  = $order->encode;
        my $file  = $order->filename;
        $file =~ s/$basketno/BASKET/;
        $file =~ s/\d{4,}/NUMBER/g;
        say join "\t", $case, 'file', $file;
        for my $segment ( $text =~ m/\G((?:[?].|[^?'])*')/gs ) {
            $segment =~ s/^(UNB\+.*\+)\d{6}:\d{4}\+\d{14}\+/$1DAY:HOUR+INTERCHANGE+/;
            $segment =~ s/^(UN[HT]\+(?:\d+\+)?)ME\d{12}/$1MESSAGE/;
            $segment =~ s/^(UNZ\+1\+)\d{14}/$1INTERCHANGE/;
            $segment =~ s/^(DTM\+137:)\d{8}/$1DAY/;
            $segment =~ s/^(BGM\+220\+)0*$basketno\+/$1BASKET+/;
            $segment =~ s/^(RFF\+LI:)(\d+)/$1$name{$2}/;
            say join "\t", $case, 'segment', $segment;
        }
    };

    my ( $long, $long_item ) = $title->(
        title  => q{D'água: o que há de ficção + história? Um título inventado que passa de setenta letras para ser cortado},
        author => 'Inventada, Ana', publisher => 'Editora Fictícia', year => '2026', isbn => '9780000000026', class => '869.3'
    );
    my ($bare) = $title->( title => 'Sem número' );
    my $first = $basket->( 'Ficcao 2027', 'ordering' );
    my $made  = $line->( $first, 'A', $long, quantity => 2, listprice => 20, order_vendornote => q{Capa dura: sim? É d'água + sal} );
    for my $number ( 1, 2 ) {
        my $item = Koha::Item->new(
            {
                biblionumber => $long, biblioitemnumber => $long_item, homebranch => 'FICTEDI', holdingbranch => 'FICTEDI', itype => 'FICTEDT',
                ( $number == 1 ? ( itemcallnumber => '869.3 I62d', location => 'EST:A', ccode => 'FICC' ) : () ),
            }
        )->store;
        $dbh->do( q{INSERT INTO aqorders_items (ordernumber, itemnumber) VALUES (?, ?)}, {}, $made->ordernumber, $item->itemnumber );
    }
    $line->( $first, 'B', $bare, quantity => 1, listprice => 0 );
    $written->( 'ordering', $first );

    my $second = $basket->( 'Ficcao 2028', 'receiving' );
    my @answered = map { $line->( $second, $_->[0], $long, quantity => 2, listprice => 7.5, orderstatus => $_->[1] ) }
        [ 'C', 'ordered' ], [ 'D', 'ordered' ], [ 'E', 'ordered' ], [ 'F', 'ordered' ], [ 'G', 'partial' ];
    $written->( 'receiving', $second );

    # The answers: in stock on a day, cancelled as out of print, accepted with nothing said, a
    # change with a code of no list, and cancelled with no reason.
    my @said = (
        "LIN+1+5'DTM+44:20270301:102'FTX+LIN++IB:8B:28'", "LIN+2+2'FTX+LIN++OP:8B:28'", "LIN+3+5'",
        "LIN+4+3'FTX+LIN++ZZ:8B:28'",                     "LIN+5+2'",
    );
    my $body = join q{}, map { $said[$_] . 'RFF+LI:' . $answered[$_]->ordernumber . q{'} } 0 .. $#said;
    my $raw =
          "UNA:+.? 'UNB+UNOC:3+7890000000017:14+7890000000024:14+270110:1200+77'UNH+1+ORDRSP:D:96A:UN:EAN005'BGM+231+77+4'"
        . $body
        . "UNS+S'CNT+2:5'UNT+20+1'UNZ+1+77'";
    my $message = $schema->resultset('EdifactMessage')->create(
        {
            message_type => 'ORDRSP', transfer_date => '2027-01-10', vendor_id => $vendor, edi_acct => $account->id,
            status       => 'new',    filename => 'ficticio.ceo', raw_msg => $raw
        }
    );
    Koha::EDI::process_ordrsp($message);
    for my $order (@answered) {
        my $now = Koha::Acquisition::Orders->find( $order->ordernumber );
        say join "\t", 'response', $name{ $order->ordernumber },
            join '|', map { "$_=" . ( $now->$_ // 'NULL' ) } qw( orderstatus cancellationreason suppliers_report quantity );
    }
};
my $error = $@;
$schema->storage->txn_rollback;
say "# error: $error" if $error;
my ($left) = $dbh->selectrow_array(q{SELECT COUNT(*) FROM branches WHERE branchcode = 'FICTEDI'});
say "# rows left: $left";
