#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha's `C4::Circulation::CanBookBeRenewed` answers the renewal of a loan
# under the three values of `OverduesBlockRenewing` (`allow`, `block`, `blockitem`), with
# the loan and the patron's other loan each overdue or not, without and with the staff
# override (`override_limit`), for the overdue-renewal row of the block matrix
# (docs/specs/circulation/desk-exceptions.md; evolution roadmap item W1-8c), in
# `crates/elzevir-domain/tests/data/koha-overdue-renewals-oracle.tsv`.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, which `C4::Context->preference` reads at each call, so no preference is
# written; `FineNoRenewals` and `RestrictionBlockRenewing` are off. A fictional branch,
# patron category, Item type, patron, record, two Items and their loans are inserted
# inside one transaction that is undone at the end, and the next ids are put back, so the
# copy keeps none of it. The script prints one tab-separated line per case: the
# preference, whether the loan is overdue, whether the other loan is overdue, whether the
# staff override, and Koha's answer (`renews` or the error). No patron data. Run it on the
# disposable oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue CanBookBeRenewed );
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use MARC::Record;

my $code   = 'FICTOVRD';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/overdue_renewals.pl";
say "# OverduesBlockRenewing\tthis_overdue\tother_overdue\toverride\tanswer";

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
            branchcode   => $code,
            categorycode => $code,
            itemtype     => undef,
            rules        => {
                issuelength => 14, maxissueqty => 5, lengthunit => 'days', renewalsallowed => 5,
                renewalperiod => 14, norenewalbefore => undef, auto_renew => 0,
            },
        }
    );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    for my $barcode ( "${code}1", "${code}2" ) {
        Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => $barcode
            }
        )->store;
    }
    local $ENV{OVERRIDE_SYSPREF_FineNoRenewals}           = '';
    local $ENV{OVERRIDE_SYSPREF_RestrictionBlockRenewing} = '0';
    my $now = dt_from_string;
    my $due = sub { $_[0] ? $now->clone->subtract( days => 3 ) : $now->clone->add( days => 3 ) };
    AddIssue( $patron, "${code}1", $due->(0) );
    AddIssue( $patron, "${code}2", $due->(0) );
    my $loan  = Koha::Checkouts->find( { itemnumber => Koha::Items->find( { barcode => "${code}1" } )->itemnumber } );
    my $other = Koha::Checkouts->find( { itemnumber => Koha::Items->find( { barcode => "${code}2" } )->itemnumber } );
    for my $value (qw( allow block blockitem )) {
        for my $this_overdue ( 0, 1 ) {
            for my $other_overdue ( 0, 1 ) {
                $loan->date_due( $due->($this_overdue) )->store;
                $other->date_due( $due->($other_overdue) )->store;
                for my $override ( 0, 1 ) {
                    local $ENV{OVERRIDE_SYSPREF_OverduesBlockRenewing} = $value;
                    my ( $ok, $error ) = CanBookBeRenewed( $patron, $loan->get_from_storage, $override );
                    say join "\t", $value, $this_overdue, $other_overdue, $override, $ok ? 'renews' : $error;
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
    for qw(borrowers biblio biblioitems biblio_metadata items issues old_issues accountlines account_offsets
    circulation_rules statistics action_logs);
die $failure if $failure;
