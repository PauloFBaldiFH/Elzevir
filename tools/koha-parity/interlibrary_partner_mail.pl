#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha queues when partners are asked by e-mail for an interlibrary request
# (`Koha::ILL::Request::generic_confirm`): how many messages, to which addresses, from which
# one, where the answer goes, and in which state the request is left. For the evolution
# roadmap item W6-03 (docs/specs/circulation/interlibrary-loan.md, section 8), in
# `crates/elzevir-domain/tests/data/koha-interlibrary-partner-mail-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so none is written. A fictional branch, a category, partners, a patron and a
# request are inserted inside one transaction that is undone at the end, and the next ids are
# put back. Nothing is sent: the messages are only written to `message_queue`, inside the
# transaction, and the program that sends them is never called. It prints tab-separated lines:
#   ask <partners chosen> <e-mail of the branch> <of the administrator> <e-mail of the branch for requests> <general one> <to> <from> <where the answer goes> <state> <error>
#   text <what it is about> <whether the text for the partner has it>
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Context;
use Koha::Database;
use Koha::ILL::Request;
use Koha::ILL::Requests;
use Koha::Libraries;
use Koha::Patron;

my $code   = 'FICTILLA';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
{
    no warnings qw( redefine once );
    require Koha::BackgroundJob;
    require C4::Letters;
    *Koha::BackgroundJob::enqueue    = sub { return };
    *C4::Letters::SendQueuedMessages = sub { die 'nothing is sent' };
}
my %prefs = ( ILLModule => 1, IllLog => 0, ILLDefaultStaffEmail => '', TranslateNotices => 0, ILLPartnerCode => $code,
    KohaAdminEmailAddress => '', ReplytoDefault => '', EmailFieldPrimary => 'email' );
$ENV{"OVERRIDE_SYSPREF_$_"} = $prefs{$_} for keys %prefs;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/interlibrary_partner_mail.pl';

my @counted = qw(
    borrowers illrequests illrequestattributes message_queue action_logs borrower_message_preferences
);
my %next = map {
    $_ => $dbh->selectrow_array(
        'SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?', {}, $_
    )
} @counted;

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod) VALUES (?, 'Ficticia', 'A', 12)},
        {}, $code
    );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $person = sub {
        my ( $card, $email ) = @_;
        return Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => "Nome$card", cardnumber => $card,
                dateexpiry   => '2099-12-31', email => $email,
            }
        )->store;
    };
    my %partner = (
        A => $person->( 'FICTPA', 'parceira-a@example.org' ), B => $person->( 'FICTPB', 'parceira-b@example.org' ),
        N => $person->( 'FICTPN', undef ),
    );
    my $patron  = $person->( 'FICTLEITOR', 'leitor@example.org' );
    my $request = Koha::ILL::Request->new(
        {
            borrowernumber => $patron->borrowernumber, branchcode => $code, status => 'NEW', backend => 'Standard',
            notesopac      => 'notadoleitor', notesstaff => 'notadaequipe', placed => '2026-01-01', updated => '2026-01-01',
        }
    )->store;
    my %said = ( title => 'Titulo Ficticio', author => 'Autora Ficticia', isbn => '9780000000002', year => '2020', type => 'book' );
    $dbh->do( 'INSERT INTO illrequestattributes (illrequest_id, type, value) VALUES (?, ?, ?)', {}, $request->id, $_, $said{$_} )
        for sort keys %said;
    my $branch = Koha::Libraries->find($code);
    my $draft  = Koha::ILL::Requests->find( $request->id )->generic_confirm( { current_branchcode => $code } );
    my $text   = join "\n", @{ $draft->{value}{draft} }{qw( subject body )};
    my %about  = (
        %said, library => 'Biblioteca Ficticia', patron => 'NomeFICTLEITOR', card => 'FICTLEITOR',
        'patron note' => 'notadoleitor', 'staff note' => 'notadaequipe', number => $request->id
    );
    say join "\t", 'text', $_, $text =~ /\Q$about{$_}\E/ ? 'yes' : 'no' for sort keys %about;

    for my $chosen ( '', 'A', 'A,B', 'N', 'A,N' ) {
        for my $of_branch ( undef, 'unidade@example.org' ) {
            for my $admin ( '', 'admin@example.org' ) {
                for my $of_requests ( undef, 'pedidos@example.org' ) {
                    for my $general ( '', 'geral@example.org' ) {
                        $dbh->do( 'DELETE FROM message_queue WHERE borrowernumber IN (?, ?, ?)', {},
                            map { $_->borrowernumber } @partner{qw( A B N )} );
                        $ENV{OVERRIDE_SYSPREF_KohaAdminEmailAddress} = $admin;
                        $ENV{OVERRIDE_SYSPREF_ILLDefaultStaffEmail}  = $general;
                        $branch->set( { branchillemail => $of_requests, branchemail => $of_branch } )->store;
                        my $asked = Koha::ILL::Requests->find( $request->id );
                        $asked->status('NEW')->store;
                        my $ids  = join "\0", map { $partner{$_}->borrowernumber } split /,/, $chosen;
                        my $done = eval {
                            $asked->generic_confirm(
                                {
                                    current_branchcode => $code, stage => 'draft', partners => $ids || undef,
                                    subject            => 'Pedido', body => 'Texto'
                                }
                            );
                        };
                        my ($thrown) = ref($@) =~ /::(\w+)$/;
                        my $error = $thrown || ( $@ ? 'died' : $done->{status} ) || '-';
                        my $rows  = $dbh->selectall_arrayref(
                            'SELECT to_address, from_address, reply_address FROM message_queue
                             WHERE borrowernumber IN (?, ?, ?) ORDER BY message_id', {},
                            map { $_->borrowernumber } @partner{qw( A B N )}
                        );
                        my $all = sub {
                            my ($at) = @_;
                            my %seen;
                            return join( ',', grep { !$seen{$_}++ } map { $_->[$at] // 'none' } @$rows ) || '-';
                        };
                        say join "\t", 'ask', $chosen || 'nobody', map( { $_ || '-' } $of_branch, $admin, $of_requests, $general ),
                            $all->(0), $all->(1), $all->(2), Koha::ILL::Requests->find( $request->id )->status, $error;
                    }
                }
            }
        }
    }
    1;
} or print STDERR "failed: $@";
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for grep { $next{$_} } keys %next;
