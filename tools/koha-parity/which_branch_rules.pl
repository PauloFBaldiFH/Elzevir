#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which branch supplies the rule in Koha, under each value of the preferences that
# decide it (evolution roadmap item R-03; docs/specs/circulation/branch-rules.md), in
# `crates/elzevir-domain/tests/data/koha-which-branch-rules-oracle.tsv`: `CircControl`,
# `HomeOrHoldingBranch`, `ReservesControlBranch`, `LostChargesControl`,
# `RefundLostOnReturnControl`, `CircControlReturnsBranch`, `AllowReturnToBranch`,
# `AutomaticItemReturn`, `canreservefromotherbranches`, `OpacRenewalBranch` and
# `RESTAPIRenewalBranch`.
#
# Every branch has a rule with a value of its own, so the value that Koha's own function
# answers with tells the branch it read: `home` and `holding` are the Item's, `patron` the
# patron's, `desk` the one of who is signed in and `loan` the one that lent.
#
# Each preference is given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so no preference is written; the search engine and the holds queue are given
# too, so no job is queued outside the transaction. Five fictional branches, a patron
# category, an Item type, a patron, records, Items, rules, loans and holds are written
# inside one transaction that is undone at the end, and the next ids are put back. The
# script prints one tab-separated line per case. No patron data. Run it on the disposable
# oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Accounts qw( chargelostitem );
use C4::Biblio   qw( AddBiblio );
use C4::Circulation
    qw( AddIssue AddRenewal AddReturn CanBookBeIssued GetRenewCount TooMany );
use C4::Context;
use C4::Reserves qw( CanItemBeReserved CheckReserves );
use Koha::Account::Lines;
use Koha::Cache::Memory::Lite;
use Koha::Checkout;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Hold;
use Koha::Holds;
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use Koha::Patrons;
use MARC::Record;

my %given = (
    SearchEngine                    => 'Zebra',
    RealTimeHoldsQueue              => 0,
    CircControl                     => 'ItemHomeLibrary',
    HomeOrHoldingBranch             => 'homebranch',
    ReservesControlBranch           => 'PatronLibrary',
    LostChargesControl              => 'ItemHomeLibrary',
    AllowReturnToBranch             => 'anywhere',
    AutomaticItemReturn             => 1,
    IndependentBranches             => 0,
    canreservefromotherbranches     => 1,
    ManualRenewalPeriodBase         => 'now',
    UnseenRenewals                  => 0,
    RenewalSendNotice               => 0,
    finesMode                       => 'production',
    finesCalendar                   => 'ignoreCalendar',
    CalculateFinesOnReturn          => 0,
    SuspensionsCalendar             => 'ignoreCalendar',
    CumulativeRestrictionPeriods    => 0,
    maxoutstanding                  => 5,
    MaxFine                         => '',
    useDaysMode                     => 'Days',
    decreaseLoanHighHolds           => 0,
    UseBranchTransferLimits         => 0,
    UseLibraryFloatLimits           => 0,
    UseRecalls                      => 0,
    LocalHoldsPriority              => 'None',
    AllowHoldsOnPatronsPossessions  => 1,
    ConfirmFutureHolds              => 0,
    useDefaultReplacementCost       => 0,
    'item-level_itypes'             => 1,
    BranchTransferLimitsType        => 'ccode',
    BlockReturnOfWithdrawnItems     => 0,
    ConsiderLibraryHoursInCirculation => 'ignore',
);
$ENV{"OVERRIDE_SYSPREF_$_"} = $given{$_} for keys %given;

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my @places = qw( home holding patron desk loan );
my %code   = map { $_ => 'FICT' . uc substr( $_, 0, 4 ) } @places;
my %place  = reverse %code;
my $type   = 'FICTTYPE';
my ( $patron, @items );

