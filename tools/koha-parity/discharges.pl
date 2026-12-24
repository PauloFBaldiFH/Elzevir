#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records when Koha says that a patron owes nothing, and what its discharge leaves on the
# record (docs/specs/circulation/discharge.md; evolution roadmap item Q-01), for
# `crates/elzevir-domain/tests/data/koha-discharges-oracle.tsv`.
#
# Each case is a new fictional patron with what the case names:
#
#   loan, onsite          a loan in progress, a consultation in the library
#   returned              a loan already returned
#   debit N, credit N     a line of the account, in cents, none applied to another
#   paid N, part N M      a debit of N paid whole, or M of it
#   dependent N           a patron under their guarantee who owes N
#   dependent-loan        a patron under their guarantee with a loan
#   queued, transit, waiting
#                         a hold in each state
#   restricted N          a restriction the staff placed, ending in N days (`-` for no end)
#   expires N             the enrolment ends in N days (300 when not said)
#
# and then the steps after `|`:
#
#   check                 nothing: the state as it is
#   request               `Koha::Patron::Discharge::request`, with the checks of
#                         `opac/opac-discharge.pl`
#   discharge             `Koha::Patron::Discharge::discharge`, with the check of
#                         `members/discharge.pl`
#   lift                  the restriction of the discharge is lifted, as its test does
#   lend                  a loan made after it
#
# After each step it prints one tab-separated line: the case, the step, whether Koha did it
# (`-` for `check`, `lift` and `lend`), the problems Koha tells (`checkouts N`, `debt N` in
# cents, `-` for none), whether Koha calls the patron discharged, the holds in progress and the
# ended ones as `state/reason`, the restrictions as `type end` in days from today, the end of the
# enrolment in days from today, the rows of `discharges` as what each has of `needed` and
# `validated`, and what a checkout says of a restriction (`lifted` when it waits for the staff,
# or the days until it ends).
#
# Everything is inserted inside one transaction that is undone at the end, and nothing is queued
# or indexed. No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( CanBookBeIssued );
use C4::Context;
use Koha::Account;
use Koha::Checkout;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Hold;
use Koha::Holds;
use Koha::Item;
use Koha::Old::Holds;
use Koha::Patron;
use Koha::Patron::Debarments qw( AddDebarment DelUniqueDebarment );
use Koha::Patron::Discharge;
use Koha::Patron::Relationship;
use Koha::Patrons;
use MARC::Record;

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

my $code   = 'FICTDISCH';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
$ENV{"OVERRIDE_SYSPREF_$_"} = 0
    for qw( BorrowersLog HoldsLog IssueLog FinesLog AccountAutoReconcile RealTimeHoldsQueue );
$ENV{OVERRIDE_SYSPREF_borrowerRelationship} = 'father|mother';

my @cases = (
    '| check request discharge',
    '| request request discharge request',
    '| discharge discharge lift discharge',
    '| discharge lift lend request discharge',
    '| request lend discharge',
    'loan | check request discharge',
    'loan loan loan | check',
    'onsite | check request discharge',
    'returned | check discharge',
    'debit 1 | check request discharge',
    'debit 1000 debit 250 | check',
    'loan debit 1000 | check discharge',
    'paid 1000 | check discharge',
    'part 1000 999 | check discharge',
    'credit 500 | check discharge',
    'debit 1 credit 500 | check request discharge',
    'debit 500 credit 500 | check discharge',
    'dependent 1000 | check discharge',
    'dependent-loan | check discharge',
    'queued queued | check discharge lift',
    'transit | check discharge',
    'waiting | check request discharge',
    'loan queued | check discharge',
    'restricted 10 | check discharge lift',
    'restricted - | check discharge',
    'expires -1 | check discharge',
    'expires 0 | check discharge',
);

my $today = dt_from_string->truncate( to => 'day' );
my $made  = 0;
my ( $patron, $title );

