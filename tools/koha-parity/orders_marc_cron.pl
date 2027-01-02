#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does by itself with a fictional MARC file of a vendor
# (docs/specs/acquisitions/order-files.md): the rows its page of accounts leaves in
# `marc_order_accounts`, whether an account takes a file (`match_file_to_account`), and the
# basket, the lines and the Items that `misc/cronjobs/marc_ordering_process.pl` makes of it
# (`create_order_lines_from_file` with the agent `cron`).
#
# The two preferences of the fields are given to this process only, through Koha's
# `OVERRIDE_SYSPREF_` variables. Everything is inserted inside one transaction that is undone at
# the end, and the next ids are put back where they were. The search engine is told nothing, no
# job is queued, and the file is one in a folder of its own under /tmp, removed at the end.
# No patron is read. Run it on the disposable oracle only, inside `koha-shell <instance>`, with
# `perl orders_marc_cron.pl koha-marc-order.xml`.
use Modern::Perl;

BEGIN {
    $ENV{OVERRIDE_SYSPREF_MarcFieldsToOrder} = join "\n",
        'price: 947$a|947$c', 'replacementprice: 947$r', 'quantity: 969$q', 'budget_code: 947$f',
        'discount: 947$d';
    $ENV{OVERRIDE_SYSPREF_MarcItemFieldsToOrder} = join "\n",
        'homebranch: 975$a', 'holdingbranch: 975$b', 'itype: 975$y', 'loc: 975$c',
        'ccode: 975$8', 'itemcallnumber: 975$o', 'barcode: 975$x', 'copyno: 975$t',
        'price: 975$p', 'quantity: 975$q', 'budget_code: 975$f';
    $ENV{OVERRIDE_SYSPREF_AcqCreateItem} = 'ordering';
}
use Koha::Script -cron;
use C4::Context;
use File::Temp qw( tempdir );
use Koha::Database;
use Koha::MarcOrder;
use Koha::MarcOrderAccount;
use Koha::MarcOrderAccounts;
use Koha::BackgroundJob;
use Koha::SearchEngine::Zebra::Indexer;
use Koha::SearchEngine::Elasticsearch::Indexer;
{
    no warnings qw( redefine once );
    *Koha::BackgroundJob::enqueue                                = sub { return };
    *Koha::SearchEngine::Zebra::Indexer::index_records           = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records   = sub { return };
}
$SIG{__WARN__} = sub { };
binmode STDOUT, ':encoding(UTF-8)';

