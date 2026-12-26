#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's SIP2 server answers under the preferences that only a terminal reads,
# for the evolution roadmap item W4-16 (docs/specs/circulation/sip2.md, items 44 to 49), in
# `crates/elzevir/tests/data/koha-sip2-choices-oracle.tsv`:
#
# - `11` of an Item held for or lent to someone else (`AllowItemsOnHoldCheckoutSIP`,
#   `AllowItemsOnLoanCheckoutSIP`);
# - `23` and `63` of a patron with messages (`SIP2AddOpacMessagesToScreenMessage`);
# - `17` and `09` with the location of the Item (`UseLocationAsAQInSIP`) and `09` with the
#   sorting bin (`SIP2SortBinMapping`).
#
# Each message goes through `C4::SIP::Sip::MsgType` and its handler, as in
# `sip_money_and_holds.pl`, the preferences are given to this process only, and the
# fictional rows are inserted in one transaction that is undone at the end. Each case has a
# patron and Items of its own, described by steps, which the replay reads too:
#
#   pref <preference> <value>            ` / ` stands for the end of a line
#   title <copies>                       a title with that many Items, `{item1}`, `{item2}`...
#   set <item> <column> <value>          a column of the Item
#   lend <item> me|other
#   hold <item> me|other [waiting|transit]
#   message B|L <text>                   a message for the patron (`B`) or for the staff
#   restrict <comment>
#
# The script prints one tab-separated line per message: the case, its steps, the message,
# the answer, and what is left of the first Item after it (who has it, how many loans of it
# ended, and its holds). No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue );
use C4::Context;
use C4::Reserves qw( AddReserve ModReserveAffect );
use C4::SIP::ILS;
use C4::SIP::Sip;
use C4::SIP::Sip::MsgType;
use Koha::CirculationRules;
use Koha::Checkouts;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Holds;
use Koha::Item;
use Koha::Old::Checkouts;
use Koha::Patron;
use Koha::Patron::Debarments qw( AddDebarment );
use Koha::Patron::Message;
use MARC::Field;
use MARC::Record;

my ( $here, $there ) = ( 'FICTRA', 'FICTRB' );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

my $now  = '20261126    143005';
my $who  = 'AO{here}|AA{card}|';
my $lend = "11YN$now$now${who}AB{item1}|";
my $back = "09N$now${now}AP|AO{here}|AB{item1}|";
my $item = "17${now}AO{here}|AB{item1}|";
my $held = 'pref AllowItemsOnHoldCheckoutSIP';
my $lent = 'pref AllowItemsOnLoanCheckoutSIP';
my $bins = 'pref SIP2SortBinMapping';
my $says = 'pref SIP2AddOpacMessagesToScreenMessage';
my $kept = 'pref UseLocationAsAQInSIP';

