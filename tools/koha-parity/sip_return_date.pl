#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with the return date of a SIP2 check-in (message `09`), for the
# evolution roadmap item W2-14 (docs/specs/circulation/sip2.md, item 27), in
# `crates/elzevir/tests/data/koha-sip2-return-date-oracle.tsv`. It calls
# `C4::SIP::ILS::Transaction::Checkin::do_checkin`, as Koha's SIP2 server does, with the
# 18 characters the terminal sent (`YYYYMMDDZZZZHHMMSS`): a moment of the day, the same
# with a zone, a day the loan was not late yet, nothing (Koha's server cuts trailing
# spaces before it), text that is no date, a day no month has, a date
# before the checkout and one after today.
#
# As in `backdated_returns.pl`, the preferences are given to this process only, and the
# fictional rows are inserted in one transaction that is undone at the end, with the next
# ids put back, so the copy keeps none of it. Each Item is lent on 2026-12-01 at 10:00,
# due on 2026-12-14 at 23:59, 1.00 a day. The script prints one tab-separated line per
# case: the case, the return date sent (between brackets, for its spaces), then what Koha
# did: whether the check-in was taken, the fine (`-` for none), and when the loan says it
# was returned (`now` for the time of the check-in, `-` when it is still lent). No patron
# data. Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on
# its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue );
use C4::Context;
use C4::SIP::ILS::Item;
use C4::SIP::ILS::Transaction::Checkin;
use Koha::Account::Lines;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Old::Checkouts;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTSIP';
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

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/sip_return_date.pl";
say "# case\tsent\ttaken\tfine\treturned_on";

my @cases = (
    [ 'late',            '20261218    120000' ],
    [ 'late_utc',        '20261218   Z120000' ],
    [ 'in_time',         '20261214    180000' ],
    [ 'empty',           '' ],
    [ 'no_date',         'not a date at all!' ],
    [ 'no_such_day',     '20261332    120000' ],
    [ 'before_checkout', '20261130    120000' ],
    [ 'future',          '20270105    120000' ],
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
    local $ENV{OVERRIDE_SYSPREF_CalculateFinesOnReturn}       = 1;
    local $ENV{OVERRIDE_SYSPREF_CalculateFinesOnBackdate}     = 1;
    local $ENV{OVERRIDE_SYSPREF_CircConfirmItemParts}         = 0;
    my $number = 0;
    for my $case (@cases) {
        my ( $name, $sent ) = @$case;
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
        AddIssue( $patron, $item->barcode, $due, undef, dt_from_string('2026-12-01 10:00:00') );
        my $checkin = C4::SIP::ILS::Transaction::Checkin->new;
        $checkin->item( C4::SIP::ILS::Item->new( $item->barcode ) );
        my $start = dt_from_string;
        eval { $checkin->do_checkin( $code, $sent, {} ); 1 } or warn "$name: $@";
        my $line = Koha::Account::Lines->search(
            { borrowernumber => $patron->borrowernumber, debit_type_code => 'OVERDUE' } )->next;
        my $old  = Koha::Old::Checkouts->search( { itemnumber => $item->itemnumber } )->next;
        my $when = '-';
        if ($old) {
            my $apart = abs( dt_from_string( $old->returndate )->epoch - $start->epoch );
            $when = $apart < 120 ? 'now' : substr( $old->returndate, 0, 16 );
        }
        say join "\t", $name, "[$sent]", $old ? 1 : 0,
            $line ? sprintf( '%.2f', $line->amount ) : '-', $when;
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
