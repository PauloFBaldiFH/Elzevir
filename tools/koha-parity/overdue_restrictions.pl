#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records two of Koha's rules for whoever is late or owes (evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-overdue-restrictions-oracle.tsv`:
#
# - `lift`: whether the end of one loan (`C4::Circulation::MarkIssueReturned`) lifts the
#   restriction an overdue notice made, under each value of `AutoRemoveOverduesRestrictions`
#   and of `OverdueNoticeCalendar`, by the overdue notice rule of the patron's category and
#   by when the loan that stays is due (docs/specs/circulation/notices.md, item 17);
# - `auto`: what `C4::Circulation::CanBookBeRenewed` answers the automatic renewal run, with
#   and without `FineNoRenewalsBlockAutoRenew`, by the debt, by `FineNoRenewals`, by whether
#   it is too soon and by the renewals left (docs/specs/circulation/automatic-renewal.md,
#   item 5).
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written. The `lift` part gives `Koha::Patron` a fixed today,
# 2026-12-15 at noon, a Tuesday; the fictional branch closes on Sundays. The fictional
# branch, patron category, Item type, patron, record, Items and rules are inserted inside one
# transaction that is undone at the end, and the next ids are put back. No patron data. Run
# it on the disposable oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( CanBookBeRenewed MarkIssueReturned );
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use Koha::Patrons;
use Koha::Patron::Debarments qw( AddUniqueDebarment );
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                 = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}           = 0;
local $ENV{OVERRIDE_SYSPREF_FineNoRenewalsIncludeCredits} = 1;
local $ENV{OVERRIDE_SYSPREF_OverduesBlockRenewing}        = 'allow';
local $ENV{OVERRIDE_SYSPREF_RestrictionBlockRenewing}     = 0;
local $ENV{OVERRIDE_SYSPREF_UseRecalls}                   = 0;
local $ENV{OVERRIDE_SYSPREF_UnseenRenewals}               = 0;

my $code   = 'FICTLATE';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my $noon   = '2026-12-15 12:00:00';

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/overdue_restrictions.pl";
say "# lift\tchoice\tcalendar\trule\tthe other loan is due\tlifted";
say "# auto\tblocks\tlimit\tdebt\ttoo soon\trenewals allowed\tanswer";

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
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $number = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31', autorenew_checkouts => 1,
        }
    )->store->borrowernumber;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my @items = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$_"
            }
        )->store->itemnumber
    } 1 .. 2;
    my $lend = sub {
        my ( $item, $due, $auto ) = @_;
        $dbh->do(
            q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due, auto_renew)
              VALUES (?, ?, ?, '2026-11-01 10:00:00', ?, ?)}, {}, $number, $item, $code, $due, $auto // 0
        );
    };
    my $clear = sub {
        $dbh->do( "DELETE FROM $_ WHERE borrowernumber = ?", {}, $number )
            for qw( issues old_issues borrower_debarments );
        $dbh->do( q{UPDATE borrowers SET debarred = NULL, debarredcomment = NULL WHERE borrowernumber = ?},
            {}, $number );
    };

    # The rule: no rule at all, two levels where the second restricts, and two that never do.
    my %rules = (
        none     => undef,
        second   => [ 6, 0, 10, 1 ],
        never    => [ 6, 0, 10, 0 ],
    );
    my @dues = (
        '-',                   '2026-12-20 23:59:00', '2026-12-15 23:59:00', '2026-12-15 08:00:00',
        '2026-12-14 23:59:00', '2026-12-06 23:59:00', '2026-12-05 23:59:00', '2026-12-04 23:59:00',
        '2026-12-03 23:59:00', '2026-12-02 23:59:00',
    );
    {
        no warnings qw(redefine once);
        my $real = Koha::Patron->can('dt_from_string');
        local *Koha::Patron::dt_from_string = sub { return @_ ? $real->(@_) : $real->($noon) };
        for my $rule ( sort keys %rules ) {
            $dbh->do( q{DELETE FROM overduerules WHERE categorycode = ?}, {}, $code );
            $dbh->do(
                q{INSERT INTO overduerules
                      (branchcode, categorycode, delay1, letter1, debarred1, delay2, letter2, debarred2)
                  VALUES ('', ?, ?, 'ODUE', ?, ?, 'ODUE2', ?)}, {}, $code, @{ $rules{$rule} }
            ) if $rules{$rule};
            for my $choice (qw( no when_no_overdue when_no_overdue_causing_debarment )) {
                local $ENV{OVERRIDE_SYSPREF_AutoRemoveOverduesRestrictions} = $choice;
                for my $calendar ( 0, 1 ) {
                    local $ENV{OVERRIDE_SYSPREF_OverdueNoticeCalendar} = $calendar;
                    for my $due (@dues) {
                        $clear->();
                        $lend->( $items[0], '2026-12-01 23:59:00' );
                        $lend->( $items[1], $due ) if $due ne '-';
                        AddUniqueDebarment( { borrowernumber => $number, type => 'OVERDUES' } );
                        MarkIssueReturned(
                            $number, $items[0], undef, 0,
                            { skip_record_index => 1, skip_holds_queue => 1 }
                        );
                        my ($left) = $dbh->selectrow_array(
                            q{SELECT count(*) FROM borrower_debarments WHERE borrowernumber = ?}, {}, $number );
                        say join "\t", 'lift', $choice, $calendar, $rule, $due, $left ? 0 : 1;
                    }
                }
            }
        }
    }

    $clear->();
    for my $allowed ( 0, 5 ) {
        Koha::CirculationRules->set_rules(
            {
                branchcode   => $code,
                categorycode => $code,
                itemtype     => undef,
                rules        => {
                    issuelength => 14, maxissueqty => 9, lengthunit => 'days', renewalsallowed => $allowed,
                    renewalperiod => 14, noautorenewalbefore => 3,
                },
            }
        );
        for my $early ( 0, 1 ) {
            $dbh->do( q{DELETE FROM issues WHERE borrowernumber = ?}, {}, $number );
            $lend->( $items[1], dt_from_string->add( days => $early ? 10 : 1 )->strftime('%F 23:59:00'), 1 );
            for my $debt ( 0, 3, 6 ) {
                $dbh->do( q{DELETE FROM accountlines WHERE borrowernumber = ?}, {}, $number );
                $dbh->do(
                    q{INSERT INTO accountlines (borrowernumber, amount, amountoutstanding, debit_type_code, interface)
                      VALUES (?, ?, ?, 'MANUAL', 'intranet')}, {}, $number, $debt, $debt
                ) if $debt;
                for my $limit ( '', 0, 5 ) {
                    local $ENV{OVERRIDE_SYSPREF_FineNoRenewals} = $limit;
                    for my $blocks ( 0, 1 ) {
                        local $ENV{OVERRIDE_SYSPREF_FineNoRenewalsBlockAutoRenew} = $blocks;
                        my $patron = Koha::Patrons->find($number);
                        my $issue  = Koha::Checkouts->find( { itemnumber => $items[1] } );
                        my ( $ok, $error ) = CanBookBeRenewed( $patron, $issue, 0, 1 );
                        say join "\t", 'auto', $blocks, $limit eq '' ? '-' : $limit, $debt, $early, $allowed,
                            $ok ? 'ok' : $error;
                    }
                }
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules accountlines
    borrower_debarments repeatable_holidays statistics action_logs);
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + GREATEST((SELECT COALESCE(MAX(issue_id), 0) FROM old_issues),
                                                    (SELECT COALESCE(MAX(issue_id), 0) FROM issues))") );
die $failure if $failure;
