#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which failed notices restrict a patron in Koha (docs/specs/circulation/notices.md,
# items 17a to 17e; evolution roadmap item W2-25), in
# `crates/elzevir-store/tests/data/koha-failed-notices-oracle.tsv`.
#
# Koha's own job, `misc/cronjobs/restrict_patrons_with_failed_notices.pl --confirm`, runs
# here inside this script's transaction, once for each case, with
# `RestrictPatronsWithFailedNotices` given by `OVERRIDE_SYSPREF_*`. Each line has the
# preference, what the patron's queue holds (transport, status, failure code and days since
# it was queued), the restrictions before, and after the job the restrictions with their
# comments and ends, and whether the patron is debarred.
#
# A fictional branch, category and patrons are inserted inside one transaction that is
# undone at the end; only the next ids stay further ahead. The job is kept to the messages
# of these patrons, so no other patron is read. Run it on the disposable oracle only,
# feeding it to `koha-shell library`.
use Modern::Perl;

# The job ends with `exit`, which must not end this script before it undoes everything.
BEGIN {
    *CORE::GLOBAL::exit = sub { die "exit\n" };
}
use C4::Context;
use Koha::Database;
use Koha::Notice::Messages;
use Koha::Patron;
use Koha::Patron::Debarments qw( AddDebarment );
use Koha::Patrons;

my $code   = 'FICTNOT';
my $job    = '/usr/share/koha/bin/cronjobs/restrict_patrons_with_failed_notices.pl';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my $patron;

{
    no warnings qw( redefine once );
    my $failed = \&Koha::Notice::Messages::get_failed_notices;
    *Koha::Notice::Messages::get_failed_notices = sub {
        return $failed->(@_)->search( { borrowernumber => $patron->borrowernumber } );
    };
}

die "no $job\n" unless -r $job;
say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/failed_notice_restrictions.pl";
say "# preference\tqueue\tbefore\tafter\tdebarred";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    my $number = 0;
    my $case   = sub {
        my ( $on, $queue, @before ) = @_;
        local $ENV{OVERRIDE_SYSPREF_RestrictPatronsWithFailedNotices} = $on;
        $number++;
        $patron = Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', firstname => 'Leitor',
                cardnumber   => "$code-$number", dateexpiry => '2099-12-31',
            }
        )->store;
        for my $before (@before) {
            my ( $type, $comment, $expiration ) = @$before;
            AddDebarment(
                {
                    borrowernumber => $patron->borrowernumber, type => $type, comment => $comment,
                    expiration     => $expiration,
                }
            );
        }
        for my $message (@$queue) {
            my ( $transport, $status, $failure, $days ) = @$message;
            $dbh->do(
                q{INSERT INTO message_queue (borrowernumber, subject, content, message_transport_type, status,
                                             failure_code, time_queued)
                  VALUES (?, 'Ficticio', 'Ficticio', ?, ?, ?, DATE_SUB(NOW(), INTERVAL ? DAY))},
                {}, $patron->borrowernumber, $transport, $status, $failure, $days
            );
        }
        {
            local @ARGV = ('--confirm');
            local $@;
            do $job;
            die $@ if $@ && $@ ne "exit\n";
        }
        my $rows = $dbh->selectall_arrayref(
            q{SELECT type, comment, expiration FROM borrower_debarments WHERE borrowernumber = ?
              ORDER BY type, comment}, {}, $patron->borrowernumber
        );
        my $show = sub {
            return join( '; ', map { join ',', map { $_ // '-' } @$_ } @_ ) || 'none';
        };
        say join "\t", $on, $show->(@$queue), $show->(@before), $show->(@$rows),
            Koha::Patrons->find( $patron->borrowernumber )->is_debarred // 'no';
    };

    $case->( 0, [ [ 'email', 'failed', 'SENDMAIL', 0 ] ] );
    for my $transport (qw( email sms print )) {
        $case->( 1, [ [ $transport, 'failed', 'SENDMAIL', 0 ] ] );
    }
    for my $failure (qw( INVALID_EMAIL NO_EMAIL FROM_MISSING DUPLICATE_MESSAGE )) {
        $case->( 1, [ [ 'email', 'failed', $failure, 0 ] ] );
    }
    for my $failure (qw( MISSING_SMS SMS_SEND_DRIVER_MISSING )) {
        $case->( 1, [ [ 'sms', 'failed', $failure, 0 ] ] );
    }
    for my $status (qw( pending sent deleted )) {
        $case->( 1, [ [ 'email', $status, undef, 0 ] ] );
    }
    $case->( 1, [ [ 'email', 'failed', 'SENDMAIL', $_ ] ] ) for 6, 8;
    $case->( 1, [ [ 'email', 'failed', 'SENDMAIL', 0 ], [ 'email', 'failed', 'SENDMAIL', 1 ] ] );
    $case->( 1, [ [ 'email', 'failed', 'SENDMAIL', 1 ], [ 'sms', 'failed', 'SENDMAIL', 0 ] ] );
    $case->( 1, [ [ 'email', 'failed', 'SENDMAIL', 0 ] ], [ 'OVERDUES',   'Atraso', undef ] );
    $case->( 1, [ [ 'email', 'failed', 'SENDMAIL', 0 ] ], [ 'SUSPENSION', 'Atraso', '2099-01-01' ] );
    $case->(
        1, [ [ 'email', 'failed', 'SENDMAIL', 0 ] ],
        [ 'NOTICE_FAILURE_SUSPENSION', 'Email address invalid', undef ]
    );
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
