#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the rows Koha leaves for what the switch reads (evolution roadmap items W7-10, part 2,
# and W7-11): `article_requests` in each status with the line of its charge, `desks`, and the desk
# of a hold in `reserves` and `old_reserves`.
#
# The preferences are given to this process only. Every row is inserted inside one transaction that
# is undone at the end, letters included, so none is kept and none is ever sent; only the next ids
# move on. The patrons are fictional and have no address, no index is updated and no background job
# is queued. Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Reserves;
use Koha::ArticleRequest;
use Koha::ArticleRequests;
use Koha::CirculationRules;
use Koha::Database;
use Koha::Desk;
use Koha::Desks;
use Koha::Hold;
use Koha::Holds;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my ( $code, $away ) = ( 'FICTSWA', 'FICTSWB' );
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
    ArticleRequests        => 1, ArticleRequestsSupportedFormats => 'PHOTOCOPY|SCAN', UseCirculationDesks => 1,
    RealTimeHoldsQueue     => 0, 'item-level_itypes' => 1, ReservesMaxPickUpDelay => 7,
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;
say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/copies_and_desks_switch.pl";

# A cell as it is stored: NULL, the text with its breaks told, and the day as `today`.
my ( $today ) = $dbh->selectrow_array('SELECT CURDATE()');
my $cell = sub {
    my ($value) = @_;
    return 'NULL' unless defined $value;
    $value =~ s/\r/\\r/g;
    $value =~ s/\n/\\n/g;
    $value =~ s/^\Q$today\E( \d\d:\d\d:\d\d)?$/$1 ? 'now' : 'today'/e;
    return "'$value'";
};

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ ) for $code, $away;
    $dbh->do(q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod) VALUES ('FICTSWC', 'Ficticia', 'A', 12)});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICTSWT', 'Ficticio')});
    my $number = 0;
    my $patron = sub {
        $number++;
        return Koha::Patron->new(
            { categorycode => 'FICTSWC', branchcode => $code, surname => 'Ficticio', cardnumber => "$code$number", dateexpiry => '2099-12-31' }
        )->store->get_from_storage;
    };
    my $item = sub {
        $number++;
        my $id = ( AddBiblio( MARC::Record->new, '' ) )[0];
        return Koha::Item->new(
            { biblionumber => $id, homebranch => $code, holdingbranch => $code, itype => 'FICTSWT', barcode => "$code$number" }
        )->store->get_from_storage;
    };
    my $staff = $patron->()->borrowernumber;
    C4::Context->set_userenv( $staff, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        { categorycode => 'FICTSWC', branchcode => undef, rules => { open_article_requests_limit => 99 } } );
    Koha::CirculationRules->set_rules( { categorycode => 'FICTSWC', branchcode => undef, rules => { article_request_fee => '2.50' } } );

    say "# copy\tcase\tthe columns of article_requests, but the ids\tdebit_id";
    say "# charge\tcase\tthe columns of its line\tcreated_on is the date of the line";
    my @columns = qw( title author volume issue date pages chapters patron_notes status notes format urls cancellation_reason toc_request created_on updated_on );
    my $row = sub {
        my ( $case, $id ) = @_;
        my $one = $dbh->selectrow_hashref( 'SELECT * FROM article_requests WHERE id = ?', {}, $id );
        say join "\t", 'copy', $case, join( ' ', map { "$_=" . $cell->( $one->{$_} ) } @columns ), defined $one->{debit_id} ? 'yes' : 'NULL';
        return unless defined $one->{debit_id};
        my $line = $dbh->selectrow_hashref( 'SELECT * FROM accountlines WHERE accountlines_id = ?', {}, $one->{debit_id} );
        say join "\t", 'charge', $case,
            join( ' ', map { "$_=" . $cell->( $line->{$_} ) } qw( debit_type_code amount amountoutstanding status description note branchcode interface ) ),
            $line->{date} eq $one->{created_on} ? 'yes' : 'no';
    };
    my $ask = sub {
        my (%changed) = @_;
        my $of = $item->();
        my $request = Koha::ArticleRequest->new(
            { borrowernumber => $patron->()->borrowernumber, biblionumber => $of->biblionumber, branchcode => $code, format => 'PHOTOCOPY', %changed }
        )->request;
        return Koha::ArticleRequests->find( $request->id );
    };
    my $plain = $ask->();
    $row->( 'asked with nothing said', $plain->id );
    my $full = $ask->(
        title => 'Um artigo', author => 'Ficticia, A.', volume => '3', issue => '2', date => '1999', pages => '10-20', chapters => '4',
        patron_notes => "Uma linha\nOutra", format => 'SCAN', toc_request => 1
    );
    $row->( 'asked with everything', $full->id );
    $full->set_pending;
    $row->( 'pending', $full->id );
    $full->process;
    $row->( 'processing', $full->id );
    $full->urls("https://a.example/1\nhttps://a.example/2")->store;
    $full->complete;
    $row->( 'completed', $full->id );
    $plain->cancel( { cancellation_reason => 'FICT', notes => 'Porque sim' } );
    $row->( 'canceled', $plain->id );
    say join "\t", 'reasons',
        join ' ', map { $cell->( $_->[0] ) . '=' . $cell->( $_->[1] ) }
        @{ $dbh->selectall_arrayref(q{SELECT authorised_value, lib FROM authorised_values WHERE category = 'AR_CANCELLATION' ORDER BY id}) };

    say "# desk\tname\tof branch";
    my %desk = map { $_->[0] => Koha::Desk->new( { desk_name => $_->[1], branchcode => $_->[2] } )->store->desk_id }
        ( [ 'a', 'Terreo', $code ], [ 'same', 'Terreo', $code ], [ 'b', 'Andar', $away ], [ 'gone', 'Some', $code ], [ 'blank', '', $code ] );
    my %name = reverse %desk;
    say join "\t", 'desk', $cell->( $_->{desk_name} ), $_->{branchcode} eq $code ? 'A' : 'B'
        for @{ $dbh->selectall_arrayref( 'SELECT * FROM desks WHERE branchcode IN (?, ?) ORDER BY desk_id', { Slice => {} }, $code, $away ) };
    say "# hold\tcase\ttable\tfound\tpickup\tdesk";
    my $hold = sub {
        my $of = $item->();
        my $id = C4::Reserves::AddReserve(
            { branchcode => $code, borrowernumber => $patron->()->borrowernumber, biblionumber => $of->biblionumber, itemnumber => $of->itemnumber, priority => 1 } );
        return Koha::Holds->find($id);
    };
    my $tell = sub {
        my ( $case, $id ) = @_;
        for my $table (qw( reserves old_reserves )) {
            my $one = $dbh->selectrow_hashref( "SELECT * FROM $table WHERE reserve_id = ?", {}, $id ) or next;
            say join "\t", 'hold', $case, $table, $cell->( $one->{found} ), $one->{branchcode} eq $code ? 'A' : 'B',
                defined $one->{desk_id} ? ( $name{ $one->{desk_id} } // '?' ) : 'NULL';
        }
    };
    my %made = map { $_ => $hold->() } qw( queue a b none gone transit done cancelled );
    $made{$_}->set_waiting( $desk{$_} )     for qw( a b gone );
    $made{none}->set_waiting;
    $made{$_}->set_waiting( $desk{a} )      for qw( transit done cancelled );
    $made{transit}->set_transfer;
    $made{done}->fill;
    $made{cancelled}->cancel;
    Koha::Desks->find( $desk{gone} )->delete;
    $tell->( $_, $made{$_}->reserve_id ) for qw( queue a b none gone transit done cancelled );
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
