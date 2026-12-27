#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with the batches of interlibrary requests (`Koha::ILL::Batch`,
# `Koha::ILL::Batch::Status`): which names are the same, what is left of the requests when a
# batch goes, and who writes its status. For the evolution roadmap item W6-03
# (docs/specs/circulation/interlibrary-loan.md, section 13), in
# `crates/elzevir-domain/tests/data/koha-interlibrary-batches-oracle.tsv`.
#
# A fictional branch, category, patron, batches and requests are inserted inside one
# transaction that is undone at the end, and the next ids are put back. The notices are
# stubbed, and nothing is sent. It prints tab-separated lines:
#   name <the name of the first> <the name of the second> <created or refused> <the name kept>
#   rename <the name of the first> <the new name of the second> <changed or refused>
#   requests <what was done> <requests that are there> <requests still in the batch>
#   status <what was done> <the status of the batch>
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Context;
use Koha::Database;
use Koha::ILL::Batch;
use Koha::ILL::Batches;
use Koha::ILL::Batch::Status;
use Koha::ILL::Batch::Statuses;
use Koha::ILL::Request;
use Koha::ILL::Requests;

my $code   = 'FICTILLB';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
$ENV{OVERRIDE_SYSPREF_ILLModule} = 1;
$ENV{OVERRIDE_SYSPREF_IllLog}    = 0;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/interlibrary_batches.pl';

my @counted = qw( borrowers illrequests illrequestattributes illbatches illbatch_statuses action_logs borrower_message_preferences );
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
    my $batch  = sub {
        my ( $name, $status ) = @_;
        my $made = Koha::ILL::Batch->new(
            {   name       => $name, backend => 'Standard', patron_id => $patron, library_id => $code,
                status_code => $status // 'NEW'
            }
        );
        utf8::upgrade( $name );
        $made->name($name)->store;
        return Koha::ILL::Batches->find( $made->id );
    };
    my $tried = sub {
        my ( $what, $done ) = @_;
        $dbh->do('SAVEPOINT fict');
        my $ok = eval { local $SIG{__WARN__} = sub { }; $what->(); 1 };
        $dbh->do('ROLLBACK TO SAVEPOINT fict') unless $ok;
        return $ok ? $done : 'refused';
    };
    my $kept = sub {
        my ($one) = @_;
        my $b = Koha::ILL::Batches->find( $one->id );
        return length $b->name > 50 ? length( $b->name ) . ' letters' : '[' . $b->name . ']';
    };
    my @pairs = (
        [ 'Lote ficticio', 'Lote ficticio' ],
        [ 'Lote ficticio', 'LOTE FICTICIO' ],
        [ 'Lote ficticio', "Lote fict\x{ed}cio" ],
        [ 'Lote ficticio', 'Lote ficticio ' ],
        [ 'Lote ficticio', 'Lote ficticio 2' ],
        [ 'Lote ficticio', '' ],
        [ 'Lote ficticio', 'x' x 100 ],
        [ 'Lote ficticio', 'x' x 101 ],
    );
    binmode STDOUT, ':encoding(UTF-8)';
    my $said = sub { my ($n) = @_; return length $n > 50 ? length($n) . ' letters' : "[$n]" };
    for my $pair (@pairs) {
        my $first = $batch->( $pair->[0] );
        my $last;
        say join "\t", 'name', map( { $said->($_) } @$pair ), $tried->( sub { $last = $batch->( $pair->[1] ) }, 'created' ), $last ? $kept->($last) : '-';
        Koha::ILL::Batches->search( { library_id => $code } )->delete;
    }
    for my $pair (@pairs) {
        my $first  = $batch->( $pair->[0] );
        my $second = $batch->('Outro lote ficticio');
        say join "\t", 'rename', map( { $said->($_) } @$pair ),
            $tried->( sub { my $to = $pair->[1]; utf8::upgrade($to); $second->set( { name => $to } )->store }, 'changed' );
        Koha::ILL::Batches->search( { library_id => $code } )->delete;
    }
    my $filled = sub {
        my ( $name, $status ) = @_;
        my $made = $batch->( $name, $status );
        Koha::ILL::Request->new(
            {   borrowernumber => $patron, branchcode => $code, backend => 'Standard', status => $_,
                batch_id       => $made->id
            }
        )->store for qw( NEW REQ COMP );
        return $made;
    };
    my $count = sub {
        my ($id) = @_;
        return (
            Koha::ILL::Requests->search( { branchcode => $code } )->count,
            Koha::ILL::Requests->search( { batch_id   => $id } )->count
        );
    };
    my $made = $filled->('Lote que sai');
    say join "\t", 'requests', 'the batch is there', $count->( $made->id );
    my $id = $made->id;
    $made->delete;
    say join "\t", 'requests', 'the batch is deleted', $count->($id);
    Koha::ILL::Requests->search( { branchcode => $code } )->delete;

    my $now = sub { my $b = Koha::ILL::Batches->find( $_[0]->id ); return $b ? $b->status_code // 'none' : 'no batch' };
    my $left = $filled->('Lote com estado');
    say join "\t", 'status', 'a batch is made and filled', $now->($left);
    $_->status('COMP')->store for Koha::ILL::Requests->search( { batch_id => $left->id } )->as_list;
    say join "\t", 'status', 'every request of it is completed', $now->($left);
    my $own = Koha::ILL::Batch::Status->new( { name => 'Ficticio', code => 'fict estado' } );
    $own->create_and_log;
    say join "\t", 'status', 'the code of a status written by the library', $own->code;
    $left->status_code( $own->code )->store;
    $own->delete_and_log;
    say join "\t", 'status', 'the status it has is deleted', $now->($left);
    $left->status_code('COMPLETED')->store;
    Koha::ILL::Batch::Statuses->find( { code => 'COMPLETED' } )->delete_and_log;
    say join "\t", 'status', 'a status of the system is deleted', $now->($left);
    $dbh->do( 'DELETE FROM borrowers WHERE borrowernumber = ?', {}, $patron );
    my $alone = Koha::ILL::Batches->find( $left->id );
    say join "\t", 'patron', 'the patron is deleted', $alone ? 'the batch stays' : 'no batch', $alone && $alone->patron_id ? 'with them' : 'without them';
    $dbh->do( 'DELETE FROM illrequests WHERE branchcode = ?', {}, $code );
    $dbh->do( 'DELETE FROM branches WHERE branchcode = ?', {}, $code );
    $alone = Koha::ILL::Batches->find( $left->id );
    say join "\t", 'branch', 'the branch is deleted', $alone ? 'the batch stays' : 'no batch', $alone && $alone->library_id ? 'with it' : 'without it';
    1;
} or say "error\t$@";
$schema->storage->txn_rollback;
for my $table (@counted) {
    $dbh->do("ALTER TABLE $table AUTO_INCREMENT = $next{$table}") if $next{$table};
}
