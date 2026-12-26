#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the number Koha gives to a credit (`AutoCreditNumber`), for the evolution roadmap
# item W7-02 (docs/specs/circulation/receipts.md), in
# `crates/elzevir-store/tests/data/koha-receipt-number-oracle.tsv`: each way of numbering,
# the turn of the month and of the year, two branches, a type of credit that takes no
# number, a void, a change from one way to another and back, and what follows 9999.
#
# The preferences are given to this process only (`OVERRIDE_SYSPREF_`). Two fictional
# branches, their category and one patron are inserted inside one transaction that is undone
# at the end, where the numbers the oracle may have are also put aside. Nothing is sent:
# messages, jobs and the index are cut off. It prints tab-separated lines:
#   way, moment, branch at the desk, what was done, type of the credit, its number or `-`
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Context;
use DateTime;
use Koha::Account;
use Koha::Account::CreditTypes;
use Koha::Account::Lines;
use Koha::Database;
use Koha::DateUtils;
use Koha::Patron;

my @codes  = qw( FICTRA FICTRB );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

my $moment = '2026-12-07 10:00:00';
{
    no warnings qw( redefine once );
    require C4::Letters;
    require Koha::BackgroundJob;
    *Koha::BackgroundJob::enqueue    = sub { return };
    *C4::Letters::EnqueueLetter      = sub { return };
    *C4::Letters::SendQueuedMessages = sub { die 'nothing is sent' };

    # `Koha::Account::Line::store` asks the day with no argument.
    my $real = \&Koha::DateUtils::dt_from_string;
    *Koha::Account::Line::dt_from_string = sub { return $real->( @_ ? @_ : ( $moment, 'sql' ) ) };
}

$schema->storage->txn_begin;
eval {
    $dbh->do('UPDATE accountlines SET credit_number = NULL WHERE credit_number IS NOT NULL');
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ ) for @codes;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $codes[0]
    );
    local $ENV{OVERRIDE_SYSPREF_UseCashRegisters}     = 0;
    local $ENV{OVERRIDE_SYSPREF_AccountAutoReconcile} = 0;
    local $ENV{OVERRIDE_SYSPREF_FinesLog}             = 0;
    local $ENV{OVERRIDE_SYSPREF_AutoCreditNumber}     = '';

    my $patron = Koha::Patron->new(
        {
            categorycode => $codes[0], branchcode => $codes[0], surname => 'Ficticio',
            cardnumber   => $codes[0], dateexpiry => '2099-12-31',
        }
    )->store->get_from_storage;
    my $staff   = $patron->borrowernumber;
    my $account = $patron->account;
    my ( $way, $branch ) = ( '', $codes[0] );

    my $numbered = sub {
        my (%on) = @_;
        $dbh->do( 'UPDATE account_credit_types SET credit_number_enabled = ? WHERE code = ?', {}, $on{$_}, $_ )
            for keys %on;
    };
    my $desk = sub {
        ( $way, $moment, $branch ) = @_;
        $ENV{OVERRIDE_SYSPREF_AutoCreditNumber} = $way;
        C4::Context->set_userenv( $staff, 'oracle', $codes[0], 'Oracle', 'Oracle', $branch, 'Ficticia', 0, '', '', '' );
    };
    my $show = sub {
        my ( $what, $line ) = @_;
        $line->discard_changes;
        say join "\t", $way || '-', $moment, $branch, $what,
            $line->credit_type_code // $line->debit_type_code, $line->credit_number // '-';
        return $line;
    };
    my $credit = sub {
        my ( $what, $type ) = @_;
        my $line = eval {
            Koha::Account::Lines->find(
                $account->pay(
                    {
                        amount => 1, library_id => $branch, interface => 'intranet', user_id => $staff,
                        type   => $type // 'PAYMENT',
                    }
                )->{payment_id}
            );
        } or do { say join "\t", $way, $moment, $branch, $what, 'refused', ref $@ || $@; return };
        return $show->( $what, $line );
    };
    my $set = sub {
        my ( $what, $line, $number ) = @_;
        $dbh->do( 'UPDATE accountlines SET credit_number = ? WHERE accountlines_id = ?', {}, $number, $line->id );
        $show->( $what, $line );
    };

    $numbered->( PAYMENT => 0, WRITEOFF => 0 );
    $desk->( 'incremental', '2026-12-07 10:00:00', $codes[0] );
    $credit->('no type is marked');
    $numbered->( PAYMENT => 1 );
    $desk->( '', '2026-12-07 10:01:00', $codes[0] );
    $credit->('no way was chosen');

    $desk->( 'incremental', '2026-12-07 10:02:00', $codes[0] );
    $credit->('first');
    my $second = $credit->('second');
    $credit->( 'a type that is not marked', 'WRITEOFF' );
    $show->( 'void', $second->void( { interface => 'intranet', staff_id => $staff, branch => $branch } ) );
    $show->( 'the payment that was voided', $second );
    $desk->( 'incremental', '2026-12-07 10:03:00', $codes[1] );
    my $third = $credit->('after a void, at the other branch');
    $set->( 'nine thousand and more', $third, '9999' );
    $credit->('after 9999');
    $credit->('and the next');

    $desk->( 'annual', '2026-12-31 18:00:00', $codes[0] );
    $credit->('first of the way');
    $desk->( 'annual', '2026-12-31 18:01:00', $codes[1] );
    $credit->('at the other branch');
    $desk->( 'annual', '2027-01-02 09:00:00', $codes[0] );
    $credit->('the next year');
    $numbered->( WRITEOFF => 1 );
    $credit->( 'a type that is marked now', 'WRITEOFF' );
    my $last = $credit->('one sequence for the types');
    $set->( 'nine thousand and more', $last, '2027-9999' );
    $credit->('after 9999');
    $credit->('and the next');

    $desk->( 'branchyyyymmincr', '2026-12-31 18:00:00', $codes[0] );
    $credit->('first of the way');
    $credit->('second');
    $desk->( 'branchyyyymmincr', '2026-12-31 18:01:00', $codes[1] );
    $credit->('at the other branch');
    $desk->( 'branchyyyymmincr', '2027-01-02 09:00:00', $codes[0] );
    $credit->('the next month');
    $last = $credit->('second');
    $set->( 'nine thousand and more', $last, 'FICTRA2027019999' );
    $credit->('after 9999');
    $credit->('and the next');

    $desk->( 'incremental', '2027-01-02 09:10:00', $codes[0] );
    $credit->('back to the first way');
    1;
} or warn $@;
$schema->storage->txn_rollback;
