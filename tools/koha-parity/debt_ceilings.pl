#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha's own code applies the four debt ceilings of the policy choices group
# "Debt and fines" (docs/specs/operations/policy-choices.md, item 23; evolution roadmap
# item W1-8b), for `crates/elzevir-domain/tests/data/koha-debt-ceilings-oracle.tsv`:
#
# - `noissuescharge`, through `Koha::Patron::is_patron_inside_charge_limits`, which
#   `C4::Circulation::CanBookBeIssued` reads;
# - `FineNoRenewals`, through `C4::Circulation::CanBookBeRenewed`;
# - `maxoutstanding`, through `Koha::Patron::can_place_holds`;
# - `MaxFine`, through `C4::Overdues::UpdateFine`.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written. A fictional branch, patron category, Item type, patron, record, Item, loan and
# account lines are inserted inside one transaction that is undone at the end, and the next
# ids are put back, so the copy keeps none of it. The script prints one tab-separated line
# per case: the check, the preference's text, the debt in cents, the fine asked and the
# loan's fine before (MaxFine only), and Koha's answer. No patron data. Run it on the
# disposable oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue CanBookBeRenewed );
use C4::Overdues qw( UpdateFine );
use Koha::CirculationRules;
use Koha::Database;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTDEBT';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

# The preference texts tried: empty and `0` are false in Perl, `0.00` is true.
my @limits = ( '', '0', '0.00', '5', '5.99', '6', '100' );

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/debt_ceilings.pl";
say "# check\tpreference\tdebt\tfine asked\tfine before\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        {
            branchcode   => $code,
            categorycode => $code,
            itemtype     => undef,
            rules        => {
                issuelength     => 14,
                renewalperiod   => 14,
                renewalsallowed => 5,
                maxissueqty     => 5,
                lengthunit      => 'days',
            },
        }
    );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store;
    my $issue = AddIssue( $patron, $code );

    # The patron owes exactly `cents` in one manual debit.
    my $owe = sub {
        my ($cents) = @_;
        $dbh->do( q{DELETE FROM accountlines WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
        return unless $cents;
        $dbh->do(
            q{INSERT INTO accountlines (borrowernumber, amount, amountoutstanding, debit_type_code, status, date, interface)
              VALUES (?, ?, ?, 'MANUAL', NULL, NOW(), 'intranet')}, {}, $patron->borrowernumber,
            $cents / 100, $cents / 100
        );
    };
    for my $limit (@limits) {
        for my $debt ( 0, 1, 599, 600, 601 ) {
            $owe->($debt);
            {
                local $ENV{OVERRIDE_SYSPREF_noissuescharge} = $limit;
                my $over = $patron->is_patron_inside_charge_limits->{noissuescharge}->{overlimit} ? 1 : 0;
                say join "\t", 'noissuescharge', $limit, $debt, '', '', $over ? 'over' : 'inside';
            }
            {
                local $ENV{OVERRIDE_SYSPREF_FineNoRenewals} = $limit;
                my ( $ok, $error ) = CanBookBeRenewed( $patron, $issue );
                say join "\t", 'FineNoRenewals', $limit, $debt, '', '', $ok ? 'renews' : $error;
            }
            {
                local $ENV{OVERRIDE_SYSPREF_maxoutstanding} = $limit;
                my $result = $patron->can_place_holds;
                my $debt_limit = grep { $_->message eq 'debt_limit' } @{ $result->messages };
                say join "\t", 'maxoutstanding', $limit, $debt, '', '', $debt_limit ? 'debt_limit' : 'places';
            }
        }
    }
    # MaxFine: other overdue fines of `other` cents, the loan's fine at `before` (none
    # when 0), and a new fine of `asked`; the answer is the loan's fine after.
    for my $limit (@limits) {
        for my $other ( 0, 300, 1000 ) {
            for my $before ( 0, 200 ) {
                for my $asked ( 200, 500 ) {
                    $dbh->do( q{DELETE FROM accountlines WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
                    if ($other) {
                        $dbh->do(
                            q{INSERT INTO accountlines (borrowernumber, amount, amountoutstanding, debit_type_code, status, date, interface)
                              VALUES (?, ?, ?, 'OVERDUE', 'RETURNED', NOW(), 'intranet')}, {}, $patron->borrowernumber,
                            $other / 100, $other / 100
                        );
                    }
                    if ($before) {
                        $dbh->do(
                            q{INSERT INTO accountlines (borrowernumber, issue_id, itemnumber, amount, amountoutstanding, debit_type_code, status, date, interface)
                              VALUES (?, ?, ?, ?, ?, 'OVERDUE', 'UNRETURNED', NOW(), 'intranet')}, {}, $patron->borrowernumber,
                            $issue->issue_id, $item->itemnumber, $before / 100, $before / 100
                        );
                    }
                    local $ENV{OVERRIDE_SYSPREF_MaxFine} = $limit;
                    UpdateFine(
                        {
                            issue_id       => $issue->issue_id, itemnumber => $item->itemnumber,
                            borrowernumber => $patron->borrowernumber, amount => $asked / 100, due => '',
                        }
                    );
                    my ($after) = $dbh->selectrow_array(
                        q{SELECT amount FROM accountlines WHERE issue_id = ? AND status = 'UNRETURNED'}, {},
                        $issue->issue_id
                    );
                    say join "\t", 'MaxFine', $limit, $other, $asked, $before,
                        defined $after ? sprintf( '%d', $after * 100 + 0.5 ) : 'none';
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
    for qw(borrowers biblio biblioitems biblio_metadata items issues accountlines account_offsets
    circulation_rules statistics action_logs);
die $failure if $failure;
