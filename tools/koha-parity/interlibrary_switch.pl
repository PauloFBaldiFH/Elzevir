#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha keeps of an interlibrary request in `illrequests` and
# `illrequestattributes`, for each type its own form offers (`Koha::ILL::Backend::Standard`)
# and after each step of a request, which is what the switch reads. For the evolution roadmap
# item W6-03 (docs/specs/circulation/interlibrary-loan.md, section 10), in
# `crates/elzevir-domain/tests/data/koha-interlibrary-switch-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so none is written. A fictional branch, category, item type, patron and requests
# are made inside one transaction that is undone at the end, and the next ids are put back.
# Nothing is sent. It prints tab-separated lines:
#   made <case> <type> <status> <medium> <the order number: own, other or -> <day placed> <day completed> <record made: hidden, seen or -> <labels of its Items, N for the number of the request>
#   said <case> <attribute> <value>
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Circulation qw( AddReturn );
use C4::Context;
use Koha::Biblios;
use Koha::CirculationRules;
use Koha::Database;
use Koha::ILL::Backend::Standard;
use Koha::ILL::Request;
use Koha::ILL::Requests;
use Koha::Patron;

my $code   = 'FICTILLS';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
{
    no warnings qw( redefine once );
    require Koha::BackgroundJob;
    *Koha::BackgroundJob::enqueue           = sub { return };
    *C4::Biblio::ModZebra                   = sub { return };
    *C4::Circulation::SendCirculationAlert  = sub { return };
    *Koha::ILL::Request::send_staff_notice  = sub { return };
    *Koha::ILL::Request::send_patron_notice = sub { return };
}
my %prefs = (
    SearchEngine => 'Zebra', RealTimeHoldsQueue => 0, ILLModule => 1, CirculateILL => 1, IllLog => 0,
    ILLOpacUnauthenticatedRequest => 0, useDaysMode => 'Calendar', UseRecalls => 0,
);
$ENV{"OVERRIDE_SYSPREF_$_"} = $prefs{$_} for keys %prefs;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/interlibrary_switch.pl';

my @counted = qw(
    borrowers biblio biblioitems biblio_metadata items statistics action_logs message_queue accountlines
    circulation_rules illrequests illrequestattributes zebraqueue borrower_message_preferences
);
my %next = map {
    $_ => $dbh->selectrow_array(
        'SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?', {}, $_
    )
} @counted, 'issues';

# The fields of each form (`shared/forms/*.inc`).
my @resource = qw( title author editor publisher published_place year part_edition volume pages isbn issn eissn doi );
my @journal  = qw( title issn volume issue doi );
my %form     = (
    book       => \@resource,
    chapter    => [ @resource, qw( chapter chapter_author ) ],
    journal    => \@journal,
    article    => [ @journal, qw( article_title article_author published_date pages ) ],
    thesis     => [qw( title author institution published_date doi )],
    conference => [qw( title paper_title paper_author publication part_edition volume issn eissn isbn sponsor venue conference_date )],
    dvd        => [qw( title author format genre language studio year )],
    other      => [qw( title )],
);

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod) VALUES (?, 'Ficticia', 'A', 12)},
        {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => $code, itemtype => $code,
            rules      => { maxissueqty => 50, issuelength => 14, lengthunit => 'days' },
        }
    );
    Koha::CirculationRules->set_rules(
        { branchcode => $code, categorycode => $code, rules => { patron_maxissueqty => 50 } } );
    Koha::Patron->new(
        { categorycode => $code, branchcode => $code, surname => 'Ficticia', cardnumber => $code, dateexpiry => '2099-12-31' }
    )->store;

    my $backend = Koha::ILL::Backend::Standard->new( { config => undef } );
    my $ask     = sub {
        my ($type) = @_;
        my %said = map { $_ => "$_ of $type" } @{ $form{$type} };
        my $done = $backend->create(
            {
                request => Koha::ILL::Request->new,
                other   => {
                    stage     => 'form', type => $type, branchcode => $code, cardnumber => $code, backend => 'Standard',
                    notesopac => 'note', custom_key => 'cor', custom_value => 'azul', %said,
                },
            }
        );
        die "$type: $done->{status}" if $done->{error};
        my ($id) = $dbh->selectrow_array( 'SELECT MAX(illrequest_id) FROM illrequests WHERE branchcode = ?', {}, $code );
        return Koha::ILL::Requests->find($id);
    };
    my $tell = sub {
        my ( $case, $type, $id ) = @_;
        my $row    = $dbh->selectrow_hashref( 'SELECT * FROM illrequests WHERE illrequest_id = ?', {}, $id );
        my $order  = !defined $row->{orderid} ? '-' : $row->{orderid} eq $id ? 'own' : 'other';
        my $record = '-';
        my @labels;
        if ( $row->{biblio_id} ) {
            my $biblio = Koha::Biblios->find( $row->{biblio_id} );
            $record = ( $biblio->metadata->record->subfield( '942', 'n' ) // '' ) eq '1' ? 'hidden' : 'seen';
            @labels = map { $_->barcode =~ s/\b$id\b/N/r } $biblio->items->as_list;
        }
        say join "\t", 'made', $case, $type, $row->{status}, $row->{medium} // '-', $order,
            $row->{placed} ? 'yes' : 'no', $row->{completed} ? 'yes' : 'no', $record, join( ',', @labels ) || '-';
        my $said = $dbh->selectall_arrayref(
            'SELECT type, value FROM illrequestattributes WHERE illrequest_id = ? ORDER BY type', {}, $id );
        say join "\t", 'said', $case, $_->[0], $_->[1] // '-' for @$said;
    };

    $tell->( $_, $_, $ask->($_)->id ) for sort keys %form;

    # A book through each step.
    my $book = $ask->('book');
    my $step = sub {
        my ($case) = @_;
        $tell->( $case, 'book', $book->id );
        $book = Koha::ILL::Requests->find( $book->id );
    };
    $backend->confirm( { request => $book, other => { stage => 'confirm' } } );
    $step->('sent by hand');
    $backend->cancel( { request => $book, other => { stage => 'confirm' } } );
    $step->('reverted');
    $backend->capabilities('set_requested_partners')->( { request => $book, to => 'um@example.org; dois@example.org' } );
    $book->status('GENREQ')->store;
    $step->('asked of partners');
    my $lent = $book->check_out( { stage => 'form', item_type => $code, branchcode => $code } );
    $step->('lent');
    AddReturn( "ILL-" . $book->id, $code );
    $step->('returned');
    $book->mark_completed( { stage => 'complete' } );
    $step->('completed');
    1;
} or say "error\t$@";
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for grep { $next{$_} } keys %next;
