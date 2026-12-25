#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's SIP2 server answers to the messages Elzevir does not take yet, for
# the evolution roadmap item W4-16 (docs/specs/circulation/sip2.md, items 31 to 34), in
# `crates/elzevir/tests/data/koha-sip2-money-and-holds-oracle.tsv`:
#
# - `63` of a patron who owes, with the count and the list of the charges (`AV`), and `37`,
#   a payment made at the terminal;
# - `15`, which places, cancels or changes a hold;
# - `01`, which blocks a card, and `19` and `25`, which Koha takes and does nothing with.
#
# Each message goes through `C4::SIP::Sip::MsgType` and its handler, as in
# `sip_renew_all.pl`, the preferences are given to this process only, and the fictional rows
# are inserted in one transaction that is undone at the end. Each case has a patron and
# titles of its own, described by steps, which the replay reads too:
#
#   owes <amount> <description>          a charge, `{charge1}` is the first
#   paid <number of the charge> <amount> a payment of it at the desk
#   credit <amount>                      money the patron has with the library
#   expired                              the enrolment ended
#   restrict <comment>                   a restriction the staff placed
#   pref <preference> <value>
#   account <option> <value>             an option of the terminal's account in SIPconfig.xml
#   title <copies>                       a title with that many Items, `{item1}`, `{item2}`...
#   notforloan|lost|withdrawn <item>
#   lend <item> me|other
#   hold <item> me|other [waiting|item]  a hold on the title, or on that Item only
#
# In the messages, `{card}` is the patron's card, `{other}` and `{othercharge}` the card and
# a charge of someone else, and `{here}` and `{there}` two branches. The script prints one
# tab-separated line per message: the case, its steps, the message, the answer, and what is
# left after it (what each charge still has to pay, the credit, and the patron's holds). No
# patron data. Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on
# its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue );
use C4::Context;
use C4::Reserves qw( AddReserve ModReserveAffect );
use C4::SIP::ILS;
use C4::SIP::Sip;
use C4::SIP::Sip::MsgType;
use Koha::Account;
use Koha::Account::Lines;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Holds;
use Koha::Item;
use Koha::Patron;
use Koha::Patron::Debarments qw( AddDebarment );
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
my $info = "63001$now   Y      AO{here}|AA{card}|";
my $who  = 'AO{here}|AA{card}|';
my $pay  = "37${now}0100BRL";
my $two  = 'owes 3.00 Perda do cartao; owes 2.50 Copias';
my $late = 'owes 12.00 Multa';

