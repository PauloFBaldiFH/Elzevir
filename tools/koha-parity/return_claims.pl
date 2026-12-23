#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's own code leaves on the Item, the loan, the claim and the account when a
# patron says a book on loan was already returned, in both outcomes: the Item is found, or it
# never is (docs/specs/circulation/return-claims.md; evolution roadmap item W3-19), for
# `crates/elzevir-domain/tests/data/koha-return-claims-oracle.tsv`.
#
# Each case is a list of steps on a new fictional Item lent to a fictional patron:
#
#   late N           the loan was due N days ago
#   night            what `misc/cronjobs/fines.pl` does with this loan (it skips lost Items)
#   claim, claim+charge, claim+refund
#                    `Koha::Checkout::claim_returned`, as the REST API calls it from the
#                    patron's page, without a charge, with one, or giving back an earlier one
#   mark N           the lost status alone, as the long overdue run leaves it when it does not
#                    charge
#   charged          a charge for the loss already on the account
#   lost N           the lost status of the Item's page: the status, then `LostItem` from
#                    `moredetail` (`catalogue/updateitem.pl`)
#   pay, writeoff    everything the patron owes for the loss
#   checkin          `C4::Circulation::AddReturn`
#   lend             the claims of the Item are settled as `circ/circulation.pl` does, and
#                    `C4::Circulation::AddIssue` lends it to another fictional patron
#   settle, settle N the staff settle the claim, with a new lost status N when given
#
# The third column names what differs from the defaults of the cases: `auto` settles the claim
# at a checkin and at a checkout (`AutoClaimReturnStatusOnCheckin`, `OnCheckout`), `ends` ends
# the loan at the claim (`MarkLostItemsAsReturned` with `claim_returned`), `restore`, `charge`,
# `refund_unpaid` and `none` are values of the rule `lostreturn`, and `paid N` is
# `UpdateItemLostStatusWhenPaid`, and `days` suspends a day for each day late.
#
# Everything is inserted inside one transaction that is undone at the end, and nothing is
# queued or indexed. The script prints one tab-separated line per step: the case, the step,
# what differs, the Item's lost status, whether the loan is open, the claim, for how
# many days the claimant is suspended, what they
# owe and have waiting in credits, in cents, and the lines of the account as
# `type amount outstanding status`. No patron data. Run it on the disposable oracle only,
# feeding it to `koha-shell library` on its standard input.
use Modern::Perl;
use C4::Biblio     qw( AddBiblio );
use C4::Circulation qw( AddIssue AddReturn LostItem );
use C4::Context;
use C4::Overdues qw( CalcFine UpdateFine );
use Koha::Account;
use Koha::Account::Lines;
use Koha::Checkouts;
use Koha::Checkouts::ReturnClaims;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

my $code   = 'FICTCLAIM';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my $marks  = 'batchmod,moredetail,cronjob,additem,pendingreserves,onpayment';

my %fixed = (
    ClaimReturnedLostValue            => 4,
    ClaimReturnedChargeFee            => 'ask',
    WhenLostChargeReplacementFee      => 1,
    WhenLostForgiveFine               => 0,
    UpdateItemLostStatusWhenWriteoff  => 0,
    BlockReturnOfLostItems            => 0,
    RefundLostOnReturnControl         => 'CheckinLibrary',
    LostChargesControl                => 'ItemHomeLibrary',
    NoRefundOnLostReturnedItemsAge    => '',
    NoRefundOnLostFinesPaidAge        => '',
    useDefaultReplacementCost         => 0,
    AccountAutoReconcile              => 0,
    CircControl                       => 'ItemHomeLibrary',
    HomeOrHoldingBranch               => 'holdingbranch',
    AllowReturnToBranch               => 'anywhere',
    finesMode                         => 'production',
    finesCalendar                     => 'ignoreCalendar',
    CalculateFinesOnReturn            => 1,
    CalculateFinesOnBackdate          => 1,
    FinesIncludeGracePeriod           => 1,
    MaxFine                           => '',
    ProcessingFeeNote                 => '',
    RecordLocalUseOnReturn            => 0,
    SuspensionsCalendar               => 'ignoreCalendar',
    UseCashRegisters                  => 0,
    FinesLog                          => 0,
    IssueLog                          => 0,
    ReturnLog                         => 0,
    CataloguingLog                    => 0,
    BorrowersLog                      => 0,
);
$ENV{"OVERRIDE_SYSPREF_$_"} = $fixed{$_} for keys %fixed;

