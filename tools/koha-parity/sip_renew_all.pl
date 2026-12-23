#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's SIP2 server answers to "renew all" (message `65`), and how a
# restriction shows in the patron status (`23`) and information (`63`), for the evolution
# roadmap item W2-30 (docs/specs/circulation/sip2.md, items 21 and 28a), in
# `crates/elzevir/tests/data/koha-sip2-renew-all-oracle.tsv`. Each message goes through
# `C4::SIP::Sip::MsgType` and its handler, as Koha's SIP2 server does, and the answer is
# the text Koha writes to the terminal.
#
# As in `sip_return_date.pl`, the preferences are given to this process only, and the
# fictional rows are inserted in one transaction that is undone at the end. Each case has a
# patron of its own and is described by steps, which the replay reads too:
#
#   loan <days since lent> <days until due> [renewed|held|onsite|soon]
#   restrict <days until it ends, - for none> <type> <comment, \n for a line break>
#   expired
#   owes <amount>
#   pref <preference> <value>
#
# A loan's barcode is `<case>-<its number>`. `renewed` has used its two renewals, another
# patron waits for `held`, `onsite` is a loan inside the library, due the same day, and
# `soon` has a policy that renews only in the last three days. The script prints one tab-separated line per
# message: the case, its steps, the message sent and the answer, with the time of the answer
# as NOW. No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue );
use C4::Context;
use C4::Reserves qw( AddReserve );
use C4::SIP::ILS;
use C4::SIP::Sip;
use C4::SIP::Sip::MsgType;
use Koha::Account;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Patron;
use Koha::Patron::Debarments qw( AddDebarment );
use MARC::Record;

my $code   = 'FICTRA';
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

my @cases = (
    [ 'none',             '' ],
    [ 'all',              'loan 9 5; loan 2 12; loan 5 9' ],
    [ 'password',         'loan 3 11' ],
    [ 'some',             'loan 3 11; loan 4 10 renewed; loan 5 9 held; loan 0 0 onsite; loan 7 7 soon; loan 8 6' ],
    [ 'nothing',          'loan 4 10 renewed; loan 5 9 held' ],
    [ 'late',             'loan 30 -4; loan 3 11' ],
    [ 'debt_grows',       'loan 30 -2; loan 20 -4; loan 3 11; pref FineNoRenewals 3' ],
    [ 'debt_before',      'owes 4.50; loan 3 11; pref FineNoRenewals 3' ],
    [ 'overdue_blocks',   'loan 30 -4; loan 3 11; pref OverduesBlockRenewing block' ],
    [ 'overdue_item',     'loan 30 -4; loan 3 11; pref OverduesBlockRenewing blockitem' ],
    [ 'over_limit',       'owes 5.01; loan 3 11' ],
    [ 'expired',          'expired; loan 3 11' ],
    [ 'restricted',       'restrict - MANUAL Fale com a biblioteca; loan 3 11' ],
    [ 'restricted_until', 'restrict 10 MANUAL Fale com a biblioteca; loan 3 11' ],
    [ 'restricted_ended', 'restrict 0 MANUAL Fale com a biblioteca; loan 3 11' ],
    [ 'restricted_bare',  'restrict - MANUAL; loan 3 11' ],
    [ 'restricted_twice', 'restrict 10 MANUAL Livro molhado; restrict - MANUAL Fale com a biblioteca' ],
    [ 'restricted_one',   'restrict 0 MANUAL Livro molhado; restrict 10 MANUAL Fale com a biblioteca' ],
    [ 'restricted_lines', 'restrict - MANUAL Livro molhado.\nFale | conosco' ],
    [ 'restricted_owes',  'expired; owes 7.50; restrict - MANUAL Fale com a biblioteca' ],
    [ 'suspended',        'restrict 10 SUSPENSION; loan 3 11' ],
    [ 'overdue_notice',   'restrict - OVERDUES OVERDUES_PROCESS 01/12/2026; loan 3 11' ],
    [ 'failed_notice',    'restrict - NOTICE_FAILURE_SUSPENSION Email address invalid' ],
);

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/sip_renew_all.pl';
say "# case\tsteps\tmessage\tanswer";

my $today  = dt_from_string;
my $ils    = C4::SIP::ILS->new( { id => $code, policy => {} } );
my $server = { ils => $ils, account => { terminator => 'CR', institution => $code }, config => {}, policy => {} };

# The answer Koha writes to `message`.
sub answer {
    my ($message) = @_;
    my $written = '';
    {
        local *STDOUT;
        open STDOUT, '>', \$written or die $!;
        my $read = C4::SIP::Sip::MsgType->new( $message, 0 ) or die "not read: $message";
        $read->{handler}->( $read, $server );
    }
    $written =~ s/\r\z//;
    $written =~ s/\d{8} {4}\d{6}/NOW/;
    return $written;
}

sub add_patron {
    my ( $card, $more ) = @_;
    return Koha::Patron->new(
        {
            categorycode => $code, branchcode => $code, surname => 'Ficticia', firstname => 'Ana',
            cardnumber   => $card, dateexpiry => '2099-12-31', %$more,
        }
    )->store->get_from_storage;
}

