#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which overdue notices Koha sends by the rows of `overduerules` and
# `overduerules_transport_types`, for the switch (docs/specs/migration/koha-cutover.md,
# item 7d; evolution roadmap item W3-01), in
# `crates/elzevir-store/tests/data/koha-overdue-triggers-oracle.tsv`.
#
# It runs Koha's own `misc/cronjobs/overdue_notices.pl -t` inside this process, once for
# each of 16 days, over 24 fictional patrons: one of each patron category, with and
# without an e-mail address, at each of four fictional branches, with one loan due on
# 2026-11-30. The rows cover a rule for any branch and for one branch, a level without a
# method (which takes the methods of the rule for any branch), a level without a letter,
# a row without days for the first notice, a category that does not ask for overdue
# notices, a branch whose only row is of that category, and a level sent by SMS.
#
# Everything is inserted inside one transaction that is undone at the end, the next ids
# are put back as they were, and the preferences are given to this process only
# (`OVERRIDE_SYSPREF_`), so the copy keeps none of it and nothing is sent: the script is
# limited to the fictional branches, and the queue is undone before any sender could read
# it. It prints one tab-separated line per row (`category`, `rule`) and one per patron and
# day on which something happened (`notice`). No patron data. Run it on the disposable
# oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use Koha::Cache::Memory::Lite;
use Koha::Database;

my $script = '/usr/share/koha/bin/cronjobs/overdue_notices.pl';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

$ENV{OVERRIDE_SYSPREF_OverdueNoticeCalendar} = 0;
$ENV{OVERRIDE_SYSPREF_OverdueNoticeFrom}     = 'cron';
$ENV{OVERRIDE_SYSPREF_PrintNoticesMaxLines}  = 0;
$ENV{OVERRIDE_SYSPREF_EmailOverduesNoEmail}  = 0;
$ENV{OVERRIDE_SYSPREF_CronjobLog}            = 0;

my @branches = qw( FICTA FICTB FICTC FICTD );
# The category and its `overduenoticerequired`.
my @categories = ( [ 'FICTX', 1 ], [ 'FICTY', 1 ], [ 'FICTZ', 0 ] );
# The branch ('' is any), the category, the three levels (days, letter, restricts; undef
# is NULL) and the methods of each.
my @rules = (
    [ '',      'FICTX', [ 3, 1, 0 ], [ 7,  1, 1 ], [ 14, 1, 1 ], [ ['email'], [ 'email', 'print' ], ['print'] ] ],
    [ '',      'FICTY', [ 5, 1, 0 ], [ 10, 0, 1 ], [ 15, 1, 0 ], [ ['email'], ['email'], [] ] ],
    [ '',      'FICTZ', [ 3, 1, 1 ], [ undef, 0, 0 ], [ undef, 0, 0 ], [ ['email'], [], [] ] ],
    [ 'FICTA', 'FICTX', [ 4, 1, 1 ], [ 8, 1, 0 ], [ undef, 0, 0 ], [ [], ['print'], [] ] ],
    [ 'FICTB', 'FICTZ', [ 2, 1, 1 ], [ undef, 0, 0 ], [ undef, 0, 0 ], [ ['print'], [], [] ] ],
    [ 'FICTC', 'FICTX', [ undef, 0, 0 ], [ 6, 1, 1 ], [ undef, 0, 0 ], [ [], ['print'], [] ] ],
    [ 'FICTD', 'FICTX', [ 9, 1, 0 ], [ 12, 1, 1 ], [ undef, 0, 0 ], [ [ 'email', 'sms' ], ['sms'], [] ] ],
);

my @counted = qw( action_logs biblio biblioitems borrower_debarments borrowers issues items letter message_queue
    overduerules overduerules_transport_types );
my %next = map {
    my ($id) = $dbh->selectrow_array(
        q{SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?},
        {}, $_
    );
    $_ => $id
} @counted;

# The script writes to STDOUT in its own way; the recording keeps the handle it had.
open my $out, '>&:encoding(UTF-8)', \*STDOUT or die "stdout: $!";
say $out "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/overdue_triggers.pl";
say $out "# category\tcode\toverduenoticerequired";
say $out "# rule\tid\tbranch\tcategory\tdelay1\tletter1\tdebarred1\tdelay2\tletter2\tdebarred2\tdelay3\tletter3"
    . "\tdebarred3\tmethods1\tmethods2\tmethods3";