my @cases = (
    # The Item turns up.
    [ 'claimed and found',                   '',             'claim',        'checkin' ],
    [ 'claimed and found, settled by itself', 'auto',        'claim',        'checkin' ],
    [ 'claimed late and found',              'auto',         'late 5',       'night', 'claim', 'late 8', 'night', 'checkin' ],
    [ 'claimed late, no fine yet, found',    'auto',         'late 5',       'claim', 'late 8', 'night', 'checkin' ],
    [ 'claimed late and found, suspension',  'auto days',    'late 5',       'night', 'claim', 'late 8', 'checkin' ],
    [ 'charged late and found, suspension',  'auto days',    'late 5',       'night', 'claim+charge', 'late 8', 'checkin' ],
    [ 'late and checked in, suspension',     'days',         'late 8',       'checkin' ],
    [ 'claimed late, loan ended, found',     'auto ends',    'late 5',       'night', 'claim', 'night', 'checkin' ],
    [ 'charged and found',                   'auto',         'claim+charge', 'checkin' ],
    [ 'charged late and found',              'auto',         'late 5',       'night', 'claim+charge', 'late 8', 'night', 'checkin' ],
    [ 'charged late, loan ended, found',     'auto ends',    'late 5',       'night', 'claim+charge', 'night', 'checkin' ],
    [ 'charged, paid and found',             'auto',         'claim+charge', 'pay', 'checkin' ],
    [ 'charged, paid and found, no money back', 'auto refund_unpaid', 'claim+charge', 'pay', 'checkin' ],
    [ 'charged and found, nothing given back', 'auto none',  'claim+charge', 'checkin' ],
    [ 'charged, written off and found',      'auto',         'claim+charge', 'writeoff', 'checkin' ],
    [ 'charged late and found, fine restored', 'auto restore', 'late 5', 'night', 'claim+charge', 'checkin' ],
    [ 'charged late and found, fine charged', 'auto charge', 'late 5',       'night', 'claim+charge', 'late 8', 'checkin' ],
    # The Item never does.
    [ 'claimed, then lost',                  '',             'claim',        'lost 1' ],
    [ 'claimed late, then lost',             '',             'late 5',       'night', 'claim', 'night', 'lost 1' ],
    [ 'claimed, then lost and paid',         '',             'claim',        'lost 1', 'pay' ],
    [ 'claimed, loan ended, then lost',      'ends',         'claim',        'lost 1' ],
    [ 'charged, then lost',                  '',             'claim+charge', 'lost 1' ],
    [ 'charged, loan ended, then lost',      'ends',         'claim+charge', 'lost 1' ],
    [ 'settled as lost by the staff',        '',             'claim',        'settle 1' ],
    [ 'settled as found by the staff',       '',             'claim+charge', 'settle 0', 'checkin' ],
    [ 'charged, then paid with a new status', 'paid 2',      'claim+charge', 'pay' ],
    # Before and after.
    [ 'claimed, lost, then found',           '',             'claim',        'lost 1', 'checkin' ],
    [ 'claimed late, lost, paid, then found', 'auto',        'late 5',       'night', 'claim', 'lost 1', 'pay', 'checkin' ],
    [ 'lost charge given back by the claim', '',             'charged',      'claim+refund' ],
    [ 'claimed and lent to another',         'auto',         'claim',        'lend' ],
    [ 'charged and lent to another',         'auto',         'claim+charge', 'lend' ],
    [ 'charged, loan ended, lent to another', 'auto ends',   'claim+charge', 'lend' ],
    [ 'claimed twice on one loan',           '',             'claim',        'claim' ],
    [ 'charged for the loss before',         '',             'charged',      'claim+charge' ],
    [ 'already lost when claimed',           '',             'mark 2',       'claim' ],
    [ 'claimed twice on two loans',          'auto',         'claim', 'checkin', 'relend', 'claim', 'checkin' ],
);