my @cases = (
    # The charges in `64`.
    [ 'owes_nothing', '',   $info ],
    [ 'owes_one',     $late, $info ],
    [ 'owes_two',     $two,  $info, "63001$now          AO{here}|AA{card}|" ],
    [ 'owes_from',    "$two; owes 1 Outra", "${info}BP2|", "${info}BQ2|", "${info}BP2|BQ2|", "${info}BP3|BQ9|", "${info}BP9|", "${info}BP0|" ],
    [ 'owes_part',    "$two; paid 1 1.25", $info ],
    [ 'owes_paid',    "$two; paid 1 3",    $info ],
    [ 'owes_credit',  "credit 10",         $info ],
    [ 'owes_text',    'owes 1 Livro | capa', $info ],
    # The payments.
    [ 'pay_all',       $two, "$pay${who}BV5.50|", $info ],
    [ 'pay_part',      $two, "$pay${who}BV4|",    $info ],
    [ 'pay_cents',     $two, "$pay${who}BV0.01|" ],
    [ 'pay_more',      $two, "$pay${who}BV10.00|", $info ],
    [ 'pay_nothing',   '',   "$pay${who}BV2.00|",  $info ],
    [ 'pay_zero',      $two, "$pay${who}BV0.00|" ],
    [ 'pay_negative',  $two, "$pay${who}BV-1.00|" ],
    [ 'pay_text',      $two, "$pay${who}BVabc|" ],
    [ 'pay_comma',     $two, "$pay${who}BV1,50|" ],
    [ 'pay_fraction',  $two, "$pay${who}BV1.255|" ],
    [ 'pay_no_amount', $two, "$pay$who" ],
    [ 'pay_charge',      $two, "$pay${who}BV2.50|CG{charge2}|" ],
    [ 'pay_charge_part', $two, "$pay${who}BV1.00|CG{charge2}|" ],
    [ 'pay_charge_more', $two, "$pay${who}BV4.00|CG{charge2}|" ],
    [ 'pay_charge_paid', "$two; paid 2 2.50", "$pay${who}BV1.00|CG{charge2}|" ],
    [ 'pay_charge_none', $two, "$pay${who}BV1.00|CG999999999|" ],
    [ 'pay_charge_text', $two, "$pay${who}BV1.00|CGabc|" ],
    [ 'pay_charge_of_other', $two, "$pay${who}BV1.00|CG{othercharge}|" ],
    [ 'pay_twice',     $two, "$pay${who}BV2.00|BKT-1|", "$pay${who}BV2.00|BKT-1|" ],
    [ 'pay_unknown',   $two, "${pay}AO{here}|AANOBODY|BV2.00|BKT-1|" ],
    [ 'pay_password',  $two, "$pay${who}ADsenha-errada|BV2.00|" ],
    [ 'pay_currency',  $two, "37${now}0100USD${who}BV2.00|" ],
    [ 'pay_card',      $two, "37${now}0402BRL${who}BV2.00|" ],
    [ 'pay_blocked',   "expired; restrict Fale com a biblioteca; $late", "$pay${who}BV12.00|", "23001$now$who" ],
    [ 'pay_limit',     $late, "23001$now$who", "$pay${who}BV7.00|", "23001$now$who" ],
    [ 'pay_credit',    "credit 1; $two", "$pay${who}BV2.00|" ],
    [ 'pay_no_overpayment',       "account disallow_overpayment 1; $two", "$pay${who}BV5.51|", "$pay${who}BV5.50|" ],
    [ 'pay_no_overpayment_charge', "account disallow_overpayment 1; $two", "$pay${who}BV4.00|CG{charge2}|" ],
    [ 'pay_writeoff',  "account payment_type_writeoff 06; $two", "37${now}0106BRL${who}BV3.00|" ],
    [ 'pay_type_required', "pref RequirePaymentType 1; $two", "$pay${who}BV2.00|", "37${now}0199BRL${who}BV2.00|" ],
    [ 'pay_1_00',      "account protocol 1; $two", "$pay${who}BV2.00|" ],
    # The holds.
    [ 'hold_shelf',    'title 1',                       "15+$now${who}AB{item1}|" ],
    [ 'hold_lent',     'title 1; lend 1 other',         "15+$now${who}AB{item1}|" ],
    [ 'hold_mine',     'title 1; lend 1 me',            "15+$now${who}AB{item1}|" ],
    [ 'hold_queue',    'title 1; lend 1 other; hold 1 other', "15+$now${who}AB{item1}|" ],
    [ 'hold_waiting',  'title 1; hold 1 other waiting', "15+$now${who}AB{item1}|" ],
    [ 'hold_there',    'title 1; lend 1 other',         "15+$now${who}AB{item1}|BS{there}|" ],
    [ 'hold_nowhere',  'title 1; lend 1 other',         "15+$now${who}AB{item1}|BSNOWHERE|" ],
    [ 'hold_until',    'title 1; lend 1 other',         "15+${now}BW20991231    235900|${who}AB{item1}|" ],
    [ 'hold_copy',     'title 2; lend 1 other',         "15+$now${who}AB{item1}|BY3|" ],
    [ 'hold_title',    'title 1',                       "15+$now${who}AJTitulo ficticio|" ],
    [ 'hold_as_title', 'title 1',                       "15+$now${who}AJ{item1}|" ],
    [ 'hold_twice',    'title 1; lend 1 other',         "15+$now${who}AB{item1}|", "15+$now${who}AB{item1}|" ],
    [ 'hold_no_item',  '',                              "15+$now${who}ABNOTHING|", "15+$now$who" ],
    [ 'hold_nobody',   'title 1',                       "15+${now}AO{here}|AANOBODY|AB{item1}|" ],
    [ 'hold_password', 'title 1; lend 1 other',         "15+$now${who}ADsenha-errada|AB{item1}|" ],
    [ 'hold_owes',     "$late; title 1; lend 1 other",  "15+$now${who}AB{item1}|" ],
    [ 'hold_expired',  'expired; title 1; lend 1 other', "15+$now${who}AB{item1}|" ],
    [ 'hold_restricted', 'restrict Fale com a biblioteca; title 1; lend 1 other', "15+$now${who}AB{item1}|" ],
    [ 'hold_notforloan', 'title 1; notforloan 1',       "15+$now${who}AB{item1}|" ],
    [ 'hold_lost',       'title 1; lost 1',             "15+$now${who}AB{item1}|" ],
    [ 'hold_withdrawn',  'title 1; withdrawn 1',        "15+$now${who}AB{item1}|" ],
    [ 'cancel_mine',     'title 1; lend 1 other; hold 1 me', "15-$now${who}AB{item1}|", "15-$now${who}AB{item1}|" ],
    [ 'cancel_none',     'title 1; hold 1 other',       "15-$now${who}AB{item1}|" ],
    [ 'cancel_waiting',  'title 1; hold 1 me waiting',  "15-$now${who}AB{item1}|" ],
    [ 'cancel_waiting_ask', 'pref HoldCancellationRequestSIP 1; title 1; hold 1 me waiting', "15-$now${who}AB{item1}|", "15-$now${who}AB{item1}|" ],
    [ 'cancel_ask',      'pref HoldCancellationRequestSIP 1; title 1; lend 1 other; hold 1 me', "15-$now${who}AB{item1}|" ],
    [ 'cancel_other_copy', 'title 2; hold 1 me item',   "15-$now${who}AB{item2}|" ],
    [ 'cancel_two_copies', 'title 2; hold 1 me item; hold 2 me item', "15-$now${who}AB{item2}|" ],
    [ 'cancel_no_item',  '',                            "15-$now${who}ABNOTHING|" ],
    [ 'cancel_nobody',   'title 1',                     "15-${now}AO{here}|AANOBODY|AB{item1}|" ],
    [ 'change_mine',     'title 1; lend 1 other; hold 1 me item', "15*$now${who}AB{item1}|BS{there}|" ],
    [ 'change_title',    'title 1; lend 1 other; hold 1 me', "15*$now${who}AB{item1}|BS{there}|" ],
    [ 'change_none',     'title 1',                     "15*$now${who}AB{item1}|BS{there}|" ],
    [ 'change_nobody',   'title 1',                     "15*${now}AO{here}|AANOBODY|AB{item1}|" ],
    # A card blocked or enabled by a terminal, and an Item changed by one.
    [ 'block',          '', "01N$now${who}ALCartao retido|", "23001$now$who" ],
    [ 'block_kept',     '', "01Y$now${who}ALCartao retido|" ],
    [ 'block_nobody',   '', "01N${now}AO{here}|AANOBODY|ALCartao retido|" ],
    [ 'enable',         'restrict Fale com a biblioteca', "25$now$who", "25$now${who}ADsenha-errada|", "23001$now$who" ],
    [ 'enable_nobody',  '', "25${now}AO{here}|AANOBODY|" ],
    [ 'item_update',    'title 1', "19$now${who}AB{item1}|CHaltura 20|", "19${now}AO{here}|ABNOTHING|CHaltura 20|" ],
);

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/sip_money_and_holds.pl';
say "# case\tsteps\tmessage\tanswer\tleft";