my @cases = (
    ( map { [ "held_$_",    "$held $_; title 1; hold 1 other", $lend ] } 0 .. 2 ),
    ( map { [ "waiting_$_", "$held $_; title 1; hold 1 other waiting", $lend ] } 0 .. 2 ),
    ( map { [ "transit_$_", "$held $_; title 1; hold 1 other transit", $lend ] } 0 .. 2 ),
    [ 'held_both',    "$held 1; title 1; hold 1 other; hold 1 me", $lend ],
    [ 'waiting_both', "$held 2; title 1; hold 1 other waiting; hold 1 me", $lend ],
    ( map { [ "lent_$_", "$lent $_; title 1; lend 1 other", $lend ] } 0 .. 1 ),
    [ 'lent_held',         "$lent 1; title 1; lend 1 other; hold 1 other", $lend ],
    [ 'lent_held_allowed', "$lent 1; $held 1; title 1; lend 1 other; hold 1 other", $lend ],
    [ 'lent_mine',         "$lent 1; title 1; lend 1 me", $lend ],
    ( map { [ "message_$_", "$says $_; message B Traga o cartao novo", "23001$now$who", "63001$now          $who" ] } 0 .. 1 ),
    [ 'message_two',      "$says 1; message B Primeira / linha dois; message B Segunda", "23001$now$who" ],
    [ 'message_staff',    "$says 1; message L So para a equipe", "23001$now$who" ],
    [ 'message_restrict', "$says 1; restrict Fale com a biblioteca; message B Traga o cartao novo", "23001$now$who" ],
    [ 'message_block',    "$says 1; message B Traga o cartao novo", "01N$now${who}ALCartao retido|", "25$now$who" ],
    ( map { [ "place_$_", "$kept $_; title 1; set 1 location GERAL; lend 1 me", $item, $back ] } 0 .. 1 ),
    [ 'place_none',   "$kept 1; title 1; lend 1 me", $item, $back ],
    [ 'place_moved',  "$kept 1; title 1; set 1 location GERAL; set 1 location CART; lend 1 me", $item, $back ],
    [ 'bin_type',     "$bins {here}:itype:eq:{here}:1; title 1; lend 1 me", $back, $back ],
    [ 'bin_none',     "$bins {here}:itype:eq:OUTRO:1; title 1; lend 1 me", $back ],
    [ 'bin_there',    "$bins {there}:itype:eq:{here}:1; title 1; lend 1 me", $back ],
    [ 'bin_first',    "$bins # caixas / {here}:itype:eq:OUTRO:1 / {here}:itype:eq:{here}:2 / {here}:itype:eq:{here}:3; title 1; lend 1 me", $back ],
    [ 'bin_two',      "$bins {here}:itype:eq:{here}:ccode:eq:JOVEM:5; title 1; set 1 ccode JOVEM; lend 1 me", $back ],
    [ 'bin_two_not',  "$bins {here}:itype:eq:{here}:ccode:eq:JOVEM:5; title 1; set 1 ccode ADULTO; lend 1 me", $back ],
    [ 'bin_empty',    "$bins {here}:ccode:ne:JOVEM:5; title 1; lend 1 me", $back ],
    [ 'bin_not',      "$bins {here}:ccode:ne:JOVEM:5; title 1; set 1 ccode ADULTO; lend 1 me", $back ],
    [ 'bin_number',   "$bins {here}:itemcallnumber:<:339.6:3 / {here}:itemcallnumber:>=:339.6:4; title 1; set 1 itemcallnumber 340 M123; lend 1 me", $back ],
    [ 'bin_number_text', "$bins {here}:itemcallnumber:<:339.6:3; title 1; set 1 itemcallnumber R 869; lend 1 me", $back ],
    [ 'bin_number_equal', "$bins {here}:itemcallnumber:<=:339.6:3; title 1; set 1 itemcallnumber 339.6 A1; lend 1 me", $back ],
    [ 'bin_away',     "$bins {here}:homebranch:ne:\$holdingbranch:X; title 1; set 1 homebranch {there}; lend 1 me", $back ],
    [ 'bin_home',     "$bins {here}:homebranch:ne:\$holdingbranch:X; title 1; lend 1 me", $back ],
    [ 'bin_broken',   "$bins {here}:itype:eq:1 / {here}:itype:eq:{here}:2; title 1; lend 1 me", $back ],
    [ 'bin_case',     "$bins {here}:ccode:eq:jovem:5; title 1; set 1 ccode JOVEM; lend 1 me", $back ],
    [ 'bin_held',     "$bins {here}:itype:eq:{here}:1; title 1; lend 1 me; hold 1 other", $back ],
    [ 'bin_withdrawn', "$bins {here}:itype:eq:{here}:1; pref BlockReturnOfWithdrawnItems 1; title 1; lend 1 me; set 1 withdrawn 1", $back ],
    [ 'bin_unknown',  "$bins {here}:itype:eq:{here}:1; title 1", "09N$now${now}AP|AO{here}|ABNOTHING|", $back ],
);

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/sip_choices.pl';
say "# case\tsteps\tmessage\tanswer\tleft";

C4::Context->interface('sip');

