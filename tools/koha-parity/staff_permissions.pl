#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's own `C4::Auth::haspermission` answers for each work that the
# permissions split by roadmap item W2-06 cover (docs/specs/operations/staff-profiles.md,
# items 41 and 48), for `crates/elzevir-app/tests/data/koha-staff-permissions-oracle.tsv`.
#
# One fictional patron, in a fictional branch and category, gets the flags and the
# sub-permissions of each case inside one transaction that is undone at the end. Its number
# is negative, so the next patron's number does not move, and the copy keeps none of it. No
# patron of the copy is read.
#
# The script prints one tab-separated line per case and page: the case's flags, its
# sub-permissions (`module_bit:code`, comma separated, or `-`), the requirement, as the
# page's `flagsrequired` states it, and `1` or `0`. Run it on the disposable oracle only,
# feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Auth qw( haspermission );
use C4::Context;
use Koha::Database;

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

# Koha's module bits (`userflags`).
my %bit = ( circulate => 1, parameters => 3, borrowers => 4, updatecharges => 10, tools => 13 );

# What each page asks, one module and sub-permission each: a permission over several pages
# needs the answers of each.
my @asked = (
    [ circulate     => 'circulate_remaining_permissions' ],     # circ/circulation.pl
    [ circulate     => 'manage_restrictions' ],                 # members/memberentrygen.tt
    [ circulate     => 'force_checkout' ],                      # circ/circulation.pl
    [ circulate     => 'override_renewals' ],                   # svc/renew
    [ updatecharges => 'remaining_permissions' ],               # members/paycollect.pl
    [ updatecharges => 'writeoff' ],                            # members/paycollect.pl
    [ borrowers     => 'edit_borrowers' ],                      # members/memberentry.pl
    [ borrowers     => 'list_borrowers' ],                      # members/members-home.pl
    [ borrowers     => 'merge_borrowers' ],                     # members/merge-patrons.pl
    [ borrowers     => 'delete_borrowers' ],                    # members/deletemem.pl
    [ borrowers     => 'view_checkout_history' ],               # members/readingrec.tt
    [ borrowers     => 'view_holds_history' ],                  # members/holdshistory.tt
    [ parameters    => 'parameters_remaining_permissions' ],    # admin/import_export_authtype.pl
    [ parameters    => 'manage_circ_rules' ],                   # admin/smart-rules.pl
    [ parameters    => 'manage_transfers' ],                    # admin/branch_transfer_limits.pl
    [ parameters    => 'manage_sysprefs' ],                     # admin/preferences.pl
    [ parameters    => 'manage_classifications' ],              # admin/classsources.pl
    [ tools         => 'edit_calendar' ],                       # tools/holidays.pl
    [ tools         => 'edit_notices' ],                        # tools/letter.pl
    [ tools         => 'edit_notice_status_triggers' ],         # tools/overduerules.pl
    [ tools         => 'delete_anonymize_patrons' ],            # tools/cleanborrowers.pl
);

# The cases: nothing, a superlibrarian, each module's flag, each sub-permission alone, and
# desks a library would set up. `catalogue` (4) is in every one, as a staff account needs.
my @cases = ( [ 4, [] ], [ 1, [] ] );
push @cases, map { [ 4 + ( 1 << $bit{$_} ), [] ] } sort keys %bit;
push @cases, map { [ 4, [$_] ] } @asked;
my %named = map { ( $_->[1] => $_ ) } @asked;
push @cases, map { [ 4, [ map { $named{$_} } @$_ ] ] } (
    [qw( circulate_remaining_permissions list_borrowers )],
    [qw( circulate_remaining_permissions remaining_permissions edit_borrowers )],
    [qw( circulate_remaining_permissions remaining_permissions writeoff edit_borrowers manage_restrictions )],
    [qw( edit_borrowers merge_borrowers delete_borrowers delete_anonymize_patrons )],
    [qw( view_checkout_history view_holds_history list_borrowers )],
    [qw( manage_circ_rules manage_transfers edit_calendar )],
    [qw( manage_circ_rules manage_sysprefs )],
    [qw( manage_sysprefs manage_classifications )],
    [qw( edit_notices edit_notice_status_triggers )],
);

my $number = -1;
my $failed;
$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICTPER', 'Fictional')});
    $dbh->do(q{INSERT INTO categories (categorycode, description) VALUES ('FICTPER', 'Fictional')});
    $dbh->do(
        q{INSERT INTO borrowers (borrowernumber, cardnumber, surname, categorycode, branchcode, userid, flags)
          VALUES (?, 'FICTPER', 'Fictional', 'FICTPER', 'FICTPER', 'fictional.permissions', 0)}, undef, $number
    );
    for my $case (@cases) {
        my ( $flags, $granted ) = @$case;
        $dbh->do( 'DELETE FROM user_permissions WHERE borrowernumber = ?', undef, $number );
        $dbh->do( 'UPDATE borrowers SET flags = ? WHERE borrowernumber = ?', undef, $flags, $number );
        for my $pair (@$granted) {
            $dbh->do( 'INSERT INTO user_permissions (borrowernumber, module_bit, code) VALUES (?, ?, ?)',
                undef, $number, $bit{ $pair->[0] }, $pair->[1] );
        }
        my $codes = join( ',', map { "$bit{ $_->[0] }:$_->[1]" } @$granted ) || '-';
        for my $page (@asked) {
            my $answer = haspermission( 'fictional.permissions', { $page->[0] => $page->[1] } ) ? 1 : 0;
            say join "\t", $flags, $codes, "$bit{ $page->[0] }:$page->[1]", $answer;
        }
    }
    1;
} or $failed = $@ || 'unknown failure';
$schema->storage->txn_rollback;
die $failed if $failed;