# The value of each rule in each branch. A rule for every branch has the last value, which
# shows an answer that came from none of the five.
my %by_place = (
    issuelength              => [ 11, 12, 13, 14, 15, 10 ],
    renewalperiod            => [ 21, 22, 23, 24, 25, 20 ],
    renewalsallowed          => [ 31, 32, 33, 34, 35, 30 ],
    fine                     => [ '1.10', '1.20', '1.30', '1.40', '1.50', '1.00' ],
    finedays                 => [ 41, 42, 43, 44, 45, 40 ],
    hold_fee                 => [ '2.10', '2.20', '2.30', '2.40', '2.50', '2.00' ],
    lost_item_processing_fee => [ '3.10', '3.20', '3.30', '3.40', '3.50', '3.00' ],
    opacitemholds            => [ 'Y', 'F', 'N', 'V', 'W', 'X' ],
    onshelfholds             => [ 51, 52, 53, 54, 55, 50 ],
);

# The dimensions each rule has besides the branch.
my %without = (
    lost_item_processing_fee => { categorycode => undef },
    lostreturn               => { categorycode => undef, itemtype => undef },
    returnbranch             => { categorycode => undef },
    holdallowed              => { categorycode => undef },
    max_holds                => { itemtype     => undef },
);

sub rule {
    my ( $name, $where, $value ) = @_;
    Koha::CirculationRule->new(
        {
            branchcode   => $where ? $code{$where} : undef,
            categorycode => $type,
            itemtype     => $type,
            %{ $without{$name} || {} },
            rule_name  => $name,
            rule_value => $value,
        }
    )->store;
}

# The branch whose value is `$value`; `every` is the rule of every branch.
sub whose {
    my ( $name, $value ) = @_;
    return '-' unless defined $value;
    my @values = @{ $by_place{$name} };
    for my $n ( 0 .. $#values ) {
        return ( @places, 'every' )[$n]
            if $value eq $values[$n] || ( "$value$values[$n]" =~ /^[0-9.]+$/ && $value == $values[$n] );
    }
    return "? $value";
}

