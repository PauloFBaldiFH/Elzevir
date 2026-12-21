#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha checks an Item in with a return date the desk gives (`AddReturn` with
# `$return_date`, as `circ/returns.pl` passes it under `SpecifyReturnDate`), for the
# evolution roadmap item W2-14 (docs/specs/circulation/check-in.md), in
# `crates/elzevir-store/tests/data/koha-backdated-returns-oracle.tsv`: the overdue fine
# under both values of `CalculateFinesOnReturn` and `CalculateFinesOnBackdate`, a fine the
# daily run had already grown, a return date on a closed day, before the checkout and
# after today, and the suspension the late return gives.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written. A fictional branch with its closed days (every Sunday, 2026-12-24 and
# 2026-12-25), patron category, Item type and rule (1.00 a day, no grace, one day of
# suspension for each day late), one patron and one Item per case are inserted inside
# one transaction that is undone at the end, and the next ids are put back, so the copy
# keeps none of it. Each Item is lent on 2026-12-01 at 10:00, due on 2026-12-14 at
# 23:59. The script prints one tab-separated line per case: the case, the two
# preferences, the fine the daily run had grown before the return (`-` for none), the
# return date given, then what Koha did: the fine's amount and status (`-` when there is
# none), the day the loan says it was returned, and the end of the suspension (`-` for
# none). No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddReturn );
use C4::Context;
use C4::Overdues qw( UpdateFine );
use Koha::Account::Lines;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Old::Checkouts;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTBACK';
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/backdated_returns.pl";
say "# case\tCalculateFinesOnReturn\tCalculateFinesOnBackdate\tgrown\treturned\tfine\tstatus\treturned_on\tsuspended_until";

# case, CalculateFinesOnReturn, CalculateFinesOnBackdate, fine grown by the daily run
# (`-` for none), return date.
my @cases = (
    [ 'late',             1, 1, '-',    '2026-12-18 12:00' ],
    [ 'late',             1, 0, '-',    '2026-12-18 12:00' ],
    [ 'late',             0, 1, '-',    '2026-12-18 12:00' ],
    [ 'late',             0, 0, '-',    '2026-12-18 12:00' ],
    [ 'grown_then_late',  1, 1, '6.00', '2026-12-18 12:00' ],
    [ 'grown_then_early', 1, 1, '6.00', '2026-12-12 12:00' ],
    [ 'grown_then_early', 1, 0, '6.00', '2026-12-12 12:00' ],
    [ 'grown_then_early', 0, 0, '6.00', '2026-12-12 12:00' ],
    [ 'on_time',          1, 1, '-',    '2026-12-14 18:00' ],
    [ 'sunday',           1, 1, '-',    '2026-12-20 12:00' ],
    [ 'holiday',          1, 1, '-',    '2026-12-24 12:00' ],
    [ 'after_holidays',   1, 1, '-',    '2026-12-26 12:00' ],
    [ 'before_checkout',  1, 1, '-',    '2026-11-30 12:00' ],
    [ 'future',           1, 1, '-',    '2027-01-05 12:00' ],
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
    for my $day ( [ 24, 12, 2026 ], [ 25, 12, 2026 ] ) {
        $dbh->do(
            q{INSERT INTO special_holidays (branchcode, day, month, year, isexception, title, description)
              VALUES (?, ?, ?, ?, 0, 'Fechado', '')}, {}, $code, @$day
        );
    }
    Koha::CirculationRules->set_rules(
        {
            branchcode   => $code,
            categorycode => $code,
            itemtype     => $code,
            rules        => {
                maxissueqty             => 50,
                issuelength             => 14,
                lengthunit              => 'days',
                fine                    => '1.00',
                chargeperiod            => 1,
                firstremind             => 0,
                overduefinescap         => undef,
                cap_fine_to_replacement_price => 0,
                finedays                => 1,
                maxsuspensiondays       => undef,
                suspension_chargeperiod => 1,
            },
        }
    );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    local $ENV{OVERRIDE_SYSPREF_CircControl}                  = 'ItemHomeLibrary';
    local $ENV{OVERRIDE_SYSPREF_HomeOrHoldingBranch}          = 'holdingbranch';
    local $ENV{OVERRIDE_SYSPREF_finesMode}                    = 'production';
    local $ENV{OVERRIDE_SYSPREF_finesCalendar}                = 'noFinesWhenClosed';
    local $ENV{OVERRIDE_SYSPREF_FinesIncludeGracePeriod}      = 1;
    local $ENV{OVERRIDE_SYSPREF_SuspensionsCalendar}          = 'noSuspensionsWhenClosed';
    local $ENV{OVERRIDE_SYSPREF_CumulativeRestrictionPeriods} = 0;
    local $ENV{OVERRIDE_SYSPREF_MaxFine}                      = '';
    local $ENV{OVERRIDE_SYSPREF_AllowReturnToBranch}          = 'anywhere';
    local $ENV{OVERRIDE_SYSPREF_RecordLocalUseOnReturn}       = 0;
    my $number = 0;
    for my $case (@cases) {
        my ( $name, $on_return, $on_backdate, $grown, $returned ) = @$case;
        local $ENV{OVERRIDE_SYSPREF_CalculateFinesOnReturn}   = $on_return;
        local $ENV{OVERRIDE_SYSPREF_CalculateFinesOnBackdate} = $on_backdate;
        $number++;
        my $patron = Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio',
                cardnumber   => "$code$number", dateexpiry => '2099-12-31',
            }
        )->store->get_from_storage;
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        my $item = Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code,
                itype        => $code,         barcode    => "$code$number",
            }
        )->store;
        my $due   = dt_from_string('2026-12-14 23:59:00');
        my $issue = AddIssue( $patron, $item->barcode, $due, undef, dt_from_string('2026-12-01 10:00:00') );
        if ( $grown ne '-' ) {
            UpdateFine(
                {
                    issue_id       => $issue->issue_id, itemnumber => $item->itemnumber,
                    borrowernumber => $patron->borrowernumber, amount => $grown, due => $due,
                }
            );
        }
        AddReturn( $item->barcode, $code, 0, dt_from_string($returned) );
        my $line = Koha::Account::Lines->search(
            { borrowernumber => $patron->borrowernumber, debit_type_code => 'OVERDUE' } )->next;
        my $old = Koha::Old::Checkouts->search( { itemnumber => $item->itemnumber } )->next;
        my $restriction =
            $patron->get_from_storage->restrictions->search( { type => 'SUSPENSION' } )->next;
        say join "\t", $name, $on_return, $on_backdate, $grown, $returned,
            $line ? sprintf( '%.2f', $line->amount ) : '-',
            $line ? $line->status // '-' : '-',
            $old  ? substr( $old->returndate, 0, 16 ) : '-',
            $restriction && $restriction->expiration ? $restriction->expiration : '-';
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers borrower_debarments biblio biblioitems biblio_metadata items issues old_issues
    accountlines account_offsets circulation_rules repeatable_holidays special_holidays
    action_logs statistics message_queue);
die $failure if $failure;
