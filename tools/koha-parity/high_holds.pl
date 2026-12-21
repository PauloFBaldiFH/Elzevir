#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha shortens the loan of an Item many patrons wait for (`checkHighHolds`,
# with the preferences `decreaseLoanHighHolds`, `decreaseLoanHighHoldsControl`,
# `decreaseLoanHighHoldsValue`, `decreaseLoanHighHoldsDuration`,
# `decreaseLoanHighHoldsIgnoreStatuses` and the circulation rule `decreaseloanholds`;
# docs/specs/circulation/high-holds.md; evolution roadmap item W2-20), in
# `crates/elzevir-domain/src/high_holds/koha-high-holds-oracle.tsv`.
#
# A fictional record has four Items of one fictional Item type: A on the shelf, B lost,
# C ordered (a negative "not for loan" value) and D damaged. Fictional patrons hold the
# record, and one more patron, who also holds it, is the borrower: Koha leaves the
# borrower's own hold out of the count. For each case the script sets the preferences for
# this process only, through Koha's `OVERRIDE_SYSPREF_` variables, sets the rules of the
# fictional branch (a 14-day loan counted in calendar days, and `decreaseloanholds` when
# the case has one) and asks `checkHighHolds` about Item A. A fictional branch, patron
# category, Item type, patrons, the record, its Items and the holds are inserted inside
# one transaction that is undone at the end, and the next ids are put back, so the copy
# keeps none of it. One tab-separated line per case: the case's preferences and rule,
# the holds of other patrons, then Koha's answer: `exceeded`, `outstanding`, `duration`,
# and the shorter due date as days after today and its time (`-` when not shortened).
# No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( CalcDateDue checkHighHolds );
use C4::Context;
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Hold;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTHIGH';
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

# enabled, control, value, duration, ignored statuses, rule (`none` without one), holds of
# other patrons.
my @cases = (
    [ 0, 'static',  '',  '7', '',                   'none', 3 ],
    [ 1, 'static',  '',  '7', '',                   'none', 0 ],
    [ 1, 'static',  '',  '7', '',                   'none', 1 ],
    [ 1, 'static',  '2', '7', '',                   'none', 2 ],
    [ 1, 'static',  '2', '7', '',                   'none', 3 ],
    [ 1, 'static',  '2', '',  '',                   'none', 3 ],
    [ 1, 'static',  '0', '7', '',                   '3',    1 ],
    [ 1, 'static',  '0', '7', '',                   '0',    1 ],
    [ 1, 'static',  '0', '7', '',                   '',     1 ],
    [ 1, 'static',  '0', '14', '',                  'none', 1 ],
    [ 1, 'static',  '0', '30', '',                  'none', 1 ],
    [ 1, 'dynamic', '0', '7', '',                   'none', 4 ],
    [ 1, 'dynamic', '0', '7', '',                   'none', 5 ],
    [ 1, 'dynamic', '1', '7', '',                   'none', 5 ],
    [ 1, 'dynamic', '0', '7', 'itemlost,notforloan', 'none', 2 ],
    [ 1, 'dynamic', '0', '7', 'itemlost,notforloan', 'none', 3 ],
    [ 1, 'dynamic', '0', '7', 'damaged,itemlost,withdrawn,notforloan', 'none', 1 ],
    [ 1, 'other',   '9', '7', '',                   'none', 1 ],
);

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/high_holds.pl";
say "# enabled\tcontrol\tvalue\tduration\tignored\trule\tother holds\town due days\town due time\texceeded\toutstanding\tduration\tdays after today\ttime";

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
    my @patrons = map {
        Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code-$_",
                dateexpiry   => '2099-12-31',
            }
        )->store
    } 0 .. 5;
    my $borrower = shift @patrons;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my %status = (
        A => {},
        B => { itemlost   => 1 },
        C => { notforloan => -1 },
        D => { damaged    => 1 },
    );
    my %items = map {
        $_ => Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code-$_", %{ $status{$_} },
            }
        )->store
    } sort keys %status;
    my $hold = sub {
        my ($patron) = @_;
        Koha::Hold->new(
            {
                borrowernumber => $patron->borrowernumber, biblionumber => $biblionumber,
                branchcode     => $code, priority => 1, reservedate => dt_from_string->ymd,
            }
        )->store;
    };
    $hold->($borrower);

    for my $case (@cases) {
        my ( $enabled, $control, $value, $duration, $ignored, $rule, $others ) = @$case;
        $dbh->do( q{DELETE FROM reserves WHERE biblionumber = ? AND borrowernumber <> ?},
            {}, $biblionumber, $borrower->borrowernumber );
        $hold->( $patrons[$_] ) for 0 .. $others - 1;
        $dbh->do( q{DELETE FROM circulation_rules WHERE branchcode = ? OR categorycode = ?}, {}, $code, $code );
        Koha::CirculationRules->set_rules(
            {
                branchcode   => $code,
                categorycode => undef,
                itemtype     => undef,
                rules        => {
                    reservesallowed => 10, holds_per_record => 10, issuelength => 14, daysmode => 'Days',
                    onshelfholds    => 1,
                    $rule ne 'none' ? ( decreaseloanholds => $rule ) : (),
                },
            }
        );
        local $ENV{OVERRIDE_SYSPREF_decreaseLoanHighHolds}               = $enabled;
        local $ENV{OVERRIDE_SYSPREF_decreaseLoanHighHoldsControl}        = $control;
        local $ENV{OVERRIDE_SYSPREF_decreaseLoanHighHoldsValue}          = $value;
        local $ENV{OVERRIDE_SYSPREF_decreaseLoanHighHoldsDuration}       = $duration;
        local $ENV{OVERRIDE_SYSPREF_decreaseLoanHighHoldsIgnoreStatuses} = $ignored;
        local $ENV{OVERRIDE_SYSPREF_CircControl}                         = 'ItemHomeLibrary';
        local $ENV{OVERRIDE_SYSPREF_AllowHoldsOnDamagedItems}            = '1';
        Koha::Cache::Memory::Lite->flush;
        # `CanBookBeIssued` asks only when the preference is on.
        my $check =
            $enabled
            ? checkHighHolds( Koha::Items->find( $items{A}->itemnumber ), $borrower )
            : { exceeded => 0, outstanding => 0, duration => 0 };
        my $own = CalcDateDue( dt_from_string, $code, $code, $borrower );
        my $own_days = $own->clone->truncate( to => 'day' )->delta_days( dt_from_string->truncate( to => 'day' ) )
            ->in_units('days');
        my ( $days, $time ) = ( '-', '-' );
        if ( $check->{due_date} ) {
            $days = $check->{due_date}->clone->truncate( to => 'day' )
                ->delta_days( dt_from_string->truncate( to => 'day' ) )->in_units('days');
            $time = $check->{due_date}->strftime('%H:%M');
        }
        say join "\t", $enabled, $control, $value, $duration, $ignored || '-', $rule eq '' ? 'empty' : $rule,
            $others, $own_days, $own->strftime('%H:%M'), $check->{exceeded}, $check->{outstanding},
            $check->{duration}, $days, $time;
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items reserves circulation_rules action_logs);
die $failure if $failure;