# The answer Koha writes to `message`, for the terminal's `account`.
sub answer {
    my ( $message, $account ) = @_;
    my $server = {
        ils     => C4::SIP::ILS->new( { id => $here, policy => {} } ),
        account => { terminator => 'CR', institution => $here, %$account }, config => {}, policy => {},
    };
    $C4::SIP::Sip::protocol_version = $account->{protocol} || 2;
    my $written = '';
    my $lived   = eval {
        local *STDOUT;
        open STDOUT, '>', \$written or die $!;
        my $read = C4::SIP::Sip::MsgType->new( $message, 0 );
        $read ? $read->{handler}->( $read, $server ) : ( $written = 'NOT READ' );
        1;
    };
    $written = 'DIED ' . ( ref $@ || $@ =~ s/ at .*//sr ) unless $lived;
    $written =~ s/\r\z//;
    $written =~ s/\d{8} {4}\d{6}/NOW/;
    return $written;
}

sub add_patron {
    my ( $card, $more ) = @_;
    return Koha::Patron->new(
        {
            categorycode => $here, branchcode => $here, surname => 'Ficticia', firstname => 'Ana',
            cardnumber   => $card, dateexpiry => '2099-12-31', %$more,
        }
    )->store->get_from_storage;
}

my %whose;

# Who has the first Item, how many loans of it ended, and its holds.
sub left {
    my ($item) = @_;
    return '' unless $item;
    my $loan = Koha::Checkouts->find( { itemnumber => $item->itemnumber } );
    my @left = $loan ? "lent $whose{ $loan->borrowernumber }" : 'in';
    push @left, 'ended ' . Koha::Old::Checkouts->search( { itemnumber => $item->itemnumber } )->count;
    for my $hold ( Koha::Holds->search( { biblionumber => $item->biblionumber }, { order_by => 'reserve_id' } )->as_list ) {
        push @left, join ' ', 'hold', $whose{ $hold->borrowernumber }, $hold->priority, $hold->itemnumber ? 'item' : 'title',
            $hold->found || '-';
    }
    return join '; ', @left;
}

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, ?, 1)}, {}, @$_ )
        for [ $here, 'Biblioteca Ficticia' ], [ $there, 'Outra Ficticia' ];
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $here
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $here );
    Koha::CirculationRules->set_rules(
        {
            branchcode => $here, categorycode => $here, itemtype => $here,
            rules      => {
                maxissueqty => 50, issuelength => 14, lengthunit => 'days', renewalsallowed => 2, renewalperiod => 7,
                reservesallowed => 5, holds_per_record => 1, onshelfholds => 1, opacitemholds => 'Y',
            },
        }
    );
    my %always = (
        CircControl => 'ItemHomeLibrary', ReservesControlBranch => 'ItemHomeLibrary', HomeOrHoldingBranch => 'holdingbranch',
        finesMode => 'off', useDaysMode => 'Days', noissuescharge => 5, maxoutstanding => 5, AllowFineOverride => 0,
        dateformat => 'metric', RequirePaymentType => 0, AutomaticEmailReceipts => 0, UseCashRegisters => 0,
        HoldCancellationRequestSIP => 0, TrackLastPatronActivityTriggers => '', SIP2AddOpacMessagesToScreenMessage => 0,
        UseLocationAsAQInSIP => 0, UseBranchTransferLimits => 0, maxreserves => 50, ReservesMaxPickUpDelay => 7,
        ExpireReservesMaxPickUpDelay => 0, DefaultHoldExpirationdate => 0, BlockExpiredPatronOpacActions => '',
        NoIssuesChargeGuarantees => '', NoIssuesChargeGuarantorsWithGuarantees => '', EnhancedMessagingPreferences => 0,
        IssueLog => 0, FinesLog => 0, HoldsLog => 0, BorrowersLog => 0, NotifyBorrowerDeparture => 0,
        RealTimeHoldsQueue => 0, 'item-level_itypes' => 1, RenewAccruingItemWhenPaid => 0, AccountAutoReconcile => 0,
        emailLibrarianWhenHoldIsPlaced => 0, AllowHoldPolicyOverride => 0,
        AllowItemsOnHoldCheckoutSIP => 0, AllowItemsOnLoanCheckoutSIP => 0, SIP2SortBinMapping => '', AllowReturnToBranch => 'anywhere',
        BlockReturnOfWithdrawnItems => 0, HoldsNeedProcessingSIP => 0, UpdateItemLocationOnCheckin => '', AutomaticItemReturn => 0,
        AllowMultipleIssuesOnABiblio => 1, CalculateFinesOnReturn => 0, RecordLocalUseOnReturn => 0, ConfirmFutureHolds => 0,
    );
    my $other = add_patron( "$here-OTHER", {} );
    C4::Context->set_userenv( $other->borrowernumber, 'oracle', 0, 'Oracle', 'Oracle', $here, 'Ficticia', 0, '', '', '' );
    $whose{ $other->borrowernumber } = 'other';
    my $number = 0;
    for my $case (@cases) {
        my ( $name, $steps, @messages ) = @$case;
        delete $ENV{$_} for grep { /^OVERRIDE_SYSPREF_/ } keys %ENV;
        $ENV{"OVERRIDE_SYSPREF_$_"} = $always{$_} for keys %always;
        my $card   = $here . ++$number;
        my $patron = add_patron( $card, {} );
        $whose{ $patron->borrowernumber } = 'me';
        my @items;
        for my $step ( split /; /, $steps =~ s/\{(here|there)\}/$1 eq 'here' ? $here : $there/ger ) {
            my ( $what, $first, @rest ) = split / /, $step;
            my $rest = join ' ', @rest;
            if ( $what eq 'pref' ) { $ENV{"OVERRIDE_SYSPREF_$first"} = $rest =~ s{ / }{\n}gr }
            elsif ( $what eq 'message' ) {
                Koha::Patron::Message->new(
                    {
                        borrowernumber => $patron->borrowernumber, branchcode => $here, message_type => $first,
                        message => $rest =~ s{ / }{\n}gr, manager_id => $other->borrowernumber,
                    }
                )->store;
            } elsif ( $what eq 'restrict' ) {
                AddDebarment( { borrowernumber => $patron->borrowernumber, type => 'MANUAL', comment => "$first $rest" } );
            } elsif ( $what eq 'title' ) {
                my $record = MARC::Record->new;
                $record->append_fields( MARC::Field->new( '245', '0', '0', a => 'Titulo ficticio' ) );
                my ($biblio) = AddBiblio( $record, '' );
                for ( 1 .. $first ) {
                    push @items, Koha::Item->new(
                        {
                            biblionumber => $biblio, homebranch => $here, holdingbranch => $here, itype => $here,
                            barcode      => "$name-" . ( @items + 1 ),
                        }
                    )->store->get_from_storage;
                }
            } elsif ( $what eq 'set' ) {
                my ( $column, @value ) = @rest;
                $items[ $first - 1 ]->$column( join ' ', @value )->store;
                $items[ $first - 1 ]->discard_changes;
            } elsif ( $what eq 'lend' ) {
                AddIssue( $rest eq 'me' ? $patron : $other, $items[ $first - 1 ]->barcode );
                $items[ $first - 1 ]->discard_changes;
            } elsif ( $what eq 'hold' ) {
                my ( $whose, $how ) = ( @rest, '' );
                my $holder = $whose eq 'me' ? $patron : $other;
                my $copy   = $items[ $first - 1 ];
                AddReserve(
                    {
                        branchcode => $how eq 'transit' ? $there : $here, borrowernumber => $holder->borrowernumber,
                        biblionumber => $copy->biblionumber,
                        priority => 1 + Koha::Holds->search( { biblionumber => $copy->biblionumber } )->count,
                    }
                );
                ModReserveAffect( $copy->itemnumber, $holder->borrowernumber, $how eq 'transit' ? 1 : 0 ) if $how;
            }
        }
        my %name = (
            card => $card, here => $here, there => $there,
            ( map { ( "item$_" => $items[ $_ - 1 ]->barcode ) } 1 .. @items ),
        );
        for my $message (@messages) {
            my $answer = answer( $message =~ s/\{(\w+)\}/$name{$1}/gr, {} );
            say join "\t", $name, $steps, $message, $answer, left( $items[0] );
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one. `issues` and `reserves` keep theirs: their ids go on to
# the tables of what ended, where a lower one may be taken.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers borrower_debarments biblio biblioitems biblio_metadata items messages
    branchtransfers circulation_rules action_logs statistics message_queue);
die $failure if $failure;