my $today = dt_from_string;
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

sub owe {
    my ( $patron, $amount, $description ) = @_;
    return Koha::Account->new( { patron_id => $patron->borrowernumber } )
        ->add_debit( { amount => $amount, type => 'MANUAL', description => $description, interface => 'intranet' } );
}

# What is left of the charges, the credit and the holds of a patron.
sub left {
    my ( $patron, $charges, $items ) = @_;
    my @left;
    for my $charge (@$charges) {
        push @left, sprintf '%.2f', Koha::Account::Lines->find( $charge->id )->amountoutstanding;
    }
    my $credit = Koha::Account->new( { patron_id => $patron->borrowernumber } )->outstanding_credits->total_outstanding;
    push @left, sprintf 'credit %.2f', -$credit if $credit != 0;
    my %item = map { $items->[$_]->itemnumber => $_ + 1 } 0 .. $#$items;
    for my $hold ( Koha::Holds->search( { borrowernumber => $patron->borrowernumber }, { order_by => 'reserve_id' } )->as_list ) {
        push @left, join ' ', 'hold', $hold->priority, $hold->branchcode eq $here ? 'here' : 'there',
            $hold->itemnumber ? 'item' . $item{ $hold->itemnumber } : 'title', $hold->found || '-',
            $hold->expirationdate || '-', $hold->cancellation_requests->count ? 'asked' : ();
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
    );
    my $other = add_patron( "$here-OTHER", {} );
    C4::Context->set_userenv( $other->borrowernumber, 'oracle', 0, 'Oracle', 'Oracle', $here, 'Ficticia', 0, '', '', '' );
    my $others = owe( $other, 9, 'De outra pessoa' );
    my $number = 0;
    for my $case (@cases) {
        my ( $name, $steps, @messages ) = @$case;
        delete $ENV{$_} for grep { /^OVERRIDE_SYSPREF_/ } keys %ENV;
        $ENV{"OVERRIDE_SYSPREF_$_"} = $always{$_} for keys %always;
        my $card   = $here . ++$number;
        my $patron = add_patron( $card, $steps =~ /\bexpired\b/ ? { dateexpiry => '2026-01-31' } : {} );
        my ( %account, @charges, @items );
        for my $step ( split /; /, $steps ) {
            my ( $what, $first, @rest ) = split / /, $step;
            my $rest = join ' ', @rest;
            if    ( $what eq 'pref' )    { $ENV{"OVERRIDE_SYSPREF_$first"} = $rest }
            elsif ( $what eq 'account' ) { $account{$first} = $rest }
            elsif ( $what eq 'owes' )    { push @charges, owe( $patron, $first, $rest ) }
            elsif ( $what eq 'paid' ) {
                Koha::Account->new( { patron_id => $patron->borrowernumber } )
                    ->pay( { amount => $rest, lines => [ $charges[ $first - 1 ] ], interface => 'intranet' } );
            } elsif ( $what eq 'credit' ) {
                Koha::Account->new( { patron_id => $patron->borrowernumber } )
                    ->add_credit( { amount => $first, type => 'CREDIT', interface => 'intranet' } );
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
            } elsif ( $what =~ /^(?:notforloan|lost|withdrawn)$/ ) {
                my $column = { notforloan => 'notforloan', lost => 'itemlost', withdrawn => 'withdrawn' }->{$what};
                $items[ $first - 1 ]->$column(1)->store;
            } elsif ( $what eq 'lend' ) {
                AddIssue( $rest eq 'me' ? $patron : $other, $items[ $first - 1 ]->barcode );
            } elsif ( $what eq 'hold' ) {
                my ( $whose, $how ) = ( @rest, '' );
                my $holder = $whose eq 'me' ? $patron : $other;
                my $item   = $items[ $first - 1 ];
                AddReserve(
                    {
                        branchcode => $here, borrowernumber => $holder->borrowernumber, biblionumber => $item->biblionumber,
                        priority => 1, itemnumber => $how eq 'item' ? $item->itemnumber : undef,
                    }
                );
                ModReserveAffect( $item->itemnumber, $holder->borrowernumber, 0 ) if $how eq 'waiting';
            }
        }
        my %name = (
            card => $card, other => "$here-OTHER", othercharge => $others->id, here => $here, there => $there,
            ( map { ( "charge$_" => $charges[ $_ - 1 ]->id ) } 1 .. @charges ),
            ( map { ( "item$_"   => $items[ $_ - 1 ]->barcode ) } 1 .. @items ),
        );
        for my $message (@messages) {
            my $answer = answer( $message =~ s/\{(\w+)\}/$name{$1}/gr, \%account );
            say join "\t", $name, $steps, $message, $answer, left( $patron, \@charges, \@items );
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one. `issues` and `reserves` keep theirs: their ids go on to
# the tables of what ended, where a lower one may be taken.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers borrower_debarments biblio biblioitems biblio_metadata items accountlines
    account_offsets circulation_rules action_logs statistics message_queue hold_cancellation_requests);
die $failure if $failure;
