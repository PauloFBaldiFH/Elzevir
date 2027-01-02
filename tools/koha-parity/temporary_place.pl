#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which of an Item's two locations Koha writes, and which one its screens use, when
# the staff change the location by hand (docs/specs/catalog/temporary-places.md, section 4;
# cataloging study, scenario O13), in
# `crates/elzevir-store/tests/data/koha-temporary-place-oracle.tsv`.
#
# The preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_` variable,
# and so are the search engine and the holds queue, so no preference is written and no job is
# queued. A fictional branch, item type, record and Item are inserted inside one transaction
# that is undone at the end, and the next ids are put back. It prints one tab-separated line
# per step: the step, `items.location` and `items.permanent_location` after it ("-" is none),
# and whether the inventory of each of the two places has the Item. No patron data. Run it on
# the disposable oracle only, feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddReturn );
use C4::Context;
use C4::Items qw( GetItemsForInventory );
use Koha::Database;
use Koha::Item;
use Koha::Items;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}                 = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}           = 0;
local $ENV{OVERRIDE_SYSPREF_UpdateItemLocationOnCheckin}  = '';
local $ENV{OVERRIDE_SYSPREF_UpdateItemLocationOnCheckout} = '';

my $code   = 'FICTTEMP';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/temporary_place.pl';
say "# step\tlocation\tpermanent\tin the inventory of ESTANTE\tin the inventory of EXPOSICAO";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $number = Koha::Item->new(
        {
            biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
            barcode      => $code, location => 'ESTANTE',
        }
    )->store->itemnumber;
    my $counted = sub {
        my ($place) = @_;
        my ($found) = GetItemsForInventory( { location => $place, branchcode => $code, branch => 'homebranch' } );
        return ( grep { $_->{itemnumber} == $number } @$found ) ? 'yes' : 'no';
    };
    my $show = sub {
        my ($step) = @_;
        my $now = Koha::Items->find($number);
        say join "\t", $step, ( map { defined $_ && $_ ne '' ? $_ : '-' } $now->location, $now->permanent_location ),
            $counted->('ESTANTE'), $counted->('EXPOSICAO');
    };
    my $edit = sub { Koha::Items->find($number)->set( {@_} )->store };

    $show->('made at ESTANTE');
    $edit->( location => 'EXPOSICAO' );
    $show->('the location alone is changed to EXPOSICAO');
    $edit->( location => 'ESTANTE' );
    $show->('the location is changed back by hand');
    $edit->( location => 'EXPOSICAO', permanent_location => 'ESTANTE' );
    $show->('both are said in one edit, the permanent one as it was');
    $edit->( permanent_location => 'ESTANTE' );
    $show->('the permanent one is corrected in a second edit');
    AddReturn( $code, $code );
    $show->('checked in with no rule');
    {
        local $ENV{OVERRIDE_SYSPREF_UpdateItemLocationOnCheckin} = '_ALL_: _PERM_';
        AddReturn( $code, $code );
    }
    $show->('checked in with the rule _ALL_: _PERM_');
    $edit->( location => 'EXPOSICAO' );
    $edit->( permanent_location => 'ESTANTE' );
    $edit->( location => 'CART' );
    $show->('sent to the cart from EXPOSICAO');
    {
        local $ENV{OVERRIDE_SYSPREF_UpdateItemLocationOnCheckin} = 'CART: _PERM_';
        AddReturn( $code, $code );
    }
    $show->('checked in with the rule CART: _PERM_');
    $edit->( location => undef );
    $show->('the location is emptied');
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts each
# back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1") for qw(biblio biblioitems biblio_metadata items statistics action_logs);
die $failure if $failure;
