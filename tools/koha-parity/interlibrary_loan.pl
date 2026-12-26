#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's circulation does with the Item of an interlibrary request
# (`C4::Circulation::AddIssue`, `AddRenewal`, `AddReturn`) and what its limits of requests
# count (`Koha::ILL::Request::check_limits`), for the evolution roadmap item W6-03
# (docs/specs/circulation/interlibrary-loan.md), in
# `crates/elzevir-domain/tests/data/koha-interlibrary-loan-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so none is written. Fictional branches, categories, Item types, rules, patrons,
# records, Items and requests are inserted inside one transaction that is undone at the end,
# and the next ids are put back. Nothing is sent: jobs, the index and the notices of a
# request are cut off, and no backend is loaded. It prints tab-separated lines:
#   due <case> <days from today to the due date, and its time>
#   returned <case> <the state of each request after the check-in, in the order they were made>
#   limit <method> <limit> <state of the one request there is> <year it was placed> <may another be asked>
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddRenewal AddReturn );
use C4::Context;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::ILL::Request;
use Koha::ILL::Request::Config;
use Koha::ILL::Requests;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my ( $code, $other ) = qw( FICTILLA FICTILLB );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
{
    no warnings qw( redefine once );
    require Koha::BackgroundJob;
    require Koha::SearchEngine::Indexer;
    *Koha::BackgroundJob::enqueue          = sub { return };
    *C4::Biblio::ModZebra                  = sub { return };
    *C4::Circulation::SendCirculationAlert = sub { return };
    *Koha::ILL::Request::send_staff_notice  = sub { return };
    *Koha::ILL::Request::send_patron_notice = sub { return };
}
my %prefs = (
    SearchEngine => 'Zebra', RealTimeHoldsQueue => 0, ILLModule => 1, CirculateILL => 1, IllLog => 0,
    useDaysMode  => 'Calendar', ReturnBeforeExpiry => 0, ManualRenewalPeriodBase => 'date_due', UseRecalls => 0,
);
$ENV{"OVERRIDE_SYSPREF_$_"} = $prefs{$_} for keys %prefs;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/interlibrary_loan.pl';

