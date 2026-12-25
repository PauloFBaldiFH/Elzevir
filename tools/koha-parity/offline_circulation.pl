#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with the lines of an offline circulation file, for the evolution
# roadmap item W6-02 (docs/specs/circulation/offline.md), in
# `crates/elzevir-store/tests/data/koha-offline-oracle.tsv`: the due date of a checkout
# made on a past day, the four cases of a checkout, a book set aside for somebody else, a
# return, a payment, and the same line sent twice.
#
# Koha has two ways in, and both are recorded: `queue`, the operations that somebody
# processes (`C4::Circulation::ProcessOfflineOperation`), and `file`, the page that applies
# a `.koc` at once, whose subroutines are read from `offline_circ/process_koc.pl`.
#
# The preferences are given to this process only (`OVERRIDE_SYSPREF_`). A fictional branch
# closed on Sundays, 2026-12-24 and 2026-12-25, its category, Item type and rule (14 days),
# two patrons and one Item per case are inserted inside one transaction that is undone at
# the end. Nothing is sent: messages, jobs and the index are cut off. The script prints one
# tab-separated line per step: the way, the case, the line's time, what the queue answered,
# the open loan (patron A or B, when it began, when it is due, how many renewals), the
# closed loan (patron, when it ended), what patron A owes, and what became of the hold of B.
# A moment of the run itself is printed as `now`. Run it on the disposable oracle only,
# feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( AddIssue barcodedecode MarkIssueReturned );
use C4::Context;
use C4::Items       qw( ModDateLastSeen );
use C4::Reserves    qw( AddReserve );
use Date::Calc      qw( Date_to_Days );
use Koha::Account;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Holds;
use Koha::Item;
use Koha::Items;
use Koha::Old::Checkouts;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

my $code   = 'FICTOFF';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my $start  = dt_from_string();

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    require C4::Letters;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
    *C4::Letters::EnqueueLetter                                = sub { return };
    *C4::Letters::SendQueuedMessages                           = sub { die 'nothing is sent' };
}

# The subroutines of the page, without the page.
our @output;
{
    my $path = C4::Context->config('intranetdir') . '/offline_circ/process_koc.pl';
    open my $page, '<', $path or die "$path: $!";
    my $text = do { local $/ = undef; <$page> };
    close $page;
    $text =~ s/\A.*?(?=^sub kocIssueItem)//ms or die 'the page changed';
    ## no critic (ProhibitStringyEval)
    eval "use constant DEBUG => 0; no strict; no warnings; $text; 1" or die $@;
}

sub moment {
    my ($at) = @_;
    return '-' unless $at;
    my $time = dt_from_string($at);
    return 'now' if abs( $time->epoch - $start->epoch ) < 600;
    return $time->strftime('%Y-%m-%d %H:%M');
}

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/offline_circulation.pl";
say "# way\tcase\tline\tanswer\tloan\tbegan\tdue\trenewals\tclosed\tended\towed\thold";

# case, act, times of the line, the loan before it (patron, began, due) or a hold of B.
my $before = '2026-12-01 10:00:00';
my @cases  = (
    [ 'new_monday',      'issue',  ['2026-12-07 10:30:00'] ],
    [ 'new_saturday',    'issue',  ['2026-12-12 16:45:00'] ],
    [ 'new_closed_day',  'issue',  ['2026-12-13 10:30:00'] ],
    [ 'new_due_holiday', 'issue',  ['2026-12-10 09:00:00'] ],
    [ 'new_due_sunday',  'issue',  ['2026-11-29 09:00:00'] ],
    [ 'same_patron',     'issue',  ['2026-12-10 10:30:00'], [ 'A', $before ] ],
    [ 'other_older',     'issue',  ['2026-12-10 10:30:00'], [ 'B', $before ] ],
    [ 'other_newer',     'issue',  ['2026-12-10 10:30:00'], [ 'B', '2026-12-20 10:00:00' ] ],
    [ 'set_aside',       'issue',  ['2026-12-10 10:30:00'], ['hold'] ],
    [ 'issue_twice',     'issue',  [ '2026-12-10 10:30:00', '2026-12-10 10:30:00' ] ],
    [ 'return',          'return', ['2026-12-18 12:00:00'], [ 'A', $before ] ],
    [ 'return_twice',    'return', [ '2026-12-18 12:00:00', '2026-12-18 12:00:00' ], [ 'A', $before ] ],
    [ 'return_not_lent', 'return', ['2026-12-18 12:00:00'] ],
    [ 'payment_twice',   'payment', [ '2026-12-10 10:30:00', '2026-12-10 10:30:00' ] ],
);

my $number = 0;

