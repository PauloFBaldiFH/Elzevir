#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which messages Koha queues about an interlibrary request
# (`Koha::ILL::Request::send_patron_notice` and `send_staff_notice`), by which way, from which
# branch and to which address, for the evolution roadmap item W6-03
# (docs/specs/circulation/interlibrary-loan.md, section 7), in
# `crates/elzevir-domain/tests/data/koha-interlibrary-notices-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so none is written. Fictional branches, a category, patrons and a request are
# inserted inside one transaction that is undone at the end, and the next ids are put back.
# Nothing is sent: the messages are only written to `message_queue`, inside the transaction,
# and the program that sends them is never called. It prints tab-separated lines:
#   patron <letter> <ways the patron wants> <e-mail or none> <ways queued> <whose branch it is from>
#   staff <letters the library asks for> <letter> <e-mail of the branch for requests> <general one> <e-mail of the branch> <where it goes>
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Context;
use C4::Members::Messaging;
use Koha::Database;
use Koha::ILL::Request;
use Koha::ILL::Requests;
use Koha::Libraries;
use Koha::Patron;
use Koha::Patrons;

my ( $code, $home ) = qw( FICTILLA FICTILLB );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
{
    no warnings qw( redefine once );
    require Koha::BackgroundJob;
    require C4::Letters;
    *Koha::BackgroundJob::enqueue     = sub { return };
    *C4::Letters::SendQueuedMessages  = sub { die 'nothing is sent' };
}
my %prefs = ( ILLModule => 1, IllLog => 0, ILLSendStaffNotices => '', ILLDefaultStaffEmail => '', TranslateNotices => 0,
    KohaAdminEmailAddress => 'admin@example.org', ReplytoDefault => '', EmailFieldPrimary => 'email' );
$ENV{"OVERRIDE_SYSPREF_$_"} = $prefs{$_} for keys %prefs;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/interlibrary_notices.pl';

my @counted = qw(
    borrowers illrequests message_queue action_logs borrower_message_preferences
);
my %next = map {
    $_ => $dbh->selectrow_array(
        'SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?', {}, $_
    )
} @counted;

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, branchemail) VALUES (?, 'Biblioteca Ficticia', ?)},
        {}, $_, lc($_) . '@example.org' ) for $code, $home;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod) VALUES (?, 'Ficticia', 'A', 12)},
        {}, $code
    );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $home, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31', email => 'leitor@example.org', smsalertnumber => '5500000000000',
        }
    )->store;
    my $request = Koha::ILL::Request->new(
        {
            borrowernumber => $patron->borrowernumber, branchcode => $code, status => 'REQ', backend => 'Standard',
            placed         => '2026-01-01', updated => '2026-01-01',
        }
    )->store;
    my %attribute = map { $_->{message_name} => $_->{message_attribute_id} } @{
        $dbh->selectall_arrayref( 'SELECT message_name, message_attribute_id FROM message_attributes', { Slice => {} } )
    };
    my %message = (
        ILL_PICKUP_READY => 'Ill_ready', ILL_REQUEST_UNAVAIL => 'Ill_unavailable', ILL_REQUEST_UPDATE => 'Ill_update'
    );
    my $queued = sub {
        return $dbh->selectall_arrayref(
            'SELECT message_transport_type, from_address, to_address, reply_address FROM message_queue
             WHERE borrowernumber = ? ORDER BY message_transport_type', {}, $patron->borrowernumber
        );
    };
    my $clear = sub { $dbh->do( 'DELETE FROM message_queue WHERE borrowernumber = ?', {}, $patron->borrowernumber ) };

    for my $letter ( sort keys %message ) {
        for my $wanted ( [], ['email'], ['sms'], [qw( email sms )] ) {
            for my $email ( 'leitor@example.org', undef ) {
                $clear->();
                $patron->set( { email => $email } )->store;
                $dbh->do( 'DELETE FROM borrower_message_preferences WHERE borrowernumber = ?', {}, $patron->borrowernumber );
                C4::Members::Messaging::SetMessagingPreference(
                    {
                        borrowernumber          => $patron->borrowernumber,
                        message_attribute_id    => $attribute{ $message{$letter} },
                        message_transport_types => $wanted,
                        days_in_advance         => undef,
                        wants_digest            => 0,
                    }
                );
                Koha::ILL::Requests->find( $request->id )->send_patron_notice( $letter, 'Noticia ficticia' );
                my $rows = $queued->();
                my %from = map { $_->[1] => 1 } grep { $_->[1] } @$rows;
                my $from = join ',', map { /ficti..a/ ? 'of the request' : /ficti..b/ ? 'of the patron' : $_ } sort keys %from;
                say join "\t", 'patron', $letter, join( ',', @$wanted ) || 'none', $email ? 'e-mail' : 'no e-mail',
                    join( ',', map { $_->[0] } @$rows ) || 'none', $from || '-';
            }
        }
    }
    my $branch = Koha::Libraries->find($code);
    for my $asked ( '', 'ILL_REQUEST_CANCEL', 'ILL_REQUEST_MODIFIED', 'ILL_REQUEST_CANCEL|ILL_REQUEST_MODIFIED' ) {
        for my $letter (qw( ILL_REQUEST_CANCEL ILL_REQUEST_MODIFIED )) {
            for my $of_requests ( undef, 'pedidos@example.org' ) {
                for my $general ( '', 'geral@example.org' ) {
                    for my $of_branch ( undef, 'unidade@example.org' ) {
                        $clear->();
                        $ENV{OVERRIDE_SYSPREF_ILLSendStaffNotices}  = $asked;
                        $ENV{OVERRIDE_SYSPREF_ILLDefaultStaffEmail} = $general;
                        $ENV{OVERRIDE_SYSPREF_KohaAdminEmailAddress} = '';
                        $branch->set( { branchillemail => $of_requests, branchemail => $of_branch } )->store;
                        Koha::ILL::Requests->find( $request->id )->send_staff_notice($letter);
                        my $rows = $queued->();
                        say join "\t", 'staff', $asked || 'none', $letter, map( { $_ || '-' } $of_requests, $general, $of_branch ),
                            join( ',', map { $_->[2] } @$rows ) || 'nobody';
                    }
                }
            }
        }
    }
    1;
} or print STDERR "failed: $@";
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for grep { $next{$_} } keys %next;
