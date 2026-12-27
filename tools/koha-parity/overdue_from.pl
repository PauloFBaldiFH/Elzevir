#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records for which branch Koha speaks in an overdue notice (`OverdueNoticeFrom`; evolution
# roadmap item R-05; docs/specs/circulation/notices.md, item 6), in
# `crates/elzevir-store/tests/data/koha-overdue-from-oracle.tsv`.
#
# It runs Koha's own `misc/cronjobs/overdue_notices.pl -t` inside this process, for each value
# of the preference and for two days, over fictional patrons with one or two loans due on
# 2026-11-30 at three fictional branches. A rule for any branch sends on the 3rd day; branch
# `FICTA` sends on the 3rd day and restricts; branch `FICTB` sends on the 5th.
#
# Everything is written inside one transaction that is undone at the end; the ids it took are
# left as a gap. Preferences are given to this process only, by `OVERRIDE_SYSPREF_`. Nothing
# is sent: the script is limited to the fictional branches, and the queue is undone before any
# sender could read it. No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use Koha::Cache::Memory::Lite;
use Koha::Database;

my $script = '/usr/share/koha/bin/cronjobs/overdue_notices.pl';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

$ENV{OVERRIDE_SYSPREF_OverdueNoticeCalendar} = 0;
$ENV{OVERRIDE_SYSPREF_PrintNoticesMaxLines}  = 0;
$ENV{OVERRIDE_SYSPREF_EmailOverduesNoEmail}  = 0;
$ENV{OVERRIDE_SYSPREF_CronjobLog}            = 0;

my @branches = qw( FICTA FICTB FICTC );

# The loans of a patron: the desk and the home branch of the Item of each.
my @loans = ( map { my $desk = $_; map { [ [ $desk, $_ ] ] } @branches } @branches );
push @loans, [ [ 'FICTA', 'FICTB' ], [ 'FICTB', 'FICTA' ] ], [ [ 'FICTA', 'FICTC' ], [ 'FICTC', 'FICTC' ] ],
    [ [ 'FICTC', 'FICTA' ], [ 'FICTC', 'FICTB' ] ];

open my $out, '>&:encoding(UTF-8)', \*STDOUT or die "stdout: $!";
say $out "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/overdue_from.pl";
say $out "# from\tpatron of\tloans (desk>home)\tdays late\tnotices (branch:Items)\trestricted";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ ) for @branches;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod, overduenoticerequired)
          VALUES ('FICTX', 'Ficticia', 'A', 12, 1)}
    );
    $dbh->do(
        q{INSERT INTO letter (module, code, branchcode, name, is_html, title, content, message_transport_type, lang)
          VALUES ('circulation', 'FICT', '', 'Ficticia', 0, 'Ficticia',
                  '[<<branches.branchcode>>]<item>=<<items.barcode>>=</item>', 'print', 'default')}
    );
    for my $rule ( [ '', 3, 0 ], [ 'FICTA', 3, 1 ], [ 'FICTB', 5, 0 ] ) {
        $dbh->do(
            q{INSERT INTO overduerules (branchcode, categorycode, delay1, letter1, debarred1)
              VALUES (?, 'FICTX', ?, 'FICT', ?)}, {}, @$rule
        );
        $dbh->do(
            q{INSERT INTO overduerules_transport_types (letternumber, message_transport_type, overduerules_id)
              VALUES (1, 'print', ?)}, {}, $dbh->last_insert_id( undef, undef, 'overduerules', undef )
        );
    }
    $dbh->do(q{INSERT INTO biblio (title, datecreated) VALUES ('Ficticio', '2026-01-01')});
    my $biblio = $dbh->last_insert_id( undef, undef, 'biblio', undef );
    $dbh->do( q{INSERT INTO biblioitems (biblionumber) VALUES (?)}, {}, $biblio );
    my $biblioitem = $dbh->last_insert_id( undef, undef, 'biblioitems', undef );
    my @patrons;
    my $number = 0;
    for my $of (@branches) {
        for my $loans (@loans) {
            $number++;
            $dbh->do(
                q{INSERT INTO borrowers (cardnumber, surname, branchcode, categorycode, dateenrolled, dateexpiry)
                  VALUES (?, 'Ficticio', ?, 'FICTX', '2026-01-01', '2099-12-31')}, {}, "FICT-$number", $of
            );
            my $patron = $dbh->last_insert_id( undef, undef, 'borrowers', undef );
            my $nth    = 0;
            for my $loan (@$loans) {
                my ( $desk, $home ) = @$loan;
                $nth++;
                $dbh->do(
                    q{INSERT INTO items (biblionumber, biblioitemnumber, barcode, homebranch, holdingbranch)
                      VALUES (?, ?, ?, ?, ?)}, {}, $biblio, $biblioitem, "FICT-$number-$nth", $home, $desk
                );
                $dbh->do(
                    q{INSERT INTO issues (borrowernumber, itemnumber, date_due, branchcode, issuedate)
                      VALUES (?, ?, '2026-11-30 23:59:00', ?, '2026-11-16 10:00:00')}, {}, $patron,
                    $dbh->last_insert_id( undef, undef, 'items', undef ), $desk
                );
            }
            push @patrons, [ $patron, $of, join ' ', map { join '>', @$_ } @$loans ];
        }
    }
    for my $from (qw( cron item-issuebranch item-homebranch patron-homebranch )) {
        $ENV{OVERRIDE_SYSPREF_OverdueNoticeFrom} = $from;
        for my $days ( 3, 5 ) {
            Koha::Cache::Memory::Lite->flush;
            {
                no warnings;    # its subroutines are defined again at each run
                local @ARGV = ( '-t', '--date', sprintf( '2026-12-%02d', $days ), map { ( '--library', $_ ) } @branches );
                do $script;
                die $@ if $@;
            }
            for my $patron (@patrons) {
                my ( $borrowernumber, @who ) = @$patron;
                my $sent = $dbh->selectcol_arrayref(
                    q{SELECT content FROM message_queue WHERE borrowernumber = ? ORDER BY content}, {}, $borrowernumber
                );
                my ($restricted) = $dbh->selectrow_array(
                    q{SELECT COUNT(*) FROM borrower_debarments WHERE borrowernumber = ? AND type = 'OVERDUES'},
                    {}, $borrowernumber
                );
                my $notices = join ' ', map {
                    my ($branch) = /\[(\w+)\]/;
                    "$branch:" . join ',', sort map { /-(\d)$/ } /=([\w-]+)=/g;
                } @$sent;
                say $out join "\t", $from, @who, $days, $notices || '-', $restricted ? 'yes' : 'no';
                $dbh->do( q{DELETE FROM message_queue WHERE borrowernumber = ?},       {}, $borrowernumber );
                $dbh->do( q{DELETE FROM borrower_debarments WHERE borrowernumber = ?}, {}, $borrowernumber );
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