sub play {
    my ( $way, $case ) = @_;
    my ( $name, $act, $lines, $had ) = @$case;
    $number++;
    my %patron;
    for my $who (qw( A B )) {
        $patron{$who} = Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio',
                cardnumber   => "$code$who$number", dateexpiry => '2099-12-31',
            }
        )->store->get_from_storage;
    }
    my %letter = map { $patron{$_}->borrowernumber => $_ } keys %patron;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        {
            biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code,
            itype        => $code,         barcode    => "$code$number",
        }
    )->store;
    if ( $had && $had->[0] eq 'hold' ) {
        AddReserve(
            {
                branchcode => $code, borrowernumber => $patron{B}->borrowernumber,
                biblionumber => $biblionumber, priority => 0, itemnumber => $item->itemnumber,
                found => 'W',
            }
        );
    } elsif ($had) {
        AddIssue( $patron{ $had->[0] }, $item->barcode, undef, undef, dt_from_string( $had->[1] ) );
    }
    $patron{A}->account->add_debit( { amount => 10, type => 'MANUAL', interface => 'intranet' } )
        if $act eq 'payment';
    for my $at (@$lines) {
        my $answer = '-';
        if ( $way eq 'queue' ) {
            $answer = C4::Circulation::ProcessOfflineOperation(
                {
                    action     => $act,                     timestamp => $at,
                    cardnumber => $patron{A}->cardnumber,   barcode   => $item->barcode,
                    amount     => '3.00',                   branchcode => $code,
                }
            );
        } else {
            my ($date) = split / /, $at;
            my $circ = {
                command    => $act,                   date    => $date,
                cardnumber => $patron{A}->cardnumber, barcode => $item->barcode, amount => '3.00',
            };
            @output = ();
            no strict 'refs';
            my %sub = ( issue => 'kocIssueItem', return => 'kocReturnItem', payment => 'kocMakePayment' );
            eval { &{ 'main::' . $sub{$act} }($circ); 1 } or do {
                my ($first) = split /\n/, $@;
                $first =~ s/ at \(?eval .*//;
                $answer = "died: $first";
            };
            $answer = join ',', sort grep { /^(issue|renew|return|payment|ERROR.*)$/ } map { keys %$_ } @output
                if @output;
        }
        my $loan = Koha::Checkouts->search( { itemnumber => $item->itemnumber } )->next;
        my $old  = Koha::Old::Checkouts->search( { itemnumber => $item->itemnumber } )->next;
        my $hold = Koha::Holds->search( { borrowernumber => $patron{B}->borrowernumber } )->next;
        say join "\t", $way, $name, substr( $at, 0, 16 ), $answer,
            $loan
            ? (
            $letter{ $loan->borrowernumber }, moment( $loan->issuedate ),
            moment( $loan->date_due ),        $loan->renewals_count // 0
            )
            : ( '-', '-', '-', '-' ),
            $old ? ( $letter{ $old->borrowernumber // 0 } // '-', moment( $old->returndate ) ) : ( '-', '-' ),
            sprintf( '%.2f', $patron{A}->account->balance ),
            $hold ? $hold->found // 'queued' : '-';
    }
    return;
}

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    $dbh->do(
        q{INSERT INTO repeatable_holidays (branchcode, weekday, title, description) VALUES (?, 0, 'Domingo', '')},
        {}, $code
    );
    for my $day ( [ 24, 12, 2026 ], [ 25, 12, 2026 ] ) {
        $dbh->do(
            q{INSERT INTO special_holidays (branchcode, day, month, year, isexception, title, description)
              VALUES (?, ?, ?, ?, 0, 'Fechado', '')}, {}, $code, @$day
        );
    }
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => $code, itemtype => $code,
            rules      => {
                maxissueqty     => 50,     issuelength     => 14, lengthunit => 'days',
                renewalsallowed => 5,      renewalperiod   => 14, fine       => '1.00',
                chargeperiod    => 1,      firstremind     => 0,  finedays   => 1,
                suspension_chargeperiod => 1, reservesallowed => 5, holds_per_record => 5,
            },
        }
    );
    C4::Context->set_userenv( undef, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    local $ENV{OVERRIDE_SYSPREF_CircControl}              = 'ItemHomeLibrary';
    local $ENV{OVERRIDE_SYSPREF_HomeOrHoldingBranch}      = 'holdingbranch';
    local $ENV{OVERRIDE_SYSPREF_useDaysMode}              = 'Datedue';
    local $ENV{OVERRIDE_SYSPREF_ReturnBeforeExpiry}       = 0;
    local $ENV{OVERRIDE_SYSPREF_finesMode}                = 'production';
    local $ENV{OVERRIDE_SYSPREF_CalculateFinesOnReturn}   = 1;
    local $ENV{OVERRIDE_SYSPREF_CalculateFinesOnBackdate} = 1;
    local $ENV{OVERRIDE_SYSPREF_AllowReturnToBranch}      = 'anywhere';
    local $ENV{OVERRIDE_SYSPREF_RenewalPeriodBase}        = 'date_due';
    for my $way (qw( queue file )) { play( $way, $_ ) for @cases }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
