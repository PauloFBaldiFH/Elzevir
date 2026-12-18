#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's own code does when an order line is cancelled
# (docs/specs/acquisitions/orders.md, items 19 and 28): `cancelorder.pl`'s check of a line
# already cancelled, then `Koha::Acquisition::Order::cancel` with and without a reason
# and with `delete_biblio`, for a line whose Items are deleted, one whose Item is on loan,
# two lines of one record (the first refused for the other line, the second, ordered from
# a suggestion, deleting the record), and a line of a record with a subscription.
#
# A vendor, a budget, a fund, an open basket, bare records and Items (no search index
# sees them), a loan to the copy's sample patron, a suggestion and a subscription are
# inserted inside one transaction that is undone at the end, and the next ids are put
# back exactly where they were, so the copy keeps none of it. The script prints, per
# scenario, the line's status, whether it was cancelled today, its reason, the messages
# `cancel` left, the Items left, whether the record is still there and the suggestion's
# status; no patron data. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl orders_cancel.pl' > koha-order-cancel-oracle.tsv`.
use Modern::Perl;
use C4::Context;
use Koha::Acquisition::Order;
use Koha::Acquisition::Orders;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );

binmode STDOUT, ':encoding(UTF-8)';

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(
    aqbooksellers aqbudgetperiods aqbudgets aqbasket aqorders biblio biblioitems items issues
    suggestions subscription action_logs background_jobs zebraqueue message_queue
);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
my @out;
$schema->storage->txn_begin;
eval {
    my $today  = dt_from_string->ymd;
    my $branch = $dbh->selectrow_array(q{SELECT branchcode FROM branches ORDER BY branchcode LIMIT 1});
    my $patron = $dbh->selectrow_array(q{SELECT MIN(borrowernumber) FROM borrowers});
    $dbh->do(q{INSERT INTO aqbooksellers (name, active) VALUES ('Livraria Ficticia', 1)});
    my $vendor = $dbh->last_insert_id( undef, undef, 'aqbooksellers', 'id' );
    $dbh->do(
        q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate,
          budget_period_active, budget_period_description, budget_period_total)
          VALUES ('2027-01-01', '2027-12-31', 1, 'Ficticio', 1000)}
    );
    my $period = $dbh->last_insert_id( undef, undef, 'aqbudgetperiods', 'budget_period_id' );
    $dbh->do(
        q{INSERT INTO aqbudgets (budget_period_id, budget_code, budget_name, budget_amount)
          VALUES (?, 'LIV', 'Livros', 1000)}, undef, $period
    );
    my $fund = $dbh->last_insert_id( undef, undef, 'aqbudgets', 'budget_id' );
    $dbh->do( q{INSERT INTO aqbasket (basketname, booksellerid) VALUES ('Cesta ficticia', ?)}, undef, $vendor );
    my $basket = $dbh->last_insert_id( undef, undef, 'aqbasket', 'basketno' );

    my $record = sub {
        $dbh->do(q{INSERT INTO biblio (title, datecreated) VALUES ('Obra ficticia', '2027-01-02')});
        my $biblio = $dbh->last_insert_id( undef, undef, 'biblio', 'biblionumber' );
        $dbh->do( q{INSERT INTO biblioitems (biblionumber) VALUES (?)}, undef, $biblio );
        return $biblio;
    };
    my $line = sub {
        my ( $biblio, $copies ) = @_;
        my $order = Koha::Acquisition::Order->new(
            {
                basketno => $basket, biblionumber => $biblio, budget_id => $fund, quantity => 2,
                listprice => 10, rrp => 10, replacementprice => 10, ecost => 10, unitprice => 10,
                tax_rate_on_ordering => 0,
            }
        );
        $order->populate_with_prices_for_ordering();
        $order->store;
        my ($biblioitem) = $dbh->selectrow_array(
            q{SELECT biblioitemnumber FROM biblioitems WHERE biblionumber = ?}, undef, $biblio );
        my @items;
        for ( 1 .. $copies ) {
            $dbh->do(
                q{INSERT INTO items (biblionumber, biblioitemnumber, homebranch, holdingbranch,
                  notforloan) VALUES (?, ?, ?, ?, -1)}, undef, $biblio, $biblioitem, $branch, $branch
            );
            my $item = $dbh->last_insert_id( undef, undef, 'items', 'itemnumber' );
            $order->add_item($item);
            push @items, $item;
        }
        return ( $order->ordernumber, @items );
    };
    # As `cancelorder.pl`: a line already cancelled is refused, else it is cancelled.
    my $cancel = sub {
        my ( $scenario, $ordernumber, $reason, $delete ) = @_;
        my $order = Koha::Acquisition::Orders->find($ordernumber);
        if ( $order->datecancellationprinted ) {
            push @out, join "\t", $scenario, 'refused', 'error_order_already_cancelled';
            return;
        }
        my $biblio = $order->biblionumber;
        $order->cancel( { reason => $reason, delete_biblio => $delete } );
        my @messages = sort map { $_->message . ( $_->payload->{reason} ? ':' . $_->payload->{reason} : '' ) }
            @{ $order->object_messages };
        my $stored = $dbh->selectrow_hashref( q{SELECT * FROM aqorders WHERE ordernumber = ?}, undef, $ordernumber );
        # Koha keeps the line's `aqorders_items` rows; the Items left are those not deleted.
        my ($items) = $dbh->selectrow_array(
            q{SELECT COUNT(*) FROM items WHERE itemnumber IN
              (SELECT itemnumber FROM aqorders_items WHERE ordernumber = ?)}, undef, $ordernumber
        );
        my ($kept) = $dbh->selectrow_array( q{SELECT COUNT(*) FROM biblio WHERE biblionumber = ?}, undef, $biblio );
        push @out, join "\t", $scenario, 'status',   $stored->{orderstatus};
        push @out, join "\t", $scenario, 'today',    ( $stored->{datecancellationprinted} // '' ) eq $today ? 1 : 0;
        push @out, join "\t", $scenario, 'reason',   $stored->{cancellationreason} // '-';
        push @out, join "\t", $scenario, 'messages', @messages ? join( ',', @messages ) : '-';
        push @out, join "\t", $scenario, 'items',    $items;
        push @out, join "\t", $scenario, 'record',   $kept ? 'kept' : 'deleted';
    };

    # Two Items, both deleted; no record asked.
    my ($plain) = $line->( $record->(), 2 );
    $cancel->( 'plain', $plain, 'Esgotado', 0 );
    $cancel->( 'again', $plain, 'Esgotado', 0 );

    # One Item on loan stays, and keeps the record.
    my ( $lent, $on_loan ) = $line->( $record->(), 2 );
    $dbh->do(
        q{INSERT INTO issues (borrowernumber, itemnumber, date_due, branchcode, issuedate)
          VALUES (?, ?, '2027-02-01 23:59:00', ?, '2027-01-02 10:00:00')}, undef, $patron, $on_loan, $branch
    );
    $cancel->( 'loan', $lent, undef, 1 );

    # Two lines of one record: the first keeps it for the second, which then deletes it;
    # the second was ordered from a suggestion, which is accepted again.
    my $shared = $record->();
    my ($first)  = $line->( $shared, 0 );
    my ($second) = $line->( $shared, 0 );
    $dbh->do(
        q{INSERT INTO suggestions (suggestedby, title, STATUS, biblionumber, suggesteddate)
          VALUES (?, 'Obra ficticia', 'ORDERED', ?, '2027-01-02')}, undef, $patron, $shared
    );
    my $suggestion = $dbh->last_insert_id( undef, undef, 'suggestions', 'suggestionid' );
    $cancel->( 'other_line', $first, undef, 1 );
    $cancel->( 'last_line', $second, undef, 1 );
    my ($status) = $dbh->selectrow_array( q{SELECT STATUS FROM suggestions WHERE suggestionid = ?}, undef, $suggestion );
    push @out, join "\t", 'last_line', 'suggestion', $status;

    # A record with a subscription stays.
    my $serial = $record->();
    $dbh->do( q{INSERT INTO subscription (biblionumber, startdate) VALUES (?, '2027-01-01')}, undef, $serial );
    my ($subscribed) = $line->( $serial, 0 );
    $cancel->( 'subscription', $subscribed, undef, 1 );
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
say for @out;