$C4::SIP::Sip::protocol_version = 2;
$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $_ ) for $code, 'FICTSOON';
    for my $policy ( [ $code, undef ], [ 'FICTSOON', 3 ] ) {
        Koha::CirculationRules->set_rules(
            {
                branchcode   => $code,
                categorycode => $code,
                itemtype     => $policy->[0],
                rules        => {
                    maxissueqty => 50, issuelength => 14, lengthunit => 'days', renewalsallowed => 2,
                    renewalperiod => 7, norenewalbefore => $policy->[1], fine => '1.00', chargeperiod => 1,
                    firstremind => 0, reservesallowed => 5, holds_per_record => 5, onshelfholds => 1,
                    overduefinescap => undef, cap_fine_to_replacement_price => 0,
                },
            }
        );
    }
    my %always = (
        CircControl => 'ItemHomeLibrary', HomeOrHoldingBranch => 'holdingbranch', finesMode => 'production',
        finesCalendar => 'ignoreCalendar', FinesIncludeGracePeriod => 1, MaxFine => '', useDaysMode => 'Days',
        CalculateFinesOnReturn => 1, noissuescharge => 5, AllowFineOverride => 0, FineNoRenewals => 100,
        FineNoRenewalsIncludeCredits => 1, OverduesBlockRenewing => 'allow', OverduesBlockCirc => 'noblock',
        RestrictionBlockRenewing => 0, AllowRenewalIfOtherItemsAvailable => 0, ManualRenewalPeriodBase => 'date_due',
        NoRenewalBeforePrecision => 'exact_time', UnseenRenewals => 0, ItemsDeniedRenewal => '', RenewalLog => 0,
        RenewalSendNotice => 0, IssueLog => 0, FinesLog => 0, BorrowersLog => 0, NotifyBorrowerDeparture => 0,
        TrackLastPatronActivityTriggers => '', SIP2AddOpacMessagesToScreenMessage => 0, dateformat => 'metric',
        NoIssuesChargeGuarantees => '', NoIssuesChargeGuarantorsWithGuarantees => '', EnhancedMessagingPreferences => 0,
        OnSiteCheckouts => 1, 'item-level_itypes' => 1,
    );
    # Who waits for the held Items, and the account of the terminal.
    my $waiting = add_patron( "$code-WAITS", {} );
    C4::Context->set_userenv(
        $waiting->borrowernumber, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', ''
    );
    my $number  = 0;
    for my $case (@cases) {
        my ( $name, $steps ) = @$case;
        my @steps = map { [ split / /, $_ ] } split /; /, $steps;
        delete $ENV{$_} for grep { /^OVERRIDE_SYSPREF_/ } keys %ENV;
        $ENV{"OVERRIDE_SYSPREF_$_"} = $always{$_} for keys %always;
        my $card   = "$code" . ++$number;
        my $patron = add_patron( $card, { ( grep { $_->[0] eq 'expired' } @steps ) ? ( dateexpiry => '2026-01-31' ) : () } );
        my $loans  = 0;
        for my $step (@steps) {
            my ( $what, @with ) = @$step;
            if ( $what eq 'pref' ) {
                $ENV{"OVERRIDE_SYSPREF_$with[0]"} = $with[1];
            } elsif ( $what eq 'owes' ) {
                Koha::Account->new( { patron_id => $patron->borrowernumber } )
                    ->add_debit( { amount => $with[0], type => 'MANUAL', interface => 'intranet' } );
            } elsif ( $what eq 'restrict' ) {
                my ( $days, $type, @comment ) = @with;
                my $comment = join ' ', @comment;
                $comment =~ s/\\n/\n/g;
                AddDebarment(
                    {
                        borrowernumber => $patron->borrowernumber, type => $type, comment => $comment,
                        $days eq '-' ? () : ( expiration => $today->clone->add( days => $days )->ymd ),
                    }
                );
            } elsif ( $what eq 'loan' ) {
                my ( $ago, $due_in, $how ) = ( @with, '' );
                my $barcode = "$name-" . ++$loans;
                my ($biblio) = AddBiblio( MARC::Record->new, '' );
                my $item = Koha::Item->new(
                    {
                        biblionumber => $biblio, homebranch => $code, holdingbranch => $code, barcode => $barcode,
                        itype => $how eq 'soon' ? 'FICTSOON' : $code,
                    }
                )->store;
                my $due   = $today->clone->add( days => $due_in )->set( hour => 23, minute => 59, second => 0 );
                my $lent  = $today->clone->subtract( days => $ago )->set( hour => 10, minute => 0, second => 0 );
                my $issue = AddIssue( $patron, $barcode, $due, undef, $lent, undef, { onsite_checkout => $how eq 'onsite' ? 1 : 0 } );
                $issue->renewals_count(2)->store if $how eq 'renewed';
                AddReserve(
                    {
                        branchcode => $code, borrowernumber => $waiting->borrowernumber, biblionumber => $biblio,
                        priority => 1, itemnumber => $item->itemnumber,
                    }
                ) if $how eq 'held';
            }
        }
        my $now  = '20261126    143005';
        my $asks = "AO$code|AA$card|";
        my @messages = ( "23001$now$asks", "63001$now  Y       $asks", "65$now$asks" );
        # Koha counts the lines owed as items with fines, which is not what this records.
        splice @messages, 1, 1 if $steps =~ /owes/;
        $messages[2] = "65$now${asks}ADsenha-errada|BOY|" if $name eq 'password';
        say join "\t", $name, $steps, $_, answer($_) for @messages;
    }
    say join "\t", 'unknown', '', $_, answer($_) for "6520261126    143005AO$code|AANOBODY|", '6520261126    143005';
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one. `issues` and `reserves` keep theirs: their ids go on to
# the tables of what ended, where a lower one may be taken.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers borrower_debarments biblio biblioitems biblio_metadata items accountlines
    account_offsets circulation_rules action_logs statistics message_queue);
die $failure if $failure;
