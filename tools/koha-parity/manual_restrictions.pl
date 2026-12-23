#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's restrictions stop at checkout, whoever made them
# (docs/specs/circulation/suspension.md, item 16; evolution roadmap item W2-11), for
# `crates/elzevir-store/tests/data/koha-manual-restrictions-oracle.tsv`.
#
# Each case is a list of restrictions on a fictional patron, placed with
# `Koha::Patron::Debarments::AddDebarment` as `members/mod_debarment.pl` does, each a type and
# the days from today to its `expiration` (`-` for none). `C4::Circulation::CanBookBeIssued`
# then says what stops the checkout of a fictional item. Everything is inserted inside one
# transaction that is undone at the end, and the next ids are put back, so the copy keeps none
# of it. The script prints one tab-separated line per case: the restrictions, and `-` when the
# checkout goes, `lifted` when it stops until the restriction is lifted, or the days from
# today to the day that stops it. No patron data. Run it on the disposable oracle only, feeding
# it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( CanBookBeIssued );
use DateTime;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use Koha::Patrons;
use Koha::Patron::Debarments qw( AddDebarment DelDebarment );
use Koha::Patron::Restriction::Type;
use MARC::Record;

my $code   = 'FICTREST';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
$ENV{OVERRIDE_SYSPREF_BorrowersLog} = 0;

my @cases = (
    'MANUAL -',
    'MANUAL 10',
    'MANUAL 1',
    'MANUAL 0',
    'MANUAL -1',
    "$code 10",
    'DISCHARGE -',
    'MANUAL 5; MANUAL 15',
    'MANUAL 10; MANUAL -',
    'MANUAL 10; SUSPENSION 20',
    'MANUAL 20; SUSPENSION 10',
    'MANUAL 10; OVERDUES -',
    'MANUAL -1; SUSPENSION 10',
    'MANUAL 0; SUSPENSION 0',
);

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/manual_restrictions.pl';
say "# restrictions\tstops the checkout";

my $today = dt_from_string->truncate( to => 'day' );
$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    Koha::Patron::Restriction::Type->new( { code => $code, display_text => 'Dano ficticio' } )->store;
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => $code, itemtype => undef,
            rules => { issuelength => 14, maxissueqty => 5, lengthunit => 'days' },
        }
    );
    my $patron = Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => $code,
            dateexpiry   => '2099-12-31',
        }
    )->store;
    C4::Context->set_userenv( $patron->borrowernumber, 'oracle', $code, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    Koha::Item->new(
        { biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code, barcode => $code }
    )->store;

    for my $case (@cases) {
        DelDebarment( $_->borrower_debarment_id ) for $patron->restrictions->as_list;
        for ( split /; /, $case ) {
            my ( $type, $days ) = split / /;
            AddDebarment(
                {
                    borrowernumber => $patron->borrowernumber, type => $type, comment => 'Ficticio',
                    $days eq '-' ? () : ( expiration => $today->clone->add( days => $days )->ymd ),
                }
            );
        }
        my ($impossible) = CanBookBeIssued( Koha::Patrons->find( $patron->borrowernumber ), $code );
        my $stops = '-';
        if ( $impossible->{USERBLOCKEDNOENDDATE} ) {
            $stops = 'lifted';
        } elsif ( my $end = $impossible->{USERBLOCKEDWITHENDDATE} ) {
            $stops = $today->delta_days( dt_from_string($end)->truncate( to => 'day' ) )->in_units('days');
        }
        # Anything else that stopped it would make the case say nothing.
        my @other = grep { !/^(DEBARRED|USERBLOCKED(NO|WITH)ENDDATE)$/ } sort keys %$impossible;
        die "case $case stopped by @other" if @other;
        say join "\t", $case, $stops;
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers borrower_debarments biblio biblioitems biblio_metadata items circulation_rules
    action_logs);
die $failure if $failure;