my $cents = sub { sprintf '%.0f', ( $_[0] // 0 ) * 100 };

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/return_claims.pl';
say '# Item of 45.00 with a processing fee of 3.00; fine of 1.00 a day; claimed as lost status 4';
say "# case\tstep\tsettings\tlost\tloan\tclaim\tsuspended\towed\tcredit waiting\tlines";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    Koha::CirculationRules->set_rules(
        {
            branchcode => $code, categorycode => $code, itemtype => $code,
            rules      => {
                maxissueqty => 50, issuelength => 14, lengthunit => 'days', fine => '1.00', chargeperiod => 1,
                firstremind => 0, overduefinescap => undef, cap_fine_to_replacement_price => 0, finedays => 0,
            },
        }
    );
    Koha::CirculationRules->set_rules(
        { branchcode => $code, itemtype => $code, rules => { lost_item_processing_fee => '3.00' } }
    );
    my $number = 0;
    my $person = sub {
        $number++;
        return Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => "$code$number",
                dateexpiry   => '2099-12-31',
            }
        )->store->get_from_storage;
    };
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $staff = $person->();
    C4::Context->set_userenv(
        $staff->borrowernumber, 'oracle', $staff->cardnumber, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', ''
    );

    for my $case (@cases) {
        my ( $name, $settings, @steps ) = @$case;
        my %has = map { $_ => 1 } split / /, $settings;
        local $ENV{OVERRIDE_SYSPREF_AutoClaimReturnStatusOnCheckin}  = $has{auto} ? 'FICTFOUND' : '';
        local $ENV{OVERRIDE_SYSPREF_AutoClaimReturnStatusOnCheckout} = $has{auto} ? 'FICTFOUND' : '';
        local $ENV{OVERRIDE_SYSPREF_MarkLostItemsAsReturned} = $has{ends} ? "$marks,claim_returned" : $marks;
        local $ENV{OVERRIDE_SYSPREF_UpdateItemLostStatusWhenPaid} = $settings =~ /paid (\d)/ ? $1 : 0;
        my ($policy) = grep { $has{$_} } qw( restore charge refund_unpaid none );
        $policy //= 'refund';
        my $given = $policy eq 'none' ? '0' : $policy;
        Koha::CirculationRules->set_rules(
            {
                branchcode => $code,
                rules      => {
                    lostreturn       => $given,
                    processingreturn => ( $given eq '0' || $given eq 'refund_unpaid' ? $given : 'refund' ),
                }
            }
        );
        Koha::CirculationRules->set_rules(
            { branchcode => $code, categorycode => $code, itemtype => $code, rules => { finedays => $has{days} ? 1 : 0 } }
        );
        my $patron = $person->();
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        my $barcode = "$code-$number";
        my $id      = Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $code, holdingbranch => $code, itype => $code,
                barcode      => $barcode, replacementprice => 45,
            }
        )->store->itemnumber;
        AddIssue( $patron, $barcode );
        my $loan  = sub { Koha::Checkouts->find( { itemnumber => $id } ) };
        my $claim = sub {
            $loan->()->claim_returned( { created_by => $staff->borrowernumber, notes => 'Ficticia', %{ $_[0] } } );
        };
        my $open   = sub { Koha::Checkouts::ReturnClaims->search( { itemnumber => $id, resolution => undef } )->next };
        my $settle = sub {
            $open->()->resolve( { resolution => 'FICTSTAFF', resolved_by => $staff->borrowernumber, @_ } );
        };
        my $cancel = sub {
            my $lines = $patron->account->outstanding_debits;
            my $total = $lines->total_outstanding;
            $patron->account->pay(
                { amount => $total, lines => [ $lines->as_list ], library_id => $code, interface => 'intranet', @_ } );
        };
        my %step = (
            late => sub {
                my $due = dt_from_string->subtract( days => $_[0] )->set( hour => 23, minute => 59, second => 0 );
                $loan->()->date_due($due)->store;
            },
            night => sub {
                my $issue = $loan->();
                my $item  = Koha::Items->find($id);
                return if !$issue || $item->itemlost;
                my $due = dt_from_string( $issue->date_due );
                my ($amount) = CalcFine( $item->unblessed, $code, $code, $due, dt_from_string );
                UpdateFine(
                    {
                        issue_id       => $issue->issue_id, itemnumber => $id,
                        borrowernumber => $issue->borrowernumber, amount => $amount, due => $due,
                    }
                ) if $amount && $amount > 0;
            },
            'claim'        => sub { $claim->( {} ) },
            'claim+charge' => sub { $claim->( { charge_lost_fee => 1 } ) },
            'claim+refund' => sub { $claim->( { refund_lost_fee => 1 } ) },
            # An earlier job charged for the loss and left the loan and the status alone.
            charged => sub {
                $patron->account->add_debit(
                    {
                        amount => 45, type => 'LOST', item_id => $id, issue_id => $loan->()->issue_id,
                        interface => 'cron', library_id => $code
                    }
                );
            },
            # The status alone, as `misc/cronjobs/longoverdue.pl` leaves it without `--charge`.
            mark => sub { Koha::Items->find($id)->itemlost( $_[0] )->store },
            lost => sub {
                Koha::Items->find($id)->itemlost( $_[0] )->store;
                LostItem( $id, 'moredetail' );
            },
            pay      => sub { $cancel->() },
            writeoff => sub { $cancel->( type => 'WRITEOFF' ) },
            checkin  => sub { AddReturn( $barcode, $code ) },
            lend     => sub {
                $settle->( resolution => 'FICTFOUND' ) if $has{auto} && $open->();
                AddIssue( $person->(), $barcode );
            },
            relend => sub { AddIssue( $patron, $barcode ) },
            settle => sub { $settle->( defined $_[0] ? ( new_lost_status => $_[0] ) : () ) },
        );
        for my $text (@steps) {
            my ( $what, $amount ) = split / /, $text;
            my $done = eval { $schema->txn_do( sub { $step{$what}->($amount) } ); 1 };
            unless ($done) {
                my $why = ref $@ || 'died';
                say join "\t", $name, $text, $settings, 'error', '', '', '', '', '', $why;
                print STDERR "$name / $text: $@\n";
                last;
            }
            my $issue  = $loan->();
            my $claims = join '; ', map { $_->resolution // 'open' }
                Koha::Checkouts::ReturnClaims->search( { itemnumber => $id }, { order_by => 'id' } )->as_list;
            my $rows = $dbh->selectall_arrayref(
                q{SELECT coalesce(debit_type_code, credit_type_code), amount, amountoutstanding, coalesce(status, '-')
                  FROM accountlines WHERE borrowernumber = ? ORDER BY accountlines_id}, {}, $patron->borrowernumber
            );
            my ( $owed, $waiting ) = ( 0, 0 );
            for (@$rows) { $_->[2] > 0 ? ( $owed += $_->[2] ) : ( $waiting -= $_->[2] ) }
            my $until     = Koha::Patrons->find( $patron->borrowernumber )->debarred;
            my $suspended = $until ? dt_from_string($until)->delta_days( dt_from_string )->in_units('days') : '-';
            say join "\t", $name, $text, $settings, Koha::Items->find($id)->itemlost,
                ( !$issue ? 'ended' : $issue->borrowernumber == $patron->borrowernumber ? 'open' : 'another' ),
                $claims || '-', $suspended, $cents->($owed), $cents->($waiting),
                join '; ', map { join ' ', $_->[0], $cents->( $_->[1] ), $cents->( $_->[2] ), $_->[3] } @$rows;
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;
