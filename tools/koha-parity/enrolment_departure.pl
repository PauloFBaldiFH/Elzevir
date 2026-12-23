#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records when Koha says that an enrolment is about to end (`NotifyBorrowerDeparture`;
# evolution roadmap item W2-24; docs/specs/circulation/expiry-notices.md, items 11 to 14,
# and docs/specs/circulation/sip2.md, item 21), in
# `crates/elzevir/tests/data/koha-enrolment-departure-oracle.tsv`: whether
# `Koha::Patron->is_going_to_expire` is true, which is what the desk shows, and what
# `C4::SIP::ILS::Patron->new` adds to the screen message, for enrolments that ended, end
# today or end around the edge of the chosen number of days.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written. A fictional branch, category and patron are inserted inside one transaction
# that is undone at the end, and the next patron id is put back exactly where it was, so
# the copy keeps none of it; no other patron is read. The script prints one tab-separated
# line per case, with dates as days from today. Run it on the disposable oracle only,
# feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::SIP::ILS::Patron;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Patrons;

my $code   = 'FICTDEP';
my $card   = 'FICTDEP0001';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my ($next) = map { $_->{Auto_increment} } @{ $dbh->selectall_arrayref( q{SHOW TABLE STATUS LIKE 'borrowers'}, { Slice => {} } ) };

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/enrolment_departure.pl";
say "# NotifyBorrowerDeparture\tdays to the end\tdesk warns\tSIP2 screen message, DATE for the end";

local $ENV{OVERRIDE_SYSPREF_SIP2AddOpacMessagesToScreenMessage} = 0;
local $ENV{OVERRIDE_SYSPREF_dateformat}                         = 'dmydot';
$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do(
        q{INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode, dateenrolled, dateexpiry)
          VALUES (?, 'Ficticio', 'Leitor', ?, ?, '2020-01-01', '2020-01-01')}, {}, $card, $code, $code
    );
    for my $days ( '', 0, 1, 30 ) {
        local $ENV{OVERRIDE_SYSPREF_NotifyBorrowerDeparture} = $days;
        for my $left ( -1, 0, 1, 2, 29, 30, 31 ) {
            my $end = dt_from_string()->add( days => $left );
            $dbh->do( q{UPDATE borrowers SET dateexpiry = ? WHERE cardnumber = ?}, {}, $end->ymd, $card );
            my $patron  = Koha::Patrons->find( { cardnumber => $card } );
            my $sip     = C4::SIP::ILS::Patron->new($card);
            my $message = $sip->screen_msg;
            my $shown   = $end->strftime('%d.%m.%Y');
            $message =~ s/\Q$shown\E/DATE/g;
            say join "\t", $days, $left, ( $patron->is_going_to_expire ? 'yes' : 'no' ), $message;
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE borrowers AUTO_INCREMENT = $next") if defined $next;
die $failure if $failure;
