#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with the library's own name for the status of an interlibrary request
# (`ILL_STATUS_ALIAS`, `Koha::ILL::Request::status_alias`): what the staff and the patron read,
# and when the name leaves the request. For the evolution roadmap item W6-03
# (docs/specs/circulation/interlibrary-loan.md, section 12), in
# `crates/elzevir-domain/tests/data/koha-interlibrary-labels-oracle.tsv`.
#
# A fictional branch, category, patron, request and names are inserted inside one transaction
# that is undone at the end, and the next ids are put back. The notices are stubbed, and
# nothing is sent. It prints tab-separated lines:
#   read <the name, for the staff> <the name, for the public> <the staff reads> <the patron reads>
#   after <what was done to the request> <the name is still there>
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Context;
use Koha::Database;
use Koha::AuthorisedValue;
use Koha::ILL::Request;
use Koha::ILL::Requests;

my $code   = 'FICTILLN';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
$ENV{OVERRIDE_SYSPREF_ILLModule} = 1;
$ENV{OVERRIDE_SYSPREF_IllLog}    = 0;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/interlibrary_labels.pl';

my @counted = qw( borrowers illrequests illrequestattributes action_logs borrower_message_preferences authorised_values );
my %next    = map {
    $_ => $dbh->selectrow_array(
        'SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?', {}, $_
    )
} @counted;

{
    no warnings qw( redefine once );
    *Koha::ILL::Request::send_staff_notice  = sub { return 1 };
    *Koha::ILL::Request::send_patron_notice = sub { return 1 };
}

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod) VALUES (?, 'Ficticia', 'A', 12)},
        {}, $code
    );
    $dbh->do(
        q{INSERT INTO borrowers (cardnumber, surname, branchcode, categorycode) VALUES (?, 'Ficticia', ?, ?)},
        {}, $code, $code, $code
    );
    my $patron = $dbh->last_insert_id( undef, undef, undef, undef );
    my $asked  = sub {
        my ($status) = @_;
        return Koha::ILL::Request->new(
            { borrowernumber => $patron, branchcode => $code, backend => 'Standard', status => $status } )->store;
    };
    my $named = sub {
        my ( $value, $lib, $opac ) = @_;
        return Koha::AuthorisedValue->new(
            { category => 'ILL_STATUS_ALIAS', authorised_value => $value, lib => $lib, lib_opac => $opac } )->store;
    };
    my $n = 0;
    for my $lib ( 'Na encadernacao', '' ) {
        for my $opac ( 'Em preparo', '' ) {
            my $value   = 'FICT' . $n++;
            my $request = $asked->('REQ');
            $named->( $value, $lib, $opac );
            $request->status_alias($value)->store;
            $request = Koha::ILL::Requests->find( $request->id );
            my ( $staff, $public ) = map {
                my $said = $request->strings_map( { public => $_ } )->{status_alias};
                $said ? ( $said->{str} || 'the code' ) : 'nothing'
            } ( 0, 1 );
            say join "\t", 'read', $lib || '-', $opac || '-', $staff, $public;
        }
    }
    my $av = $named->( 'FICTX', 'Na encadernacao', 'Em preparo' );
    my @done = (
        [ 'another status'                => sub { $_[0]->status('GENREQ') } ],
        [ 'another status, saved again'   => sub { $_[0]->status('GENREQ')->store } ],
        [ 'the same status, saved again'  => sub { $_[0]->status('REQ')->store } ],
        [ 'the patron gives up'           => sub { $_[0]->status('CANCREQ')->store } ],
        [ 'a note is written'             => sub { $_[0]->notesstaff('nota')->store } ],
        [ 'the name is taken off'         => sub { $_[0]->status_alias('-1')->store } ],
        [ 'the name leaves the list'      => sub { $av->delete } ],
    );
    for my $status (qw( COMP REQ )) {
        for my $one (@done) {
            next if $status eq 'COMP' && $one->[0] ne 'a note is written';
            my $request = $asked->($status);
            $request->status_alias('FICTX')->store;
            $one->[1]->($request);
            $request = Koha::ILL::Requests->find( $request->id );
            my $said = $request->strings_map( { public => 0 } )->{status_alias};
            say join "\t", 'after', $status, $one->[0], $said ? 'yes' : 'no';
        }
    }
    1;
} or say "error\t$@";
$schema->storage->txn_rollback;
for my $table (@counted) {
    $dbh->do("ALTER TABLE $table AUTO_INCREMENT = $next{$table}") if $next{$table};
}
