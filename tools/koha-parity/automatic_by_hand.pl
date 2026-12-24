#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what happens when someone renews by hand a loan that renews itself, and which loans
# a checkout marks for that (docs/specs/circulation/renewal.md, item 2c;
# docs/specs/circulation/automatic-renewal.md, item 1; evolution roadmap item W2-28), in
# `crates/elzevir-domain/tests/data/koha-automatic-by-hand-oracle.tsv`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written. A fictional branch, a patron category, an Item type,
# a patron, a record, an Item, loans and account lines are inserted inside one transaction
# that is undone at the end, and the next ids are put back. Days are counted from the day of
# the run. The script prints one tab-separated line per case:
#
# - `renew`: whether the loan is marked, whether the patron has automatic renewal on, whether
#   the staff override, whether the enrolment ended (with `BlockExpiredPatronOpacActions` at
#   `renew`), which rule ends the automatic renewals (`-`, `after` or `limit`), the debt (with
#   `FineNoRenewalsBlockAutoRenew` on and `FineNoRenewals` 5), the renewals allowed (`0` or
#   `5`), and what `CanBookBeRenewed` answers without the cron;
# - `mark`: the `auto_renew` rule (`-` for none), whether the desk asked for it, and whether
#   `AddIssue` marked the loan.
#
# No patron data. Run it on the disposable oracle only, feeding it to `koha-shell <instance>`
# on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( AddIssue CanBookBeRenewed );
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
local $ENV{OVERRIDE_SYSPREF_FineNoRenewalsBlockAutoRenew}  = 1;
local $ENV{OVERRIDE_SYSPREF_BlockExpiredPatronOpacActions} = 'renew';
local $ENV{OVERRIDE_SYSPREF_OverduesBlockRenewing}        = 'allow';
local $ENV{OVERRIDE_SYSPREF_RestrictionBlockRenewing}     = 0;
local $ENV{OVERRIDE_SYSPREF_UseRecalls}                   = 0;
local $ENV{OVERRIDE_SYSPREF_UnseenRenewals}               = 0;

my $code   = 'FICTAUTO';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/automatic_by_hand.pl";
say "# renew\tmarked\tpatron on\toverride\texpired\tended by\tdebt\tallowed\tanswer";
say "# mark\trule\tasked\tmarked";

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
        my (%values) = @_;
        Koha::CirculationRules->set_rules(
            {
                branchcode   => $code,
                categorycode => $code,
                itemtype     => undef,
                rules        => {
                    issuelength => 14, maxissueqty => 9, lengthunit => 'days', renewalsallowed => 5,
                    renewalperiod => 14, noautorenewalbefore => 3, no_auto_renewal_after => undef,
                    no_auto_renewal_after_hard_limit => undef, auto_renew => undef, %values,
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
    my %ended = (
        '-'   => {},
        after => { no_auto_renewal_after            => 5 },
        limit => { no_auto_renewal_after_hard_limit => dt_from_string->subtract( days => 1 )->ymd },
    );
    for my $allowed ( 0, 5 ) {
        for my $by ( '-', 'after', 'limit' ) {
            $rules->( %{ $ended{$by} }, renewalsallowed => $allowed );
            for my $marked ( 0, 1 ) {
                $dbh->do( q{UPDATE issues SET auto_renew = ? WHERE itemnumber = ?}, {}, $marked, $item );
                for my $on ( 0, 1 ) {
                    $dbh->do( q{UPDATE borrowers SET autorenew_checkouts = ? WHERE borrowernumber = ?},
                        {}, $on, $number );
                    for my $expired ( 0, 1 ) {
                        $ends->( $expired ? -1 : 1 );
                        for my $debt ( 0, 6 ) {
                            $lines->( $debt, 0 );
                            for my $override ( 0, 1 ) {
                                my ( $ok, $error ) = CanBookBeRenewed(
                                    Koha::Patrons->find($number),
                                    Koha::Checkouts->find( { itemnumber => $item } ), $override
                                );
                                say join "\t", 'renew', $marked, $on, $override, $expired, $by, $debt, $allowed,
                                    $ok ? 'ok' : $error;
                            }
                        }
                    }
                }
            }
        }
    }

    $ends->(100);
    $lines->( 0, 0 );
    for my $rule ( undef, '', 0, 1 ) {
        $rules->( auto_renew => $rule );
        for my $asked ( 0, 1 ) {
            $dbh->do( q{DELETE FROM issues WHERE itemnumber = ?}, {}, $item );
            my $issue = AddIssue(
                Koha::Patrons->find($number), $code, undef, undef, undef, undef,
                { auto_renew => $asked }
            );
            say join "\t", 'mark', defined $rule ? $rule : '-', $asked, $issue->get_from_storage->auto_renew;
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