my $file = shift or die "usage: $0 koha-marc-order.xml\n";
my $text = do { local $/; open my $in, '<:raw', $file or die $!; <$in> };
# The first four records, and the whole file, whose last record repeats one field and not another.
my $start = rindex $text, '<record>';
my $four  = substr( $text, 0, $start ) . '</collection>';
my $three = substr( $four, 0, rindex( $four, '<record>' ) ) . '</collection>';
# The first record and the one with the uneven fields.
my $uneven = substr( $text, 0, index( $text, '</record>' ) + 9 ) . substr( $text, $start );
# Each run has a barcode of its own.
my $number = 2;
my $fresh  = sub { my ($bytes) = @_; $number++; $bytes =~ s/FICT0002/FICT000$number/g; return $bytes };
my $dir   = tempdir( CLEANUP => 1 );
my $put   = sub {
    my ( $name, $bytes ) = @_;
    open my $out, '>:raw', "$dir/$name" or die $!;
    print {$out} $bytes;
    close $out;
    return ( filename => $name, filepath => "$dir/$name" );
};

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(
    aqbooksellers aqbudgetperiods aqbudgets aqbasket aqorders biblio biblioitems biblio_metadata
    items import_batches import_records authorised_values action_logs zebraqueue background_jobs
    marc_order_accounts
);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/orders_marc_cron.pl';
my $cell = sub { defined $_[0] ? "'$_[0]'" : 'NULL' };
$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('BIBA', 'Biblioteca A'), ('BIBB', 'Biblioteca B')});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('LIVRO', 'Livro')});
    $dbh->do( q{INSERT INTO authorised_values (category, authorised_value, lib)
          VALUES ('LOC', 'ACERVO', 'Acervo'), ('CCODE', 'FICT', 'Ficticia')} );
    $dbh->do( q{INSERT INTO aqbooksellers (name, active, listincgst, invoiceincgst, tax_rate, discount)
          VALUES ('Livraria Ficticia', 1, 0, 0, 0.05, 10)} );
    my $vendor = $dbh->last_insert_id( undef, undef, 'aqbooksellers', 'id' );
    $dbh->do( q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate,
          budget_period_active, budget_period_description, budget_period_total)
          VALUES ('2027-01-01', '2027-12-31', 1, 'Ficticio', 1000)} );
    my $period = $dbh->last_insert_id( undef, undef, 'aqbudgetperiods', 'budget_period_id' );
    my %fund;
    for my $code (qw( LIV INF )) {
        $dbh->do( q{INSERT INTO aqbudgets (budget_period_id, budget_code, budget_name, budget_amount)
              VALUES (?, ?, ?, 500)}, undef, $period, $code, $code );
        $fund{$code} = $dbh->last_insert_id( undef, undef, 'aqbudgets', 'budget_id' );
    }
    my %code = reverse %fund;

    # As admin/marc_order_accounts.pl saves them: what is not filled in comes as an empty text.
    say "# account\tcase\tthe columns of marc_order_accounts, but the id";
    my $account = sub {
        my ( $case, %said ) = @_;
        my $one = Koha::MarcOrderAccount->new(
            {
                description        => "Ficticio $case", vendor_id => $vendor, budget_id => $fund{LIV},
                download_directory => '/tmp/ficticio',  matcher_id => '', overlay_action => 'replace',
                nomatch_action     => 'create_new',     parse_items => 1, item_action => 'always_add',
                record_type        => 'biblio',         encoding => 'UTF-8', match_field => '',
                match_value        => '',               basket_name_field => '', %said
            }
        );
        my $kept = eval { $one->store; 1 };
        if ( !$kept ) {
            my ($why) = "$@" =~ /(matcher_id|Incorrect integer|Invalid parameter)/;
            say join "\t", 'account', $case, 'refused: ' . ( $why // ref $@ );
            return;
        }
        my $row = $dbh->selectrow_hashref( 'SELECT * FROM marc_order_accounts WHERE id = ?', undef, $one->id );
        $row->{vendor_id} = 'the vendor' if $row->{vendor_id};
        $row->{budget_id} = $code{ $row->{budget_id} } if $row->{budget_id};
        say join "\t", 'account', $case, join ' ', map { "$_=" . $cell->( $row->{$_} ) } sort grep { $_ ne 'id' } keys %$row;
        return $one;
    };
    $account->('as the page saves it');
    my %plain = ( matcher_id => undef );
    my $all  = $account->( 'all files', %plain );
    my $this = $account->( 'of a value', %plain, match_field => '245$a', match_value => do { my $said = "Romance fict\x{ed}cio"; utf8::upgrade($said); $said } );
    my $that = $account->( 'of another', %plain, match_field => '245$a', match_value => 'Guia' );
    my $none = $account->( 'of a field with no value', %plain, match_field => '999$z', match_value => 'X' );
    my $name = $account->( 'with a name', %plain, basket_name_field => '947$f' );
    my $gone = $account->( 'with no name there', %plain, basket_name_field => '999$z' );

    say "# takes\tcase\twhether the account takes the file";
    my %sent = $put->( 'ficticio.marcxml', $four );
    for my $one ( [ 'of a value', $this ], [ 'of another', $that ], [ 'of a field with no value', $none ] ) {
        my $takes = Koha::MarcOrder->match_file_to_account( { %sent, profile => Koha::MarcOrderAccounts->find( $one->[1]->id ), agent => 'cron' } );
        say join "\t", 'takes', $one->[0], $takes ? 1 : 0;
    }

    my $run = sub {
        my ( $case, $profile, %of ) = @_;
        my $before = $dbh->selectrow_array('SELECT COALESCE(MAX(basketno), 0) FROM aqbasket');
        my $result = Koha::MarcOrder->create_order_lines_from_file( { %of, profile => $profile, agent => 'cron' } );
        my ($why) = ( $result->{error} // '' ) =~ /^(Invalid number of fields detected|Cannot insert order: Mandatory parameter \w+ is missing)/;
        say join "\t", 'run', $case, $result->{success} ? 'well' : 'failed: ' . ( $why // 'other' );
        my $baskets = $dbh->selectall_arrayref( 'SELECT * FROM aqbasket WHERE basketno > ? ORDER BY basketno', { Slice => {} }, $before );
        for my $basket (@$baskets) {
            say join "\t", 'basket', $case, join ' ', map { "$_=" . $cell->( $basket->{$_} ) }
                qw( basketname closedate authorisedby branch create_items is_standing note booksellernote );
            my $lines = $dbh->selectall_arrayref(
                q{SELECT o.*, b.title FROM aqorders o JOIN biblio b USING (biblionumber) WHERE o.basketno = ?
                  ORDER BY b.biblionumber, o.budget_id}, { Slice => {} }, $basket->{basketno} );
            for my $line (@$lines) {
                say join "\t", 'line', $case, $line->{title}, $code{ $line->{budget_id} } // '?', join ' ',
                    map { "$_=" . $cell->( $line->{$_} ) }
                    qw( quantity listprice discount uncertainprice replacementprice rrp_tax_included ecost_tax_included unitprice_tax_excluded currency orderstatus );
                my $items = $dbh->selectall_arrayref(
                    q{SELECT i.* FROM items i JOIN aqorders_items o USING (itemnumber) WHERE o.ordernumber = ?
                      ORDER BY i.itemnumber}, { Slice => {} }, $line->{ordernumber} );
                for my $item (@$items) {
                    say join "\t", 'item', $case, $line->{title}, $code{ $line->{budget_id} } // '?', join ' ',
                        map { "$_=" . $cell->( $item->{$_} ) }
                        qw( homebranch holdingbranch itype location ccode itemcallnumber copynumber barcode price );
                }
            }
        }
    };
    say "# run\tcase\thow it went; then the basket, its lines and their Items";
    $run->( 'four records', $all, %sent );
    $run->( 'three records', $all, $put->( 'ficticio-3.marcxml', $fresh->($three) ) );
    $run->( 'a name',       $name, $put->( 'ficticio-4.marcxml', $fresh->($three) ) );
    $run->( 'no name',      $gone, $put->( 'ficticio-' . ( 'x' x 50 ) . '.marcxml', $fresh->($three) ) );
    $run->( 'uneven',       $all,  $put->( 'ficticio-5.marcxml', $fresh->($uneven) ) );
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for grep { $next{$_} } @counted;
die $failure if $failure;