sub days {
    my ($date) = @_;
    return '-' if !$date || $date =~ /^9999/;
    return $today->delta_days( dt_from_string($date)->truncate( to => 'day' ) )->in_units('days')
        * ( dt_from_string($date) < $today ? -1 : 1 );
}

sub new_patron {
    return Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio',
            cardnumber   => $code . ++$made,
            dateexpiry   => $today->clone->add( days => 300 )->ymd,
        }
    )->store;
}

sub new_item {
    return Koha::Item->new(
        {
            biblionumber => $title, homebranch => $code, holdingbranch => $code, itype => $code,
            barcode      => $code . 'I' . ++$made,
        }
    )->store;
}

sub lend {
    my ( $to, $onsite ) = @_;
    my $now = dt_from_string;
    return Koha::Checkout->new(
        {
            borrowernumber => $to->borrowernumber, itemnumber => new_item()->itemnumber,
            branchcode     => $code, issuedate => $now, date_due => $now->clone->add( days => 7 ),
            onsite_checkout => $onsite // 0,
        }
    )->store;
}

sub debit {
    my ( $to, $cents ) = @_;
    return $to->account->add_debit( { amount => $cents / 100, interface => 'intranet', type => 'MANUAL' } );
}

sub hold {
    my ($state) = @_;
    Koha::Hold->new(
        {
            borrowernumber => $patron->borrowernumber, biblionumber => $title, branchcode => $code,
            reservedate    => $today->ymd, priority => $state ? 0 : 1, found => $state,
            itemnumber     => $state ? new_item()->itemnumber : undef,
        }
    )->store;
}

sub dependent {
    my $child = new_patron();
    Koha::Patron::Relationship->new(
        {
            guarantor_id => $patron->borrowernumber, guarantee_id => $child->borrowernumber,
            relationship => 'mother',
        }
    )->store;
    return $child;
}

my %has = (
    loan       => sub { lend($patron) },
    onsite     => sub { lend( $patron, 1 ) },
    returned   => sub {
        my $loan = lend($patron);
        $dbh->do( 'INSERT INTO old_issues SELECT * FROM issues WHERE issue_id = ?', {}, $loan->issue_id );
        $dbh->do( 'DELETE FROM issues WHERE issue_id = ?', {}, $loan->issue_id );
    },
    debit  => sub { debit( $patron, shift @{ $_[0] } ) },
    credit => sub {
        $patron->account->add_credit(
            { amount => shift( @{ $_[0] } ) / 100, interface => 'intranet', type => 'CREDIT' } );
    },
    paid => sub {
        my $cents = shift @{ $_[0] };
        $patron->account->pay( { amount => $cents / 100, lines => [ debit( $patron, $cents ) ] } );
    },
    part => sub {
        my ( $cents, $pays ) = splice @{ $_[0] }, 0, 2;
        $patron->account->pay( { amount => $pays / 100, lines => [ debit( $patron, $cents ) ] } );
    },
    dependent        => sub { debit( dependent(), shift @{ $_[0] } ) },
    'dependent-loan' => sub { lend( dependent() ) },
    queued           => sub { hold(undef) },
    transit          => sub { hold('T') },
    waiting          => sub { hold('W') },
    restricted       => sub {
        my $days = shift @{ $_[0] };
        AddDebarment(
            {
                borrowernumber => $patron->borrowernumber, type => 'MANUAL', comment => 'Ficticio',
                $days eq '-' ? () : ( expiration => $today->clone->add( days => $days )->ymd ),
            }
        );
    },
    expires => sub {
        $patron->dateexpiry( $today->clone->add( days => shift @{ $_[0] } )->ymd )->store;
    },
);

