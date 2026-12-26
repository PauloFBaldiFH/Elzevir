#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha reads as the age of a record and what it does with a younger patron
# (docs/specs/circulation/checkout.md, items 23d to 23f; evolution roadmap item W2-29), in
# `crates/elzevir-domain/tests/data/koha-audience-age-oracle.tsv`. First the age
# `C4::Circulation::GetAgeRestriction` gives each text with the markers FSK, PEGI, AGE and
# K; then, for a record for ages 12 and up, what `C4::Circulation::CanBookBeIssued` and
# `C4::Reserves::CanItemBeReserved` answer to a patron of 11, of 12 and with no date of
# birth, without a marker and with one, under each value of `AgeRestrictionOverride`. Koha
# asks the age for a hold only in a library whose framework maps the age to a MARC field,
# so the holds are recorded without that mapping and with it, given to this process only.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. A fictional branch, patron category,
# Item type, patron, record and Item are inserted inside one transaction that is undone at
# the end, and the next ids are put back. No patron data. Run it on the disposable oracle
# only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( CanBookBeIssued GetAgeRestriction );
use C4::Reserves qw( CanItemBeReserved );
use Koha::Cache::Memory::Lite;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}       = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue} = 0;

my $code   = 'FICTBLCK';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/audience_age.pl";
say "# text\ttext\tage read";
{
    local $ENV{OVERRIDE_SYSPREF_AgeRestrictionMarker} = 'FSK|PEGI|AGE|K';
    for my $text (
        'FSK 16', 'fsk 16', 'FSK16', 'PEGI 12', 'PEGI 3', 'pegi12', 'K16', 'k 16', 'Age 9', 'Age 9 and up',
        'Livro PEGI 7 e FSK 12', 'FSK 0', 'FSK', 'Livre', '16 anos', 'EPAL', 'FSK sem idade', 'Not PEGI rated'
        )
    {
        no warnings;
        say join "\t", 'text', $text, GetAgeRestriction($text) || 'none';
    }
}
say "# checkout\tmarker\toverride\tpatron\timpossible\tconfirm\thold, field not mapped\thold, field mapped";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)}, {}, $code );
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
                issuelength => 14, maxissueqty => 5, maxonsiteissueqty => 5, lengthunit => 'days',
                renewalsallowed => 5, renewalperiod => 14, reservesallowed => 5, holds_per_record => 5,
                holds_per_day => 5,
            },
        }
    );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    $dbh->do( q{UPDATE biblioitems SET agerestriction = 'PEGI 12' WHERE biblionumber = ?}, {}, $biblionumber );
    my $item = Koha::Item->new(
        {
            biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
            barcode      => $code
        }
    )->store;
    my %born = (
        11   => dt_from_string->subtract( years => 12 )->add( days => 1 )->ymd,
        12   => dt_from_string->subtract( years => 12 )->ymd,
        none => undef,
    );
    for my $marker ( '', 'PEGI' ) {
        for my $override ( 0, 1 ) {
            for my $age ( 11, 12, 'none' ) {
                local $ENV{OVERRIDE_SYSPREF_AgeRestrictionMarker}   = $marker;
                local $ENV{OVERRIDE_SYSPREF_AgeRestrictionOverride} = $override;
                my $patron = Koha::Patron->new(
                    {
                        categorycode => $code, branchcode => $code, surname => 'Ficticio',
                        cardnumber   => "$code$marker$override$age", dateexpiry => '2099-12-31',
                        dateofbirth  => $born{$age},
                    }
                )->store->get_from_storage;
                my ( $impossible, $confirm ) = CanBookBeIssued( $patron, $code );
                my $keys = sub {
                    my ($found) = @_;
                    join( ',', sort grep { /^[A-Z_]+$/ && $found->{$_} } keys %{ $found || {} } ) || 'none';
                };
                my @holds = map {
                    my @field = @$_;
                    no warnings 'redefine';
                    local *C4::Reserves::GetMarcFromKohaField = sub { return @field };
                    Koha::Cache::Memory::Lite->flush;
                    CanItemBeReserved( $patron, $item->get_from_storage, $code )->{status};
                } ( [], [ '521', 'a' ] );
                say join "\t", 'checkout', $marker || 'none', $override, $age, $keys->($impossible),
                    $keys->($confirm), @holds;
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
