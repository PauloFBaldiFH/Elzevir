#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with a due date the desk gives (`AddIssue` with `$datedue`, as
# `circ/circulation.pl` passes it under `SpecifyDueDate`), for the evolution roadmap item
# W2-16 (docs/specs/circulation/checkout.md), in
# `crates/elzevir-store/tests/data/koha-chosen-due-dates-oracle.tsv`: a date inside the
# loan period and beyond it, without a time and with one, on a closed day, after the end
# of the patron's enrolment under both values of `ReturnBeforeExpiry`, past a hard due
# date, before the checkout and before today.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written. A fictional branch with its closed days (every Sunday and 2099-03-10), patron
# category, Item type and rule (14 days, counted by the calendar), one patron and one Item
# per case are inserted inside one transaction that is undone at the end, and the next ids
# are put back, so the copy keeps none of it. Each Item is lent on 2099-03-02 at 10:00.
# The script prints one tab-separated line per case: the case, `ReturnBeforeExpiry`, the
# end of the enrolment, the hard due date (`-` for none; it closes every later loan), the
# date given (`-` for none), then what Koha did: whether it asks to confirm the date
# (`INVALID_DATE`), whether it refuses, and the due date of the loan. No patron data. Run
# it on the disposable oracle only, feeding it to `koha-shell <instance>` on its standard
# input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue CanBookBeIssued );
use C4::Context;
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTDUE';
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/chosen_due_dates.pl";
say "# case\tReturnBeforeExpiry\tenrolment ends\thard due date\tgiven\tasks to confirm the date\trefuses\tdue";

# case, ReturnBeforeExpiry, end of the enrolment, hard due date, date given.
my @cases = (
    [ 'none',                  0, '2100-12-31', '-',          '-' ],
    [ 'inside',                0, '2100-12-31', '-',          '2099-03-09 23:59' ],
    [ 'inside_no_time',        0, '2100-12-31', '-',          '2099-03-09' ],
    [ 'inside_at_a_time',      0, '2100-12-31', '-',          '2099-03-09 15:30' ],
    [ 'sunday',                0, '2100-12-31', '-',          '2099-03-08 23:59' ],
    [ 'holiday',               0, '2100-12-31', '-',          '2099-03-10 23:59' ],
    [ 'beyond',                0, '2100-12-31', '-',          '2099-06-30 23:59' ],
    [ 'beyond_on_a_sunday',    0, '2100-12-31', '-',          '2099-06-28 23:59' ],
    [ 'none_expiring',         0, '2099-03-06', '-',          '-' ],
    [ 'none_expiring',         1, '2099-03-06', '-',          '-' ],
    [ 'after_expiry',          0, '2099-03-06', '-',          '2099-03-09 23:59' ],
    [ 'after_expiry',          1, '2099-03-06', '-',          '2099-03-09 23:59' ],
    [ 'none_hard',             0, '2100-12-31', '2099-03-06', '-' ],
    [ 'after_hard',            0, '2100-12-31', '2099-03-06', '2099-03-09 23:59' ],
    [ 'same_day',              0, '2100-12-31', '-',          '2099-03-02 23:59' ],
    [ 'before_the_checkout',   0, '2100-12-31', '-',          '2099-03-01 23:59' ],
    [ 'before_today',          0, '2100-12-31', '-',          '2020-01-02 23:59' ],
);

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
    $dbh->do(
        q{INSERT INTO special_holidays (branchcode, day, month, year, isexception, title, description)
          VALUES (?, 10, 3, 2099, 0, 'Fechado', '')}, {}, $code
    );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    local $ENV{OVERRIDE_SYSPREF_CircControl}         = 'ItemHomeLibrary';
    local $ENV{OVERRIDE_SYSPREF_HomeOrHoldingBranch} = 'holdingbranch';
    local $ENV{OVERRIDE_SYSPREF_useDaysMode}         = 'Calendar';
    local $ENV{OVERRIDE_SYSPREF_SpecifyDueDate}      = 1;
    my $number = 0;
    for my $case (@cases) {
        my ( $name, $before_expiry, $expires, $hard, $given ) = @$case;
        local $ENV{OVERRIDE_SYSPREF_ReturnBeforeExpiry} = $before_expiry;
        $number++;
        Koha::CirculationRules->set_rules(
            {
                branchcode   => $code,
                categorycode => $code,
                itemtype     => $code,
                rules        => {
                    maxissueqty        => 50,
                    issuelength        => 14,
                    lengthunit         => 'days',
                    daysmode           => '',
                    hardduedate        => $hard eq '-' ? undef : $hard,
                    hardduedatecompare => $hard eq '-' ? undef : -1,
                },
            }
        );
        Koha::Cache::Memory::Lite->flush;
        my $patron = Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio',
                cardnumber   => "$code$number", dateexpiry => $expires,
            }
        )->store->get_from_storage;
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        my $item = Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code,
                itype        => $code,         barcode    => "$code$number",
            }
        )->store;
        my $due = $given eq '-' ? undef : dt_from_string($given);
        my ( $impossible, $confirm ) = CanBookBeIssued( $patron, $item->barcode, $due );
        my $issue = AddIssue( $patron, $item->barcode, $due, undef, dt_from_string('2099-03-02 10:00:00') );
        say join "\t", $name, $before_expiry, $expires, $hard, $given,
            exists $confirm->{INVALID_DATE} ? 1 : 0,
            join( ',', sort keys %$impossible ) || '-',
            $issue ? substr( $issue->get_from_storage->date_due, 0, 16 ) : '-';
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items issues circulation_rules
    repeatable_holidays special_holidays action_logs statistics message_queue);
die $failure if $failure;