my @counted = qw(
    borrowers biblio biblioitems biblio_metadata items statistics action_logs message_queue accountlines
    circulation_rules illrequests zebraqueue checkout_renewals
);
my %next = map {
    $_ => $dbh->selectrow_array(
        'SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?', {}, $_
    )
} @counted, 'issues';

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod) VALUES (?, 'Ficticia', 'A', 12)},
        {}, $_
    ) for $code, $other;
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => $code, itemtype => $code,
            rules      => { renewalsallowed => 5, issuelength => 14, renewalperiod => 7, lengthunit => 'days' },
        }
    );
    my $new_patron = sub {
        my ($card) = @_;
        return Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $card,
                dateexpiry   => '2099-12-31',
            }
        )->store;
    };
    my ( $patron, $another ) = map { $new_patron->($_) } $code, $other;
    my $made     = 0;
    my $new_item = sub {
        my ($biblionumber) = @_;
        ($biblionumber) = AddBiblio( MARC::Record->new, '' ) unless $biblionumber;
        return Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => 'FICTILL' . ++$made,
            }
        )->store;
    };
    my $ask = sub {
        my (%fields) = @_;
        my $due = delete $fields{due};
        $fields{due_date} = dt_from_string->add( days => $due )->ymd if defined $due;
        my %row = ( branchcode => $code, status => 'REQ', placed => dt_from_string->ymd, %fields );
        my @names = sort keys %row;
        $dbh->do( 'INSERT INTO illrequests (' . join( ',', @names ) . ') VALUES (' . join( ',', map { '?' } @names ) . ')',
            {}, @row{@names} );
        return $dbh->last_insert_id( undef, undef, 'illrequests', undef );
    };
    my $days = sub {
        my ($item) = @_;
        my $due = dt_from_string( Koha::Checkouts->find( { itemnumber => $item->itemnumber } )->date_due );
        return ( $due->delta_days(dt_from_string)->in_units('days') * ( $due->ymd lt dt_from_string->ymd ? -1 : 1 ) ) . $due->strftime(' %H:%M');
    };
    my $say = sub { say join "\t", @_ };

    # The due date. The policy gives 14 days.
    my $lend = sub {
        my ( $case, $requests, %how ) = @_;
        my $item = $new_item->();
        for my $request (@$requests) {
            $ask->( borrowernumber => $patron->borrowernumber, biblio_id => $item->biblionumber, %$request );
        }
        local $ENV{OVERRIDE_SYSPREF_ILLModule} = 0 if $how{off};
        my @chosen = $how{chosen} ? dt_from_string->add( days => $how{chosen} ) : ();
        AddIssue( $patron, $item->barcode, @chosen );
        $say->( 'due', $case, $days->($item) );
        return $item;
    };
    $lend->( 'no request',                              [] );
    $lend->( 'a request with no due date',              [ {} ] );
    my $short = $lend->( 'due before the policy',       [ { due => 5 } ] );
    my $long = $lend->( 'due after the policy',         [ { due => 40 } ] );
    $lend->( 'due yesterday',                           [ { due => -1 } ] );
    $lend->( 'the desk chooses 3 days, the request 5',  [ { due => 5 } ], chosen => 3 );
    $lend->( 'the desk chooses 9 days, the request 5',  [ { due => 5 } ], chosen => 9 );
    $lend->( 'a completed request',                     [ { due => 5, completed => dt_from_string->ymd } ] );
    $lend->( 'a cancelled request',                     [ { due => 5, status => 'CANCREQ' } ] );
    $lend->( 'the request of another patron',           [ { due => 5, borrowernumber => $another->borrowernumber } ] );
    $lend->( 'two requests, 5 days then 8',             [ { due => 5 }, { due => 8 } ] );
    $lend->( 'two requests, 8 days then 5',             [ { due => 8 }, { due => 5 } ] );
    $lend->( 'the module is off',                       [ { due => 5 } ], off => 1 );
    for my $renewed ( [ 'renewed once, the request 5', $short ], [ 'renewed once, the request 40', $long ] ) {
        AddRenewal( { borrowernumber => $patron->borrowernumber, itemnumber => $renewed->[1]->itemnumber, branch => $code } );
        $say->( 'due', $renewed->[0], $days->( $renewed->[1] ) );
    }

    # The check-in.
    my $return = sub {
        my ( $case, $requests, %how ) = @_;
        my $item = $new_item->();
        my @asked = map { $ask->( borrowernumber => $patron->borrowernumber, biblio_id => $item->biblionumber, %$_ ) } @$requests;
        $item = $new_item->( $item->biblionumber ) if $how{second};
        AddIssue( $patron, $item->barcode ) unless $how{shelf};
        local $ENV{OVERRIDE_SYSPREF_CirculateILL} = 0 if $how{off};
        AddReturn( $item->barcode, $code );
        $say->( 'returned', $case, join ' ', map { Koha::ILL::Requests->find($_)->get_column('status') } @asked );
    };
    $return->( 'one request',                         [ { status => 'CHK' } ] );
    $return->( 'two requests, the second lent',       [ { status => 'REQ' }, { status => 'CHK' } ] );
    $return->( 'a completed one, then the one lent',  [ { status => 'COMP', completed => dt_from_string->ymd }, { status => 'CHK' } ] );
    $return->( 'the request of another patron',       [ { status => 'REQ', borrowernumber => $another->borrowernumber } ] );
    $return->( 'another Item of the record',          [ { status => 'CHK' } ], second => 1 );
    $return->( 'the Item was not lent',               [ { status => 'CHK' } ], shelf => 1 );
    $return->( 'CirculateILL off',                    [ { status => 'CHK' } ], off => 1 );

    # The limits, with one request of the patron and none, by category and by branch.
    my $year = dt_from_string->year;
    $dbh->do('DELETE FROM illrequests WHERE branchcode = ?', {}, $code );
    my $limit = sub {
        my ( $by, $method, $count, $status, $placed ) = @_;
        my $id     = $status ? $ask->( borrowernumber => $patron->borrowernumber, status => $status, placed => "$placed-01-01" ) : undef;
        my $config = Koha::ILL::Request::Config->new;
        my $rule   = { count => $count, method => $method };
        $config->limits( { $by => { $code => $rule } } );
        my $request = Koha::ILL::Request->new;
        $request->_config($config);
        my $may = $request->check_limits( { patron => $patron, librarycode => $code } );
        $say->( 'limit', $by eq 'brw_cat' ? 'category' : 'branch', $method, $count, $status // '-',
            !$status ? '-' : $placed == $year ? 'this year' : 'last year', $may ? 'yes' : 'no' );
        $dbh->do( 'DELETE FROM illrequests WHERE illrequest_id = ?', {}, $id ) if $id;
    };
    for my $by (qw( brw_cat branch )) {
        for my $method (qw( active annual )) {
            $limit->( $by, $method, 0 );
            $limit->( $by, $method, 1 );
            $limit->( $by, $method, $_, 'REQ', $year ) for -1, 2;
        }
    }
    for my $method (qw( active annual )) {
        for my $status (qw( NEW REQ GENREQ REQREV QUEUED CANCREQ CHK RET COMP )) {
            $limit->( 'brw_cat', $method, 1, $status, $_ ) for $year, $year - 1;
        }
    }
    1;
} or warn $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for grep { $next{$_} } keys %next;
