#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha's own `C4::Circulation::CalcDateDue` applies `ReturnBeforeExpiry` at
# both values (docs/specs/operations/policy-choices.md, item 22;
# docs/specs/circulation/due-date.md, items 9 and 10), for
# `crates/elzevir-domain/tests/data/koha-return-before-expiry-oracle.tsv`.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written. A fictional branch closed on Saturdays and Sundays and on 2027-03-12, a patron
# category, and its loan rule (14 days, 7 at renewal, in each days mode) are inserted
# inside one transaction that is undone at the end; the patron is an unsaved object with
# only a category and an enrolment end. The cache of the branch's holidays is emptied
# before and after, and the next ids are put back, so the copy keeps none of it.
#
# The script prints one tab-separated line per case: case, days mode, renewal (0 or 1),
# the preference (0 or 1), the start, the enrolment end (or NULL), and the due date
# Koha gave, with its offset; a first line `tz` names the zone Koha read the start in. No
# patron data. Run it on the disposable oracle only, feeding it to `koha-shell library` on
# its standard input, and keep what it prints as `koha-return-before-expiry-oracle.tsv`.
use Modern::Perl;
use C4::Context;
use C4::Circulation qw( CalcDateDue );
use Koha::Caches;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Patron;

my $branch = 'FICTRBE';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my $cache  = Koha::Caches->get_instance();

# Each case: its name, the start, and the enrolment end (undef for none).
my @cases = (
    [ 'expiry-after-due',   '2027-03-01 10:00:00', '2027-04-30' ],
    [ 'expiry-before-due',  '2027-03-01 10:00:00', '2027-03-10' ],
    [ 'expiry-on-holiday',  '2027-03-01 10:00:00', '2027-03-12' ],
    [ 'expiry-on-saturday', '2027-03-01 10:00:00', '2027-03-13' ],
    [ 'expiry-on-start',    '2027-03-01 10:00:00', '2027-03-01' ],
    [ 'expiry-past',        '2027-03-01 10:00:00', '2027-02-15' ],
    [ 'no-expiry',          '2027-03-01 10:00:00', undef ],
);

say "# Koha "
    . C4::Context->preference('Version')
    . " on the oracle: tools/koha-parity/return_before_expiry.pl";
say join "\t", 'tz', C4::Context->tz->name;
say "# case\tdays mode\trenewal\tReturnBeforeExpiry\tstart\tenrolment end\tdue";

$cache->clear_from_cache("${branch}_holidays");
$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $branch );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $branch
    );
    for my $weekday ( 0, 6 ) {
        $dbh->do(
            q{INSERT INTO repeatable_holidays (branchcode, weekday, day, month, title, description)
              VALUES (?, ?, NULL, NULL, 'Fim de semana', '')}, {}, $branch, $weekday
        );
    }
    $dbh->do(
        q{INSERT INTO special_holidays (branchcode, day, month, year, isexception, title, description)
          VALUES (?, 12, 3, 2027, 0, 'Feriado ficticio', '')}, {}, $branch
    );
    for my $mode (qw( Calendar Datedue Days )) {
        Koha::CirculationRules->set_rules(
            {
                branchcode   => $branch,
                categorycode => $branch,
                itemtype     => undef,
                rules        => {
                    issuelength   => 14,
                    renewalperiod => 7,
                    lengthunit    => 'days',
                    hardduedate   => undef,
                    daysmode      => $mode,
                },
            }
        );
        for my $case (@cases) {
            my ( $name, $start, $expiry ) = @$case;
            my $patron = Koha::Patron->new( { categorycode => $branch, branchcode => $branch, dateexpiry => $expiry } );
            for my $renewal ( 0, 1 ) {
                for my $preference ( 0, 1 ) {
                    local $ENV{OVERRIDE_SYSPREF_ReturnBeforeExpiry} = $preference;
                    my $due = CalcDateDue( dt_from_string($start), undef, $branch, $patron, $renewal );
                    say join "\t", $name, $mode, $renewal, $preference, $start, $expiry // 'NULL',
                        $due->strftime('%Y-%m-%dT%H:%M:%S%z');
                }
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
$cache->clear_from_cache("${branch}_holidays");
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1") for qw(repeatable_holidays special_holidays circulation_rules);
die $failure if $failure;
