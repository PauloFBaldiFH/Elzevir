#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records when Koha shows the terms to accept before an interlibrary request is made
# (`Koha::ILL::Request::Workflow::TypeDisclaimer`), which text it shows, and what is kept of
# the answer. For the evolution roadmap item W6-03
# (docs/specs/circulation/interlibrary-loan.md), in
# `crates/elzevir-domain/tests/data/koha-interlibrary-terms-oracle.tsv`.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so none is written. A fictional branch, category, patron and request are
# inserted inside one transaction that is undone at the end, and the next ids are put back.
# Nothing is sent. It prints tab-separated lines:
#   terms <what the preference has> <kind of the request> <accepted already> <shown> <text> <list of the answers>
#   kept <what is kept of the answer> <its value, "a time" for a time>
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Context;
use Koha::Database;
use Koha::ILL::Request;
use Koha::ILL::Requests;
use Koha::ILL::Request::Workflow::TypeDisclaimer;

my $code   = 'FICTILLT';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
$ENV{OVERRIDE_SYSPREF_ILLModule} = 1;
$ENV{OVERRIDE_SYSPREF_IllLog}    = 0;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/interlibrary_terms.pl';

my @counted = qw( borrowers illrequests illrequestattributes action_logs borrower_message_preferences );
my %next    = map {
    $_ => $dbh->selectrow_array(
        'SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?', {}, $_
    )
} @counted;

my $all     = "all:\n text: for all\n av_category_code: YES_NO\n";
my %written = (
    'nothing'                    => '',
    'broken'                     => "all: [\n",
    'all'                        => $all,
    'all, article'               => "${all}article:\n text: for articles\n av_category_code: YES_NO\n",
    'all, article without a list' => "${all}article:\n text: for articles\n",
    'all, article without text'  => "${all}article:\n av_category_code: YES_NO\n",
    'all, article left out'      => "${all}article:\n text: for articles\n bypass: 1\n",
    'all, book left out'         => "${all}book:\n bypass: 1\n",
    'article alone'              => "article:\n text: for articles\n av_category_code: YES_NO\n",
    'all left out'               => "all:\n text: for all\n bypass: 1\n",
);

{
    no warnings qw( redefine once );
    # The form is whole: a backend of its own would say it can be created.
    *Koha::ILL::Request::_backend_capability = sub { return 1 };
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
    my $request = Koha::ILL::Request->new(
        { borrowernumber => $patron, branchcode => $code, backend => 'Standard', status => 'NEW' } )->store;
    for my $has ( sort keys %written ) {
        $ENV{OVERRIDE_SYSPREF_ILLModuleDisclaimerByType} = $written{$has};
        for my $kind (qw( article book )) {
            for my $accepted ( 0, 1 ) {
                my $terms = Koha::ILL::Request::Workflow::TypeDisclaimer->new(
                    { type => $kind, $accepted ? ( type_disclaimer_submitted => 1 ) : () }, 'opac' );
                my ( $shown, $info );
                {
                    local $SIG{__WARN__} = sub { };
                    $shown = $terms->show_type_disclaimer($request);
                    $info  = $terms->_get_type_disclaimer_info( $terms->_get_type_disclaimer_sys_pref, $kind );
                }
                say join "\t", 'terms', $has, $kind, $accepted ? 'yes' : 'no', $shown ? 'yes' : 'no',
                    ( $shown && $info->{text} ) || '-', ( $shown && $info->{av_cat} ) || '-';
            }
        }
    }
    for my $value ( 'YES', '' ) {
        my $terms = Koha::ILL::Request::Workflow::TypeDisclaimer->new( { type => 'article' }, 'opac' );
        $request->extended_attributes->delete;
        $terms->after_request_created( { type_disclaimer_value => $value }, $request );
        for my $kept ( $request->extended_attributes->search( {}, { order_by => 'type' } )->as_list ) {
            my $said = $kept->value // 'null';
            $said = 'a time' if $said =~ /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d$/;
            say join "\t", 'kept', $kept->type, $said eq '' ? 'empty' : $said;
        }
    }
    1;
} or say "error\t$@";
$schema->storage->txn_rollback;
for my $table (@counted) {
    $dbh->do("ALTER TABLE $table AUTO_INCREMENT = $next{$table}") if $next{$table};
}
