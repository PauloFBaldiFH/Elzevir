#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records when Koha's own code takes a payment with and without a payment type, for both
# values of `RequirePaymentType` (docs/specs/circulation/account.md, items 51 and 54;
# evolution roadmap item W2-13), for
# `crates/elzevir-store/tests/data/koha-payment-method-oracle.tsv`.
#
# Each case is `Koha::Account::pay` on a debt of a fictional patron, as
# `members/paycollect.pl` calls it. Everything is inserted inside one transaction that is
# undone at the end, and the next ids are put back, so the copy keeps none of it. The script
# prints one tab-separated line per case: the preference, the kind, the type given (`none`,
# one of the list, or one the list does not have), and the type the entry kept or the
# exception. No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use Koha::Account;
use Koha::Account::Lines;
use Koha::Database;
use Koha::Patron;

my $code   = 'FICTPAYM';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
$ENV{OVERRIDE_SYSPREF_UseCashRegisters}         = 0;
$ENV{OVERRIDE_SYSPREF_AutomaticEmailReceipts}   = 0;
$ENV{OVERRIDE_SYSPREF_FinesLog}                 = 0;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/payment_method.pl';
say "# RequirePaymentType\tkind\ttype given\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do(
        q{INSERT INTO authorised_values (category, authorised_value, lib) VALUES ('PAYMENT_TYPE', ?, 'Ficticio')},
        {}, $code
    );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    C4::Context->set_userenv( $patron->borrowernumber, 'oracle', $code, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my %who = ( user_id => $patron->borrowernumber, library_id => $code, interface => 'intranet' );
    for my $required ( 0, 1 ) {
        $ENV{OVERRIDE_SYSPREF_RequirePaymentType} = $required;
        for my $kind (qw(PAYMENT WRITEOFF)) {
            for my $given ( [ 'none', undef ], [ 'listed', $code ], [ 'not listed', 'FICTGONE' ] ) {
                my ( $name, $type ) = @$given;
                my $debit = $patron->account->add_debit( { %who, amount => 2, type => 'MANUAL' } );
                my $paid  = eval {
                    $schema->txn_do(
                        sub {
                            $patron->account->pay(
                                {
                                    amount       => 1,       lines      => [$debit], type => $kind,
                                    payment_type => $type,   library_id => $code,    interface => 'intranet',
                                }
                            );
                        }
                    );
                };
                my $why    = ref $@ || 'died';
                my $answer = $why;
                if ($paid) {
                    my $kept = Koha::Account::Lines->find( $paid->{payment_id} )->payment_type;
                    $answer = !defined $kept ? 'kept none' : $kept eq $code ? 'kept listed' : 'kept not listed';
                }
                say join "\t", $required, $kind, $name, $answer;
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers accountlines account_offsets authorised_values action_logs statistics);
die $failure if $failure;
