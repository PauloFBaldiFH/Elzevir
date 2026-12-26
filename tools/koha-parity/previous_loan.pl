#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records when Koha asks to confirm the loan of a title the patron had before
# (docs/specs/circulation/checkout.md, items 23g to 23i; evolution roadmap item W2-29), in
# `crates/elzevir-store/tests/checkout_policy_choices/koha-previous-loan.tsv`: what
# `C4::Circulation::CanBookBeIssued` answers under each value of `CheckPrevCheckout`, with
# the patron, the category and the Item type inheriting it, and of `CheckPrevCheckoutDelay`,
# for a serial and for another record, to a patron with no loan of the record, with another
# Item of it on loan, or with this Item or another one returned 10 or 40 days ago.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# Item type, patron, record and two Items, and the loans, are inserted inside one
# transaction that is undone at the end, and the next ids are put back, except the one of
# the loans. No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( CanBookBeIssued );
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                  = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}            = 0;
local $ENV{OVERRIDE_SYSPREF_AllowMultipleIssuesOnABiblio} = 1;

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/previous_loan.pl";
say "# preference\tdays\tserial\tthe patron's loan\tconfirm";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => $code, itemtype => undef,
            rules      => {
                issuelength     => 14, maxissueqty => 5, maxonsiteissueqty => 5, lengthunit => 'days',
                renewalsallowed => 5, renewalperiod => 14,
            },
        }
    );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store->get_from_storage;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my ( $this, $other ) = map {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => "$code$_"
            }
        )->store->itemnumber
    } 1, 2;
    # `old_issues` numbers nothing by itself, so its rows get ids no real loan has; the loan
    # in `issues` takes the next one, as any loan does.
    my $id   = 2_000_000_000;
    my $lend = sub {
        $dbh->do(
            q{INSERT INTO issues (borrowernumber, itemnumber, branchcode, issuedate, date_due)
              VALUES (?, ?, ?, NOW(), ?)}, {}, $patron->borrowernumber, $other, $code,
            dt_from_string->add( days => 5 )->strftime('%F 23:59:00')
        );
    };
    my $returned = sub {
        my ( $item, $days ) = @_;
        $dbh->do(
            q{INSERT INTO old_issues (issue_id, borrowernumber, itemnumber, branchcode, issuedate, date_due, returndate)
              VALUES (?, ?, ?, ?, ?, ?, ?)}, {}, $id++, $patron->borrowernumber, $item, $code,
            ( map { dt_from_string->subtract( days => $_ )->strftime('%F %T') } $days + 5, $days, $days )
        );
    };
    my @loans = (
        [ 'none',               sub { } ],
        [ 'other on loan',      sub { $lend->() } ],
        [ 'this returned 10',   sub { $returned->( $this, 10 ) } ],
        [ 'other returned 10',  sub { $returned->( $other, 10 ) } ],
        [ 'this returned 40',   sub { $returned->( $this, 40 ) } ],
        [ 'other returned 40',  sub { $returned->( $other, 40 ) } ],
    );
    for my $preference (qw( hardno softno softyes hardyes )) {
        for my $days ( 0, 30 ) {
            for my $serial ( 0, 1 ) {
                $dbh->do( q{UPDATE biblio SET serial = ? WHERE biblionumber = ?}, {}, $serial, $biblionumber );
                for my $case (@loans) {
                    # `Koha::Patron` asks for it with a small first letter.
                    local $ENV{OVERRIDE_SYSPREF_checkPrevCheckout}      = $preference;
                    local $ENV{OVERRIDE_SYSPREF_CheckPrevCheckoutDelay} = $days;
                    $dbh->do( qq{DELETE FROM $_ WHERE borrowernumber = ?}, {}, $patron->borrowernumber )
                        for qw( issues old_issues );
                    $case->[1]->();
                    my ( undef, $confirm ) = CanBookBeIssued( $patron->get_from_storage, "${code}1" );
                    say join "\t", $preference, $days, $serial, $case->[0],
                        join( ',', sort grep { /^[A-Z_]+$/ && $confirm->{$_} } keys %{ $confirm || {} } ) || 'none';
                }
            }
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules statistics action_logs);
die $failure if $failure;