my %step = (
    check   => sub { return '-' },
    request => sub {
        my $who = { borrowernumber => $patron->borrowernumber };
        return 'already'
            if Koha::Patron::Discharge::count( { %$who, pending => 1 } )
            || Koha::Patron::Discharge::is_discharged($who);
        return Koha::Patron::Discharge::request($who) ? 'yes' : 'no';
    },
    discharge => sub {
        my $who = { borrowernumber => $patron->borrowernumber };
        my ($can) = Koha::Patron::Discharge::can_be_discharged($who);
        return 'no'      unless $can;
        return 'already' if Koha::Patron::Discharge::is_discharged($who);
        Koha::Patron::Discharge::discharge($who);
        return 'yes';
    },
    lift => sub {
        DelUniqueDebarment( { borrowernumber => $patron->borrowernumber, type => 'DISCHARGE' } );
        return '-';
    },
    lend => sub { lend($patron); return '-' },
);

sub list { return join( '; ', @_ ) || '-' }

sub state_of {
    my $number = $patron->borrowernumber;
    my $now    = Koha::Patrons->find($number);
    my ( $can, $problems ) = Koha::Patron::Discharge::can_be_discharged( { borrowernumber => $number } );
    die 'the answer and the problems disagree' if $can == ( %$problems ? 1 : 0 );
    my @problems;
    push @problems, "checkouts $problems->{checkouts}" if $problems->{checkouts};
    push @problems, sprintf 'debt %d', 100 * $problems->{debt} + 0.5 if $problems->{debt};

    my @open  = map { $_->found // 'queued' } Koha::Holds->search( { borrowernumber => $number } )->as_list;
    my @ended = map { ( $_->cancellationdate ? 'cancelled' : 'ended' ) . '/' . ( $_->cancellation_reason // 'none' ) }
        Koha::Old::Holds->search( { borrowernumber => $number } )->as_list;
    my @restrictions = map { $_->type->code . ' ' . days( $_->expiration ) } $now->restrictions->as_list;
    my $rows         = $dbh->selectall_arrayref(
        'SELECT needed, validated FROM discharges WHERE borrower = ? ORDER BY discharge_id', {}, $number );
    my @rows = map { list( ( $_->[0] ? 'needed' : () ), ( $_->[1] ? 'validated' : () ) ) =~ s/; /+/r } @$rows;

    my ($impossible) = CanBookBeIssued( $now, new_item()->barcode );
    my $stops =
          $impossible->{USERBLOCKEDNOENDDATE}   ? 'lifted'
        : $impossible->{USERBLOCKEDWITHENDDATE} ? days( $impossible->{USERBLOCKEDWITHENDDATE} )
        :                                         '-';
    return (
        list(@problems), Koha::Patron::Discharge::is_discharged( { borrowernumber => $number } ) ? 'yes' : 'no',
        list(@open),     list(@ended), list(@restrictions), days( $now->dateexpiry ), list(@rows), $stops
    );
}

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/discharges.pl';
say "# case\tstep\tdone\tproblems\tdischarged\tholds\tended holds\trestrictions\tenrolment ends\tdischarges\tcheckout stops";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod, can_be_guarantee)
          VALUES (?, 'Ficticia', 'A', 12, 1)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => $code, itemtype => undef,
            rules => { issuelength => 14, maxissueqty => 50, lengthunit => 'days' },
        }
    );
    my $staff = new_patron();
    C4::Context->set_userenv(
        $staff->borrowernumber, 'oracle', $code, 'Oracle', 'Oracle', $code, 'Ficticia', 1, '', '', '' );
    ($title) = AddBiblio( MARC::Record->new, '' );

    for my $case (@cases) {
        my ( $given, $steps ) = split /\s*\|\s*/, $case;
        $patron = new_patron();
        my @words = split / /, $given;
        while ( defined( my $word = shift @words ) ) {
            ( $has{$word} // die "unknown $word" )->( \@words );
        }
        for ( split / /, $steps ) {
            my $done = ( $step{$_} // die "unknown $_" )->();
            say join "\t", $case, $_, $done, state_of();
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts each
# back after the highest one. The ids of loans and holds stay: the ended ones live elsewhere.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers borrower_debarments borrower_relationships biblio biblioitems biblio_metadata
    items circulation_rules discharges);
die $failure if $failure;
