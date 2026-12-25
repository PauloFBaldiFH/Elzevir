#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what a patron whose enrolment ended may still do alone, and which debt stops a
# renewal (docs/specs/opac/patron-account.md, item 23a; docs/specs/circulation/renewal.md,
# item 2; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-expired-patron-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written. A fictional branch, a patron category, an Item type,
# a patron, a record, an Item, a loan and account lines are inserted inside one transaction
# that is undone at the end, and the next ids are put back. Days are counted from the day of
# the run. The script prints one tab-separated line per case:
#
# - `hold`: `BlockExpiredPatronOpacActions`, the days until the enrolment ends, the debt, and
#   what `Koha::Patron::can_place_holds`, which the OPAC asks, answers first;
# - `own`: the same preference and days, and whether `opac-renew.pl` answers `card_expired`;
# - `renew`: the same preference and days, whether the renewal is the cron's, whether the
#   loan is past `no_auto_renewal_after`, and what `CanBookBeRenewed` answers;
# - `debt`: `FineNoRenewalsIncludeCredits`, `FineNoRenewals`, what the patron owes, the
#   unused credit, whether the renewal is the cron's with `FineNoRenewalsBlockAutoRenew` on,
#   and what `CanBookBeRenewed` answers.
#
# The loan renews by itself only in the cron's cases: Koha gives the same `auto_` refusals to
# such a loan renewed by hand, which this recording leaves out.
#
# No patron data. Run it on the disposable oracle only, feeding it to `koha-shell <instance>`
# on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( CanBookBeRenewed );
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                 = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}           = 0;
local $ENV{OVERRIDE_SYSPREF_FineNoRenewalsIncludeCredits} = 1;
local $ENV{OVERRIDE_SYSPREF_FineNoRenewals}               = 5;
local $ENV{OVERRIDE_SYSPREF_maxoutstanding}               = 5;
local $ENV{OVERRIDE_SYSPREF_OverduesBlockRenewing}        = 'allow';
local $ENV{OVERRIDE_SYSPREF_RestrictionBlockRenewing}     = 0;
local $ENV{OVERRIDE_SYSPREF_UseRecalls}                   = 0;
local $ENV{OVERRIDE_SYSPREF_UnseenRenewals}               = 0;

my $code   = 'FICTGONE';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/expired_patron.pl";
say "# hold\tblocked\tends in\tdebt\tanswer";
say "# own\tblocked\tends in\tanswer";
say "# renew\tblocked\tends in\tcron\ttoo late\tanswer";
say "# debt\tcredits count\tlimit\towed\tcredit\tcron\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $number = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31', autorenew_checkouts => 1,
        }
    )->store->borrowernumber;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store->itemnumber;
    # Lent ten days ago and due tomorrow, so that no renewal is too soon.
    $dbh->do(
        q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due, auto_renew)
          VALUES (?, ?, ?, ?, ?, 1)}, {}, $number, $item, $code,
        dt_from_string->subtract( days => 10 )->strftime('%F 10:00:00'),
        dt_from_string->add( days => 1 )->strftime('%F 23:59:00')
    );
    my $rules = sub {
        my ($late) = @_;
        Koha::CirculationRules->set_rules(
            {
                branchcode   => $code,
                categorycode => $code,
                itemtype     => undef,
                rules        => {
                    issuelength => 14, maxissueqty => 9, lengthunit => 'days', renewalsallowed => 5,
                    renewalperiod => 14, noautorenewalbefore => 3, no_auto_renewal_after => $late ? 5 : undef,
                },
            }
        );
    };
    my $lines = sub {
        my ( $owed, $credit ) = @_;
        $dbh->do( q{DELETE FROM accountlines WHERE borrowernumber = ?}, {}, $number );
        $dbh->do(
            q{INSERT INTO accountlines (borrowernumber, amount, amountoutstanding, debit_type_code, interface)
              VALUES (?, ?, ?, 'MANUAL', 'intranet')}, {}, $number, $owed, $owed
        ) if $owed;
        $dbh->do(
            q{INSERT INTO accountlines (borrowernumber, amount, amountoutstanding, credit_type_code, interface)
              VALUES (?, ?, ?, 'CREDIT', 'intranet')}, {}, $number, -$credit, -$credit
        ) if $credit;
    };
    my $ends = sub {
        my ($days) = @_;
        $dbh->do(
            q{UPDATE borrowers SET dateexpiry = ? WHERE borrowernumber = ?}, {},
            dt_from_string->add( days => $days )->ymd, $number
        );
    };
    my $answer = sub {
        my ($cron) = @_;
        $dbh->do( q{UPDATE issues SET auto_renew = ? WHERE itemnumber = ?}, {}, $cron, $item );
        my ( $ok, $error ) = CanBookBeRenewed(
            Koha::Patrons->find($number), Koha::Checkouts->find( { itemnumber => $item } ), 0, $cron
        );
        return $ok ? 'ok' : $error;
    };

    for my $blocked ( '', 'hold', 'renew', 'hold,renew', 'renew , hold', 'ill_request' ) {
        local $ENV{OVERRIDE_SYSPREF_BlockExpiredPatronOpacActions} = $blocked;
        for my $days ( -1, 0, 1 ) {
            $ends->($days);
            for my $debt ( 0, 6 ) {
                $lines->( $debt, 0 );
                my $result = Koha::Patrons->find($number)->can_place_holds;
                my ($first) = @{ $result->messages };
                say join "\t", 'hold', $blocked, $days, $debt, $first ? $first->message : 'ok';
            }
            $lines->( 0, 0 );
            my $patron = Koha::Patrons->find($number);
            say join "\t", 'own', $blocked, $days,
                   $patron->category->effective_BlockExpiredPatronOpacActions_contains('renew')
                && $patron->is_expired ? 'card_expired' : 'ok';
            for my $late ( 0, 1 ) {
                $rules->($late);
                say join "\t", 'renew', $blocked, $days, $_, $late, $answer->($_) for 0, 1;
            }
        }
    }

    local $ENV{OVERRIDE_SYSPREF_BlockExpiredPatronOpacActions} = '';
    local $ENV{OVERRIDE_SYSPREF_FineNoRenewalsBlockAutoRenew}  = 1;
    $ends->(1);
    $rules->(0);
    for my $counts ( 0, 1 ) {
        local $ENV{OVERRIDE_SYSPREF_FineNoRenewalsIncludeCredits} = $counts;
        for my $limit ( 0, 5 ) {
            local $ENV{OVERRIDE_SYSPREF_FineNoRenewals} = $limit;
            for my $owed ( 0, 5, 6 ) {
                for my $credit ( 0, 1, 7 ) {
                    $lines->( $owed, $credit );
                    say join "\t", 'debt', $counts, $limit, $owed, $credit, $_, $answer->($_) for 0, 1;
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
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules accountlines statistics action_logs);
# Koha archives issues under the same ids, so the next one goes past the archived ones too.
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + GREATEST((SELECT COALESCE(MAX(issue_id), 0) FROM old_issues),
                                                    (SELECT COALESCE(MAX(issue_id), 0) FROM issues))") );
die $failure if $failure;
