#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's own code leaves on a patron's account after manual charges and
# credits, discounts, payments, refunds and voids (docs/specs/circulation/account.md, items
# 38 to 49; evolution roadmap item W2-12), for
# `crates/elzevir-store/tests/data/koha-manual-account-oracle.tsv`.
#
# Each case is a list of steps on the empty account of a fictional patron, through
# `Koha::Account::add_debit`, `add_credit`, `pay` and `reconcile_balance`, and
# `Koha::Account::Line::reduce`, `payout` and `void`, in the order `members/maninvoice.pl`,
# `mancredit.pl`, `pay.pl`, `paycollect.pl` and `boraccount.pl` call them, and
# `C4::Overdues::UpdateFine`. Everything is inserted inside one transaction that is undone
# at the end, and the next ids are put back, so the copy keeps none of it. The script prints
# one tab-separated line per step: the case, the step, what the patron owes, what waits in
# credits, and the lines of the account in order, as `type amount outstanding` in cents; a
# step Koha dies in prints `error` and ends its case. No patron data. Run it on the
# disposable oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue );
use C4::Overdues qw( UpdateFine );
use Koha::Account;
use Koha::Account::Lines;
use Koha::CirculationRules;
use Koha::Database;
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTACCT';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
$ENV{OVERRIDE_SYSPREF_UseCashRegisters}     = 0;
$ENV{OVERRIDE_SYSPREF_AccountAutoReconcile} = 0;
$ENV{OVERRIDE_SYSPREF_MaxFine}              = '';
$ENV{OVERRIDE_SYSPREF_FinesLog}             = 0;

# A step is `what line amount`: `line` counts the account's lines from 1, and is `-` for a
# step about none.
my @cases = (
    [ 'charge, discount, pay, refund', 'charge - 1000', 'discount 1 200', 'pay 1 800', 'handed 1 800' ],
    [
        'credits wait and are used', 'charge - 500', 'charge - 300', 'credit - 200', 'credit - 900', 'use - 0',
        'charge - 100', 'use - 0'
    ],
    [ 'refund kept, charge owing',     'charge - 1000', 'pay 1 400',  'kept 1 400' ],
    [ 'refund kept, charge paid',      'charge - 500',  'pay 1 500',  'kept 1 300', 'kept 1 200' ],
    [ 'refund kept, then used',        'charge - 500',  'pay 1 500',  'kept 1 500', 'charge - 200', 'use - 0' ],
    [ 'manual credit voided',          'charge - 500',  'credit - 200', 'use - 0',  'void 2 0' ],
    [ 'discount voided',               'charge - 1000', 'discount 1 300', 'void 2 0' ],
    [ 'refund handed, then voided',    'charge - 1000', 'pay 1 1000', 'handed 1 1000', 'void 3 0' ],
    [ 'discount of the whole charge',  'charge - 700',  'discount 1 700' ],
    [ 'refund handed, charge owing',   'charge - 1000', 'pay 1 400',  'handed 1 400' ],
    [ 'refund of a write-off',         'charge - 1000', 'writeoff 1 1000', 'handed 1 1000' ],
    [ 'discount on a growing fine',    'fine - 200',    'discount 1 100', 'fine - 300' ],
);

my $cents = sub { sprintf '%.0f', $_[0] * 100 };

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/manual_account.pl';
say "# case\tstep\towed\tcredit waiting\tlines";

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
            branchcode => $code, categorycode => $code, itemtype => undef,
            rules => { issuelength => 14, maxissueqty => 5, lengthunit => 'days' },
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
    # The staff member the screens name; the fictional patron stands in for one.
    C4::Context->set_userenv( $patron->borrowernumber, 'oracle', $code, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my %who   = ( user_id => $patron->borrowernumber, library_id => $code, interface => 'intranet' );
    my %staff = ( staff_id => $patron->borrowernumber, branch => $code, interface => 'intranet' );

    my @lines = ();
    my $line  = sub { Koha::Account::Lines->find( $lines[ $_[0] - 1 ] ) };
    my %step  = (
        charge   => sub { $patron->account->add_debit( { %who, amount => $_[1], type => 'MANUAL' } ) },
        credit   => sub { $patron->account->add_credit( { %who, amount => $_[1], type => 'CREDIT' } ) },
        use      => sub { $patron->account->reconcile_balance },
        pay      => sub { $patron->account->pay( { amount => $_[1], lines => [ $line->( $_[0] ) ], library_id => $code, interface => 'intranet' } ) },
        writeoff => sub { $patron->account->pay( { amount => $_[1], lines => [ $line->( $_[0] ) ], type => 'WRITEOFF', library_id => $code, interface => 'intranet' } ) },
        discount => sub { $line->( $_[0] )->reduce( { %staff, reduction_type => 'DISCOUNT', amount => $_[1] } ) },
        kept     => sub { $line->( $_[0] )->reduce( { %staff, reduction_type => 'REFUND',   amount => $_[1] } ) },
        handed   => sub {
            $line->( $_[0] )->reduce( { %staff, reduction_type => 'REFUND', amount => $_[1] } )
                ->payout( { %staff, payout_type => 'CASH', amount => $_[1] } );
        },
        void => sub { $line->( $_[0] )->void( {%staff} ) },
        fine => sub {
            UpdateFine(
                {
                    issue_id => $issue->issue_id, itemnumber => $item->itemnumber,
                    borrowernumber => $patron->borrowernumber, amount => $_[1], due => '',
                }
            );
        },
    );
    for my $case (@cases) {
        my ( $name, @steps ) = @$case;
        $dbh->do( q{DELETE FROM accountlines WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
        @lines = ();
        for my $text (@steps) {
            my ( $what, $which, $amount ) = split / /, $text;
            # A step of its own transaction, as the screens give each action one.
            my $done = eval {
                $schema->txn_do( sub { $step{$what}->( $which, $amount / 100 ) } );
                1;
            };
            my $why = ref $@ || 'died';
            unless ($done) {
                say join "\t", $name, $text, 'error', '', $why;
                last;
            }
            my $rows = $dbh->selectall_arrayref(
                q{SELECT accountlines_id, coalesce(debit_type_code, credit_type_code), amount, amountoutstanding
                  FROM accountlines WHERE borrowernumber = ? ORDER BY accountlines_id}, {}, $patron->borrowernumber
            );
            @lines = map { $_->[0] } @$rows;
            my ( $owed, $waiting ) = ( 0, 0 );
            for (@$rows) { $_->[3] > 0 ? ( $owed += $_->[3] ) : ( $waiting -= $_->[3] ) }
            say join "\t", $name, $text, $cents->($owed), $cents->($waiting),
                join '; ', map { join ' ', $_->[1], $cents->( $_->[2] ), $cents->( $_->[3] ) } @$rows;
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