say $out "# notice\tbranch\tcategory\te-mail\tdays late\tlevel and method\trestricted";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ ) for @branches;
    for my $category (@categories) {
        $dbh->do(
            q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod, overduenoticerequired)
              VALUES (?, 'Ficticia', 'A', 12, ?)}, {}, @$category
        );
        say $out join "\t", 'category', @$category;
    }
    for my $level ( 1 .. 3 ) {
        for my $method (qw( email print sms )) {
            $dbh->do(
                q{INSERT INTO letter (module, code, branchcode, name, is_html, title, content, message_transport_type, lang)
                  VALUES ('circulation', ?, '', 'Ficticia', 0, 'Ficticia', 'Ficticia', ?, 'default')},
                {}, "FICT$level", $method
            );
        }
    }
    my $number = 0;
    for my $rule (@rules) {
        my ( $branch, $category, @levels ) = @$rule;
        my $methods = pop @levels;
        my @cells   = map {
            my ( $days, $letter, $restricts ) = @{ $levels[$_] };
            ( $days, $letter ? 'FICT' . ( $_ + 1 ) : undef, $restricts )
        } 0 .. 2;
        $dbh->do(
            q{INSERT INTO overduerules (branchcode, categorycode, delay1, letter1, debarred1, delay2, letter2, debarred2,
                                        delay3, letter3, debarred3)
              VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)}, {}, $branch, $category, @cells
        );
        my $id = $dbh->last_insert_id( undef, undef, 'overduerules', undef );
        for my $level ( 1 .. 3 ) {
            $dbh->do(
                q{INSERT INTO overduerules_transport_types (letternumber, message_transport_type, overduerules_id)
                  VALUES (?, ?, ?)}, {}, $level, $_, $id
            ) for @{ $methods->[ $level - 1 ] };
        }
        say $out join "\t", 'rule', ++$number, $branch || '*', $category, ( map { $_ // '-' } @cells ),
            map { join( ',', @$_ ) || '-' } @$methods;
    }
    $dbh->do(q{INSERT INTO biblio (title, datecreated) VALUES ('Ficticio', '2026-01-01')});
    my $biblio = $dbh->last_insert_id( undef, undef, 'biblio', undef );
    $dbh->do( q{INSERT INTO biblioitems (biblionumber) VALUES (?)}, {}, $biblio );
    my $biblioitem = $dbh->last_insert_id( undef, undef, 'biblioitems', undef );
    my @patrons;
    for my $branch (@branches) {
        for my $category ( map { $_->[0] } @categories ) {
            for my $email ( 'ficticio@example.org', undef ) {
                my $card = join '-', $branch, $category, $email ? 1 : 0;
                $dbh->do(
                    q{INSERT INTO borrowers (cardnumber, surname, branchcode, categorycode, email, smsalertnumber,
                                             dateenrolled, dateexpiry)
                      VALUES (?, 'Ficticio', ?, ?, ?, '+5500000000000', '2026-01-01', '2099-12-31')}, {},
                    $card, $branch, $category, $email
                );
                my $patron = $dbh->last_insert_id( undef, undef, 'borrowers', undef );
                $dbh->do(
                    q{INSERT INTO items (biblionumber, biblioitemnumber, barcode, homebranch, holdingbranch)
                      VALUES (?, ?, ?, ?, ?)}, {}, $biblio, $biblioitem, $card, $branch, $branch
                );
                my $item = $dbh->last_insert_id( undef, undef, 'items', undef );
                $dbh->do(
                    q{INSERT INTO issues (borrowernumber, itemnumber, date_due, branchcode, issuedate)
                      VALUES (?, ?, '2026-11-30 23:59:00', ?, '2026-11-16 10:00:00')}, {}, $patron, $item, $branch
                );
                push @patrons, [ $patron, $branch, $category, $email ? 'yes' : 'no' ];
            }
        }
    }
    for my $days ( 1 .. 16 ) {
        Koha::Cache::Memory::Lite->flush;
        {
            no warnings;    # its subroutines are defined again at each run
            local @ARGV = ( '-t', '--date', sprintf( '2026-12-%02d', $days ), map { ( '--library', $_ ) } @branches );
            do $script;
            die $@ if $@;
        }
        for my $patron (@patrons) {
            my ( $borrowernumber, @who ) = @$patron;
            my $sent = $dbh->selectall_arrayref(
                q{SELECT letter_code, message_transport_type FROM message_queue WHERE borrowernumber = ?
                  ORDER BY letter_code, message_transport_type}, {}, $borrowernumber
            );
            my ($restricted) = $dbh->selectrow_array(
                q{SELECT COUNT(*) FROM borrower_debarments WHERE borrowernumber = ? AND type = 'OVERDUES'},
                {}, $borrowernumber
            );
            next unless @$sent || $restricted;
            my $notices = join ',', map { my $level = $_->[0]; $level =~ s/^FICT//; "$level:$_->[1]" } @$sent;
            say $out join "\t", 'notice', @who, $days, $notices || '-', $restricted ? 'yes' : 'no';
            $dbh->do( q{DELETE FROM message_queue WHERE borrowernumber = ?},      {}, $borrowernumber );
            $dbh->do( q{DELETE FROM borrower_debarments WHERE borrowernumber = ?}, {}, $borrowernumber );
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for grep { $next{$_} } @counted;
die $failure if $failure;