sub named { my $branch = shift; return defined $branch ? $place{$branch} // $branch : '-' }

# Who is signed in: `desk` a staff account at the desk, `opac` the patron at the OPAC,
# whose session is at the branch of the patron, `job` nobody.
sub signed_in {
    my $who = shift;
    C4::Context->interface( $who eq 'opac' ? 'opac' : $who eq 'job' ? 'commandline' : 'intranet' );
    return C4::Context->unset_userenv if $who eq 'job';
    my $branch = $code{ $who eq 'opac' ? 'patron' : $who };
    C4::Context->set_userenv( $patron, 'oracle', $type, 'Oracle', 'Oracle', $branch, 'Ficticia', 0, '', '', '' );
}

# Runs one case and undoes what it wrote.
sub case {
    my ( $preferences, $columns, $run ) = @_;
    local %ENV = ( %ENV, map { ( "OVERRIDE_SYSPREF_$_" => $preferences->{$_} ) } keys %$preferences );
    Koha::Cache::Memory::Lite->flush;
    $dbh->do('SAVEPOINT one_case');
    my @answer = eval { $run->() };
    my $failure = $@;
    $dbh->do('ROLLBACK TO SAVEPOINT one_case');
    die $failure if $failure;
    say join "\t", $columns->[0], ( join ',', map { "$_=$preferences->{$_}" } sort keys %$preferences ),
        @$columns[ 1 .. $#$columns ], map { defined $_ && $_ ne '' ? $_ : '-' } @answer;
}

sub item { return Koha::Items->find( $items[ shift // 0 ] ) }
sub who  { return Koha::Patrons->find( $patron ) }

# A loan made at the branch `loan`, `$late` days late, of the first Item, which stays where
# the case put it.
sub lent {
    my ( $late, $where, $which ) = @_;
    return Koha::Checkout->new(
        {
            borrowernumber => $patron, itemnumber => $items[ $which // 0 ], branchcode => $code{ $where // 'loan' },
            date_due       => dt_from_string->truncate( to => 'day' )->subtract( days => $late // -5 )
                ->set( hour => 23, minute => 59 ),
            issuedate => dt_from_string->subtract( days => 30 ),
        }
    )->store->get_from_storage;
}

sub hold {
    my ( $which, $pickup, $item ) = @_;
    return Koha::Hold->new(
        {
            borrowernumber => $patron, biblionumber => $which->biblionumber, itemnumber => $item ? $which->id : undef,
            branchcode     => $code{$pickup}, priority => 1, reservedate => dt_from_string->ymd,
            item_level_hold => $item ? 1 : 0,
        }
    )->store;
}

sub days_from_today {
    my $date = dt_from_string(shift)->truncate( to => 'day' );
    return $date->delta_days( dt_from_string->truncate( to => 'day' ) )->in_units('days');
}

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/which_branch_rules.pl';
say "# question\tpreferences\tcase\tanswer";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, ?, 1)},
        {}, $code{$_}, "Ficticia $_" )
        for @places;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $type
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $type );
    $patron = Koha::Patron->new(
        {
            categorycode => $type, branchcode => $code{patron}, surname => 'Ficticio', cardnumber => $type,
            dateexpiry   => '2099-12-31',
        }
    )->store->borrowernumber;

    # The first Item belongs to `home` and is at `holding`; the others belong elsewhere.
    for my $where ( [qw( home holding )], [qw( home loan )], [qw( loan holding )], [qw( loan loan )] ) {
        my ($biblio) = AddBiblio( MARC::Record->new, '' );
        $dbh->do( 'UPDATE biblioitems SET itemtype = ? WHERE biblionumber = ?', {}, $type, $biblio );
        push @items, Koha::Item->new(
            {
                biblionumber  => $biblio, homebranch => $code{ $where->[0] }, holdingbranch => $code{ $where->[1] },
                itype         => $type, barcode => $type . scalar @items, replacementprice => 0,
            }
        )->store->itemnumber;
    }

    for my $name ( sort keys %by_place ) {
        my @values = @{ $by_place{$name} };
        rule( $name, $places[$_], $values[$_] ) for 0 .. $#values;
    }
    rule( 'lengthunit',              undef, 'days' );
    rule( 'chargeperiod',            undef, 1 );
    rule( 'chargeperiod_charge_at',  undef, 0 );
    rule( 'firstremind',             undef, 0 );
    rule( 'suspension_chargeperiod', undef, 1 );
    rule( 'reservesallowed',         undef, 9 );
    rule( 'holds_per_record',        undef, 9 );

    my @control;
    for my $by (qw( ItemHomeLibrary PatronLibrary PickupLibrary )) {
        push @control, { CircControl => $by, HomeOrHoldingBranch => $_ } for qw( homebranch holdingbranch );
    }

    # Lending and the loan.
    signed_in('desk');
    for my $control (@control) {
        case( $control, [ 'loan_period', 'desk' ], sub {
            my $issue = AddIssue( who(), item()->barcode );
            return whose( 'issuelength', days_from_today( $issue->date_due ) );
        } );
    }
    for my $who (qw( desk opac job )) {
        signed_in($who);
        for my $control (@control) {
            case( $control, [ 'renewal_period', $who ], sub {
                lent();
                AddRenewal( { borrowernumber => $patron, itemnumber => $items[0], branch => $code{desk}, skip_record_index => 1 } );
                my $due = Koha::Checkouts->find( { itemnumber => $items[0] } )->date_due;
                return whose( 'renewalperiod', days_from_today($due) );
            } );
            case( $control, [ 'renewals_allowed', $who ], sub {
                lent();
                return whose( 'renewalsallowed', ( GetRenewCount( who(), item() ) )[1] );
            } );
            case( $control, [ 'fine', $who ], sub {
                my $issue = lent(1);
                C4::Circulation::_CalculateAndUpdateFine(
                    { borrower => who()->unblessed, item => item()->unblessed, issue => $issue } );
                my $line = Koha::Account::Lines->search( { borrowernumber => $patron } )->next;
                return ( whose( 'fine', $line && $line->amount ), 'line of ' . named( $line && $line->branchcode ) );
            } );
            case( $control, [ 'suspension', $who ], sub {
                my $today = dt_from_string;
                my $until = C4::Circulation::_calculate_new_debar_dt(
                    who(), item(), $today->clone->subtract( days => 1 ), $today );
                return whose( 'finedays', $until && days_from_today($until) );
            } );
        }
    }

    # How many loans count against the limit of the branch that supplies the rule.
    signed_in('desk');
    for my $control (@control) {
        for my $rule ( qw( home holding patron desk ), undef ) {
            for my $loan ( [qw( 1 desk )], [qw( 1 loan )], [qw( 2 desk )], [qw( 2 loan )], [qw( 3 desk )], [qw( 3 loan )] ) {
                case( $control, [ 'loan_limit', join ' ', 'rule of', $rule // 'every',
                    'loan at', $loan->[1], 'of an Item of', map { named($_) } item( $loan->[0] )->homebranch, item( $loan->[0] )->holdingbranch ], sub {
                    rule( 'maxissueqty', $rule, 1 );
                    lent( undef, $loan->[1], $loan->[0] );
                    my $many = TooMany( who(), item() );
                    return $many ? 'counted' : 'free';
                } );
            }
        }
    }

    # Lending when the branches are independent.
    for my $branch (qw( homebranch holdingbranch )) {
        for my $desk (qw( home holding desk )) {
            signed_in($desk);
            case( { IndependentBranches => 1, HomeOrHoldingBranch => $branch }, [ 'lend_apart', $desk ], sub {
                my ($impossible) = CanBookBeIssued( who(), item()->barcode );
                return $impossible->{ITEMNOTSAMEBRANCH} ? 'refused, Item of ' . named( $impossible->{itemhomebranch} ) : 'lent';
            } );
        }
    }

    # Holds.
    signed_in('desk');
    my %forbids = (
        reservesallowed => 0, holds_per_record => 0, holdallowed => 'not_allowed', max_holds => 0,
        holds_per_day   => 0,
    );
    for my $control (qw( PatronLibrary ItemHomeLibrary )) {
        my $given = { ReservesControlBranch => $control };
        for my $name ( sort keys %forbids ) {
            for my $where (@places) {
                case( $given, [ 'hold', "$name refuses at $where" ], sub {
                    rule( $name, $where, $forbids{$name} );
                    return CanItemBeReserved( who(), item(), $code{desk} )->{status};
                } );
            }
        }
        for my $where (@places) {
            case( $given, [ 'hold_caught', "holdallowed refuses at $where" ], sub {
                rule( 'holdallowed', $where, 'not_allowed' );
                hold( item(), 'desk' );
                my ($found) = CheckReserves( item() );
                return $found ? 'caught' : 'passed';
            } );
        }
        case( $given, [ 'hold_fee', 'desk' ], sub { return whose( 'hold_fee', item()->holds_fee( who() ) ) } );
        case( $given, [ 'opacitemholds', 'desk' ], sub {
            return whose( 'opacitemholds',
                Koha::CirculationRules->get_opacitemholds_policy( { item => item(), patron => who() } ) );
        } );
        case( $given, [ 'onshelfholds', 'desk' ], sub {
            return whose( 'onshelfholds',
                Koha::CirculationRules->get_onshelfholds_policy( { item => item(), patron => who() } ) );
        } );
        # Which holds count against the limit of holds: one for an Item of each branch, and
        # one for any Item, which has no Item to look at.
        for my $counted ( 1, 2 ) {
            for my $item_level ( 1, 0 ) {
                case( $given, [ 'hold_limit', join ' ', $item_level ? 'hold of an Item of' : 'hold of any Item of the record of',
                    named( item($counted)->homebranch ) ], sub {
                    rule( 'reservesallowed', $_, 1 ) for @places;
                    hold( item($counted), 'desk', $item_level );
                    return CanItemBeReserved( who(), item(), $code{desk} )->{status};
                } );
            }
        }
    }
    for my $apart ( 0, 1 ) {
        for my $others ( 0, 1 ) {
            case( { IndependentBranches => $apart, canreservefromotherbranches => $others }, [ 'hold_apart', 'desk' ], sub {
                return CanItemBeReserved( who(), item(), $code{desk} )->{status};
            } );
        }
    }

    # Returning.
    for my $where (qw( anywhere homebranch holdingbranch homeorholdingbranch )) {
        for my $desk (qw( home holding desk )) {
            signed_in($desk);
            case( { AllowReturnToBranch => $where }, [ 'return_taken', $desk ], sub {
                lent();
                my ( $done, $messages ) = AddReturn( item()->barcode, $code{$desk} );
                my $wrong = $messages->{Wrongbranch};
                return $done ? 'taken' : 'refused, right branch ' . named( $wrong && $wrong->{Rightbranch} );
            } );
        }
    }
    signed_in('desk');
    for my $control (qw( ItemHomeLibrary ItemHoldingLibrary CheckInLibrary )) {
        for my $where (@places) {
            for my $automatic ( 1, 0 ) {
                case( { CircControlReturnsBranch => $control, AutomaticItemReturn => $automatic },
                    [ 'return_to', "stays by the rule of $where" ], sub {
                    rule( 'returnbranch', $where, 'noreturn' );
                    lent();
                    my ( $done, $messages ) = AddReturn( item()->barcode, $code{desk} );
                    return $messages->{WasTransfered} ? 'sent to ' . named( $messages->{TransferTo} )
                        : $messages->{NeedsTransfer} ? 'asked to send to ' . named( $messages->{NeedsTransfer} )
                        :                              'stays';
                } );
            }
        }
    }

    # A lost Item.
    for my $control (qw( ItemHomeLibrary PatronLibrary PickupLibrary )) {
        for my $branch (qw( homebranch holdingbranch )) {
            for my $who (qw( desk job )) {
                signed_in($who);
                case( { LostChargesControl => $control, HomeOrHoldingBranch => $branch }, [ 'lost_fee', $who ], sub {
                    lent();
                    chargelostitem( $patron, $items[0], 0, 'Ficticio' );
                    my $line = Koha::Account::Lines->search( { borrowernumber => $patron } )->next;
                    return ( whose( 'lost_item_processing_fee', $line && $line->amount ),
                        'line of ' . named( $line && $line->branchcode ) );
                } );
            }
        }
    }
    signed_in('desk');
    for my $control (qw( CheckinLibrary ItemHomeBranch ItemHoldingBranch )) {
        for my $where (@places) {
            case( { RefundLostOnReturnControl => $control }, [ 'lost_refund', "refused at $where" ], sub {
                rule( 'lostreturn', $where, 0 );
                my $rules = Koha::CirculationRules->get_lostreturn_policy( { item => item(), return_branch => $code{desk} } );
                return $rules->{lostreturn} || 'no refund';
            } );
        }
    }

    # The branch a renewal is counted for.
    for my $value (qw( opacrenew itemhomebranch patronhomebranch checkoutbranch none )) {
        signed_in('opac');
        case( { OpacRenewalBranch => $value }, [ 'renewal_counted', 'opac' ], sub {
            lent();
            return named( item()->renewal_branchcode );
        } );
    }
    for my $value (qw( apirenew itemhomebranch patronhomebranch checkoutbranch apiuserbranch none )) {
        signed_in('desk');
        C4::Context->interface('api');
        case( { RESTAPIRenewalBranch => $value }, [ 'renewal_counted', 'api' ], sub {
            lent();
            return named( item()->renewal_branchcode );
        } );
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one. Those of loans and holds go past the archived ones too.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items circulation_rules action_logs
    accountlines account_offsets message_queue statistics branchtransfers checkout_renewals);
$dbh->do( "ALTER TABLE issues AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(issue_id), 0) FROM (SELECT issue_id FROM issues UNION SELECT issue_id FROM old_issues) a") );
$dbh->do( "ALTER TABLE reserves AUTO_INCREMENT = "
        . $dbh->selectrow_array("SELECT 1 + COALESCE(MAX(reserve_id), 0) FROM (SELECT reserve_id FROM reserves UNION SELECT reserve_id FROM old_reserves) a") );
die $failure if $failure;
