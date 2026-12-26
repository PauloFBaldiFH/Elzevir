#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the pickup branch Koha gives a hold of the OPAC when the patron does not choose it
# (`OPACAllowUserToChooseBranch`; docs/specs/circulation/holds.md, item 4a; evolution roadmap
# item W4-18), in `crates/elzevir-domain/tests/data/koha-fixed-pickup-oracle.tsv`.
#
# The rule is in the page itself, `opac/opac-reserve.pl`, so the lines that decide the branch
# are read from the installed page and run as they are. The preferences are given to this
# process only, through Koha's `OVERRIDE_SYSPREF_` variables. Three fictional branches, a
# patron category, an Item type, a patron, a record and an Item are inserted inside one
# transaction that is undone at the end. The script prints one tab-separated line per case:
# whether the patron chooses, the `hold_fulfillment_policy` of the rule (`-` without a rule),
# the level of the hold, and the branch Koha uses: `patron`, `home`, `holding` or `asked`. No
# patron data. Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on
# its standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio      qw( AddBiblio );
use C4::Circulation qw( GetBranchItemRule );
use Koha::CirculationRules;
use Koha::Database;
use Koha::Item;
use Koha::Items;
use Koha::Libraries;
use Koha::Patron;
use Koha::Policy::Holds;
use MARC::Record;

local $ENV{OVERRIDE_SYSPREF_SearchEngine}          = 'Zebra';
local $ENV{OVERRIDE_SYSPREF_RealTimeHoldsQueue}    = 0;
local $ENV{OVERRIDE_SYSPREF_ReservesControlBranch} = 'PatronLibrary';

my ($page) = grep { -e } map { "$_/opac/opac-reserve.pl" }
    ( '/usr/share/koha/opac/cgi-bin', C4::Context->config('opacdir') // () );
open my $source, '<', $page or die "no page: $!";
my $text = do { local $/; <$source> };
my ($lines) = $text =~ m/^(\s*my \$singleBranchMode = .*?)^\s*# if we have an item, we are placing/ms
    or die 'the page changed';
my $decide = eval "sub { my ( \$patron, \$itemNum, \$branch ) = \@_; $lines; return \$branch }" or die $@;

my %branch = ( FICTPAT => 'patron', FICTHOME => 'home', FICTHOLD => 'holding', FICTASK => 'asked' );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/fixed_pickup.pl';
say "# chooses\thold_fulfillment_policy\tlevel\tbranch";
$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ )
        for sort keys %branch;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES ('FICTPAT', 'Ficticia', 'A', 12)}
    );
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICTPAT', 'Ficticio')});
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', 'FICTPAT', 'Ficticia', 0, '', '', '' );
    my $patron = Koha::Patron->new(
        {
            categorycode => 'FICTPAT', branchcode => 'FICTPAT', surname => 'Ficticio',
            cardnumber   => 'FICTPAT', dateexpiry => '2099-12-31',
        }
    )->store;
    my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
    my $item = Koha::Item->new(
        {
            biblionumber  => $biblionumber, homebranch => 'FICTHOME',
            holdingbranch => 'FICTHOLD',    itype      => 'FICTPAT', barcode => 'FICTPAT'
        }
    )->store;
    for my $policy (qw( - any patrongroup holdgroup homebranch holdingbranch )) {
        Koha::CirculationRules->set_rules(
            {
                branchcode => 'FICTPAT', itemtype => 'FICTPAT',
                rules      => { hold_fulfillment_policy => $policy eq '-' ? undef : $policy },
            }
        );
        for my $chooses ( 0, 1 ) {
            local $ENV{OVERRIDE_SYSPREF_OPACAllowUserToChooseBranch} = $chooses;
            for my $level (qw( title item )) {
                my $number = $level eq 'item' ? $item->itemnumber : '';
                my $used   = $decide->( $patron, $number, 'FICTASK' );
                say join "\t", $chooses, $policy, $level, $branch{$used} // 'other';
            }
        }
    }
};
my $error = $@;
$schema->storage->txn_rollback;
die $error if $error;
