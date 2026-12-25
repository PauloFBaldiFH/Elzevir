#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha adds up when a cash register is cashed up, for the evolution roadmap
# item W7-02 (docs/specs/circulation/cash-register.md), in
# `crates/elzevir-store/tests/data/koha-cash-register-oracle.tsv`: payments in cash, by card
# and with no method, a payment at no register, a refund handed over and one left as credit,
# a payment voided before and after the cash-up, a write-off, and the payments of the very
# second of a cash-up.
#
# The preferences are given to this process only (`OVERRIDE_SYSPREF_`). A fictional branch,
# its category, one patron and one register are inserted inside one transaction that is
# undone at the end. The time of the database session is set for each step, so that nothing
# depends on how fast the script runs. Nothing is sent: messages, jobs and the index are cut
# off. The script prints two kinds of tab-separated lines, amounts in cents:
#   line     time, what was done, credit or debit type, method, register (yes or no), amount
#   cashup   time, the amount written, then the summary read back: what came in, what went
#            out, the total, and the total of each method
# and `refused` for what Koha does not take. Run it on the disposable oracle only, feeding
# it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use Koha::Account;
use Koha::Account::Lines;
use Koha::Cash::Register;
use Koha::Database;
use Koha::Patron;

my $code   = 'FICTCSH';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

{
    no warnings qw( redefine once );
    require C4::Letters;
    require Koha::BackgroundJob;
    *Koha::BackgroundJob::enqueue     = sub { return };
    *C4::Letters::EnqueueLetter       = sub { return };
    *C4::Letters::SendQueuedMessages  = sub { die 'nothing is sent' };
}

sub cents { return sprintf '%d', ( $_[0] // 0 ) * 100 + ( ( $_[0] // 0 ) < 0 ? -0.5 : 0.5 ) }

my $now;

sub at {
    ($now) = @_;
    $dbh->do( 'SET timestamp = UNIX_TIMESTAMP(?)', {}, "2026-12-07 $now" );
    return;
}

sub show {
    my ( $what, @lines ) = @_;
    for my $line (@lines) {
        $line->discard_changes;
        say join "\t", 'line', $now, $what, $line->credit_type_code // $line->debit_type_code,
            $line->payment_type // '-', $line->register_id ? 'yes' : 'no', cents( $line->amount );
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
    # The methods, whatever the oracle has: the summary lists only those of the list.
    $dbh->do(q{DELETE FROM authorised_values WHERE category = 'PAYMENT_TYPE'});
    $dbh->do(
        q{INSERT INTO authorised_values (category, authorised_value, lib) VALUES ('PAYMENT_TYPE', ?, ?)}, {}, @$_
    ) for ( [ 'CASH', 'Cash' ], [ 'CARD', 'Card' ] );
    local $ENV{OVERRIDE_SYSPREF_UseCashRegisters}     = 1;
    local $ENV{OVERRIDE_SYSPREF_RequireCashRegister}  = 0;
    local $ENV{OVERRIDE_SYSPREF_AccountAutoReconcile} = 0;
    local $ENV{OVERRIDE_SYSPREF_FinesLog}             = 0;

    at('08:00:00');
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio',
            cardnumber   => $code, dateexpiry => '2099-12-31',
        }
    )->store->get_from_storage;
    my $staff = $patron->borrowernumber;
    C4::Context->set_userenv( $staff, 'oracle', $code, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $register = Koha::Cash::Register->new(
        { name => 'Balcao', description => '', branch => $code, starting_float => '50.00' } )->store;
    $register->discard_changes;

    my $account = $patron->account;
    my $charge  = sub {
        my ( $amount, $type ) = @_;
        return $account->add_debit(
            { amount => $amount, type => $type, interface => 'intranet', library_id => $code, user_id => $staff } );
    };
    my $pay = sub {
        my ( $what, $amount, $method, $at_register, $debit, $type ) = @_;
        my $paid = eval {
            $account->pay(
                {
                    amount        => $amount,  library_id => $code,
                    payment_type  => $method,  interface  => 'intranet',
                    lines         => [$debit], user_id    => $staff,
                    cash_register => $at_register ? $register->id : undef,
                    ( $type ? ( type => $type ) : () ),
                }
            );
        };
        if ( !$paid ) {
            say join "\t", 'refused', $now, $what, ref $@ || $@;
            return;
        }
        my $line = Koha::Account::Lines->find( $paid->{payment_id} );
        show( $what, $line );
        return $line;
    };
    my $void = sub {
        my ( $what, $line ) = @_;
        show( $what, $line->void( { interface => 'intranet', staff_id => $staff, branch => $code } ) );
    };
    my $refund = sub {
        my ( $what, $debit, $amount, $handed ) = @_;
        my $credit = $debit->discard_changes->reduce(
            {
                reduction_type => 'REFUND', branch => $code, staff_id => $staff,
                interface      => 'intranet', amount => $amount,
            }
        );
        show( $what, $credit );
        show(
            $what,
            $credit->discard_changes->payout(
                {
                    payout_type => $handed, branch    => $code, staff_id => $staff,
                    interface   => 'intranet', amount => $amount, cash_register => $register->id,
                }
            )
        ) if $handed;
    };
    my $cashup = sub {
        my $amount = $register->outstanding_accountlines->total;
        my $done   = $register->add_cashup( { manager_id => $staff, amount => $amount } );
        say join "\t", 'cashup', $now, cents($amount), summary($done);
        return $done;
    };

    my @debit = map { $charge->( $_, 'MANUAL' ) } ( 10, 20.10, 5.25, 7, 9.99, 3, 4, 6, 8 );
    $charge->( 1, 'OVERDUE' );

    at('09:00:00');
    my $cash = $pay->( 'cash', '10.00', 'CASH', 1, $debit[0] );
    $pay->( 'card',             '20.10', 'CARD', 1, $debit[1] );
    $pay->( 'no_method',        '5.25',  undef,  1, $debit[2] );
    $pay->( 'card_no_register', '7.00',  'CARD', 0, $debit[3] );
    $pay->( 'cash_no_register', '9.99',  'CASH', 0, $debit[4] );
    $pay->( 'writeoff',         '3.00',  undef,  0, $debit[5], 'WRITEOFF' );
    at('10:00:00');
    $refund->( 'refund_handed', $debit[0], '2.50', 'CASH' );
    $refund->( 'refund_kept',   $debit[1], '1.10' );
    at('11:00:00');
    my $wrong = $pay->( 'cash_then_void', '4.00', 'CASH', 1, $debit[6] );
    at('11:05:00');
    $void->( 'void_same_day', $wrong );
    at('12:00:00');
    my $first = $cashup->();

    # The same second as the cash-up, after it.
    $pay->( 'same_second', '6.00', 'CASH', 1, $debit[7] );
    at('13:00:00');
    $pay->( 'afternoon', '8.00', 'CASH', 1, $debit[8] );
    $void->( 'void_of_morning', $cash );
    at('14:00:00');
    my $second = $cashup->();
    say join "\t", 'reread', $now, 'first', summary($first);
    at('15:00:00');
    $cashup->();
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do('SET timestamp = DEFAULT');
die $failure if $failure;

sub summary {
    my ($done) = @_;
    my $read = $done->summary;
    return join "\t", cents( $read->{income_total} ), cents( $read->{payout_total} ), cents( $read->{total} ),
        join ',', map { $_->{payment_type} . '=' . cents( $_->{total} ) } @{ $read->{total_grouped} };
}
