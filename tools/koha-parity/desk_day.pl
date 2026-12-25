#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Does a staged desk day on a COPY of a library, with Koha's own functions, for
# `elzevir desk-day` (docs/specs/migration/desk-day.md). It WRITES to the database: back the
# copy up before and restore it after.
#
#     sudo koha-shell INSTANCE -c 'perl desk_day.pl --on-a-copy /tmp/plan.json' > day.json
#
# The output holds Koha's numbers, keys, dates and amounts only: no name, card number or
# barcode.

use Modern::Perl;
use Getopt::Long qw( GetOptions );
use JSON         qw( from_json to_json );

use C4::Auth qw( haspermission );
use C4::Context;
use C4::Circulation qw( AddIssue AddRenewal AddReturn CanBookBeIssued CanBookBeRenewed LostItem transferbook );
use C4::Reserves    qw( AddReserve CalculatePriority CanBookBeReserved CanItemBeReserved );
use Koha::DateUtils qw( dt_from_string );
use Koha::Account::CreditType;
use Koha::Account::CreditTypes;
use Koha::Account::Lines;
use Koha::Holds;
use Koha::Items;
use Koha::Patrons;

my $on_a_copy;
GetOptions( 'on-a-copy' => \$on_a_copy ) or die "usage: desk_day.pl --on-a-copy PLAN.json\n";
die "desk_day.pl writes to the database: run it on a copy, with --on-a-copy\n" unless $on_a_copy;
my $plan_path = shift @ARGV or die "usage: desk_day.pl --on-a-copy PLAN.json\n";

open my $plan_file, '<', $plan_path or die "$plan_path: $!\n";
my $plan = from_json( do { local $/; <$plan_file> } );
die "$plan_path: the plan is a list of steps\n" unless ref $plan eq 'ARRAY';
die "$plan_path: more than 10000 steps\n" if @$plan > 10_000;

my $format = sub { $_[0]->strftime('%Y-%m-%d %H:%M') };

# The desk is the branch where the Item is, or the patron's branch (item 3).
sub desk {
    my ($branch) = @_;
    # No staff member stands behind the steps: `manager_id` stays empty.
    C4::Context->set_userenv( undef, undef, undef, 'Parity', 'Parity', $branch, $branch, 0 );
}

# The patron's outstanding debits, in cents (item 5).
sub balance {
    my ($patron) = @_;
    return undef unless $patron;
    my $owed = $patron->account->outstanding_debits->total_outstanding // 0;
    return 0 + sprintf( '%.0f', $owed * 100 );
}

sub cents { return 0 + sprintf( '%.0f', ( $_[0] // 0 ) * 100 ) }

# The patron's account lines, oldest first: type, status, amount and what is still owed,
# in cents (item 6). Types and statuses are Koha's codes, never a note.
sub lines {
    my ($patron) = @_;
    return undef unless $patron;
    my $lines = Koha::Account::Lines->search(
        { borrowernumber => $patron->borrowernumber },
        { order_by       => 'accountlines_id' }
    );
    return [
        map {
            join ' ',
                ( $_->debit_type_code // $_->credit_type_code // '-' ),
                ( $_->status // '-' ),
                cents( $_->amount ), cents( $_->amountoutstanding )
        } $lines->as_list
    ];
}

# The uppercase keys of a CanBookBeIssued hash, sorted: the others carry values.
sub keys_of {
    my ($hash) = @_;
    return join ',', sort grep { /^[A-Z_]+$/ } keys %{ $hash // {} };
}

# An on-site checkout is due at 23:59 of the day, as circ/circulation.pl sets it
# (`today_due_date_and_time`) and passes it on with `onsite_checkout` (checkout.md, item 20).
sub checkout {
    my ( $step, $patron, $item ) = @_;
    desk( $item->holdingbranch );
    my $on_site = $step->{on_site} ? 1 : 0;
    my $due     = $on_site ? dt_from_string()->set( hour => 23, minute => 59, second => 0 ) : undef;
    my ( $impossible, $confirm ) =
        CanBookBeIssued( $patron, $item->barcode, $due, undef, undef, { onsite_checkout => $on_site } );
    my $impossible_keys = keys_of($impossible);
    return "impossible $impossible_keys" if $impossible_keys;
    my $confirm_keys = keys_of($confirm);
    return "confirm $confirm_keys" if $confirm_keys && !$step->{confirm};
    my $checkout = AddIssue( $patron, $item->barcode, $due, undef, undef, undef, { onsite_checkout => $on_site } );
    return 'unknown' unless $checkout;
    return 'ok due ' . $format->( dt_from_string( $checkout->date_due ) );
}

sub checkin {
    my ( $step, $item ) = @_;
    # The desk is the step's branch, else where the Item is (transfers.md, section 4).
    my $branch = $step->{desk} // $item->holdingbranch;
    desk($branch);
    my ( $returned, $messages ) = AddReturn( $item->barcode, $branch );
    # A refusal by the branch (`Wrongbranch`) also says `NotIssued` when there was no loan.
    my $state =
          $returned               ? 'ok'
        : $messages->{Wrongbranch} ? 'refused'
        : $messages->{LocalUse}    ? 'local_use'
        : $messages->{NotIssued}   ? 'not_on_loan'
        :                            'refused';
    my $found = $messages->{ResFound};
    my $hold  = $found ? "$found->{ResFound} borrowernumber $found->{borrowernumber}" : 'none';
    return "$state; $hold";
}

# Sends the Item by hand from the desk's branch, as circ/branchtransfers.pl does
# (transfers.md, items 1 to 5): `ok` or `no`, the keys other than the hold, and the hold.
sub transfer {
    my ( $step, $item ) = @_;
    my $from = $step->{from} // $item->holdingbranch;
    desk($from);
    my ( $sent, $messages ) = transferbook(
        {
            from_branch     => $from,
            to_branch       => $step->{to},
            barcode         => $item->barcode,
            ignore_reserves => $step->{ignore_hold} ? 1 : 0,
            trigger         => 'Manual',
        }
    );
    my @keys = sort grep { exists $messages->{$_} }
        qw( BadBarcode DestinationEqualsHolding NotAllowed WasReturned WasTransfered );
    my $found = $messages->{ResFound};
    my $hold  = $found ? "$found->{ResFound} borrowernumber $found->{borrowernumber}" : 'none';
    return ( $sent ? 'ok' : 'no' ) . ' ' . ( @keys ? join( ',', @keys ) : '-' ) . "; $hold";
}

# Where the Item is and where its open transfer goes, by branch code, changing nothing
# (transfers.md, item 17). A transfer asked for but never sent says `requested`.
sub whereabouts {
    my ($item) = @_;
    my $transfer = $item->get_transfer;
    return 'at ' . $item->holdingbranch . '; none' unless $transfer;
    my $going = ( $transfer->datesent ? 'to ' : 'requested ' ) . $transfer->tobranch . ' ' . ( $transfer->reason // '' );
    $going =~ s/\s+$//;
    return 'at ' . $item->holdingbranch . "; $going";
}

# What each Elzevir permission needs in Koha: the requirement of Koha's page for that
# work (docs/specs/operations/staff-profiles.md, item 17).
my %requirement = (
    staff_interface => { catalogue        => 1 },
    system          => { parameters       => 'parameters_remaining_permissions' },
    circulation_policy =>
        { parameters => { manage_circ_rules => 1, manage_transfers => 1 }, tools => 'edit_calendar' },
    money_policy    => { parameters => { manage_circ_rules => 1, manage_sysprefs => 1 } },
    notices_policy  => { tools => { edit_notices => 1, edit_notice_status_triggers => 1 } },
    catalog_policy  => { parameters => { manage_sysprefs => 1, manage_classifications => 1 } },
    catalog_servers => { parameters       => 'manage_search_targets' },
    opac_appearance => { parameters       => 'manage_sysprefs' },
    staff_accounts  => { permissions      => 1, staffaccess => 1 },
    cataloguing     => { editcatalogue    => 'edit_catalogue' },
    operate_desk    => { circulate        => 'circulate_remaining_permissions' },
    manage_restrictions     => { circulate => 'manage_restrictions' },
    circulation_back_office => { circulate => 'circulate_remaining_permissions' },
    desk_exception          =>
        { circulate => [ 'circulate_remaining_permissions', 'force_checkout', 'override_renewals' ] },
    holds           => { reserveforothers => 'place_holds' },
    receive_payments => { updatecharges   => 'remaining_permissions', borrowers => 'edit_borrowers' },
    write_off       => { updatecharges    => 'writeoff', borrowers => 'edit_borrowers' },
    see_patrons     => { borrowers        => [ 'list_borrowers', 'edit_borrowers' ] },
    edit_patrons    => { borrowers        => 'edit_borrowers' },
    merge_patrons   => { borrowers        => 'merge_borrowers' },
    anonymize_patrons =>
        { borrowers => 'delete_borrowers', tools => 'delete_anonymize_patrons' },
    patron_privacy  => { borrowers => { view_checkout_history => 1, view_holds_history => 1 } },
    run_reports     => { reports          => 'execute_reports' },
    report_studio   => { reports          => 'create_reports' },
    report_sql      => { reports          => 'create_reports' },
    report_export   => { reports          => 'execute_reports' },
);

# Whether the staff login may do the work, at the staff interface; changes nothing.
sub may {
    my ($step) = @_;
    my $needs = $requirement{ $step->{permission} // '' } or return 'unknown';
    my $login = $step->{login} // '';
    return ( haspermission( $login, { catalogue => 1 } ) && haspermission( $login, $needs ) ) ? 'yes' : 'no';
}

# Marks the Item lost from its page, as catalogue/updateitem.pl does with `cud-set_lost`.
sub lose {
    my ( $step, $item ) = @_;
    desk( $item->holdingbranch );
    my $lost = $step->{lost} // 1;
    return 'unchanged' if $item->itemlost eq $lost;
    $item->itemlost($lost)->store;
    LostItem( $item->itemnumber, 'moredetail' ) if $lost;
    return 'ok';
}

sub renew {
    my ( $patron, $item ) = @_;
    my $checkout = $item->checkout or return 'no_checkout';
    desk( $item->holdingbranch );
    my ( $renewable, $reason ) = CanBookBeRenewed( $patron, $checkout );
    return $reason // 'unknown' unless $renewable;
    my $due = AddRenewal(
        {
            borrowernumber => $patron->borrowernumber,
            itemnumber     => $item->itemnumber,
            branch         => $item->holdingbranch,
        }
    );
    return 'ok due ' . $format->( dt_from_string($due) );
}

sub hold {
    my ( $step, $patron, $item ) = @_;
    my $pickup = $patron->branchcode;
    desk($pickup);
    my $level = $step->{level} // 'record';
    my $can =
        $level eq 'item'
        ? CanItemBeReserved( $patron, $item, $pickup )
        : CanBookBeReserved( $patron->borrowernumber, $item->biblionumber, $pickup );
    return $can->{status} unless $can->{status} eq 'OK';
    my $hold_id = AddReserve(
        {
            branchcode     => $pickup,
            borrowernumber => $patron->borrowernumber,
            biblionumber   => $item->biblionumber,
            itemnumber     => $level eq 'item' ? $item->itemnumber : undef,
            priority       => CalculatePriority( $item->biblionumber ),
        }
    );
    my $placed = $hold_id && Koha::Holds->find($hold_id);
    return $placed ? 'ok priority ' . $placed->priority : 'unknown';
}

# A payment, or a settlement of the plan's `credit` (item 4): `Replacement` and
# `Compensation` are credit types the library makes in Koha, made here when missing.
sub pay {
    my ( $step, $patron ) = @_;
    desk( $patron->branchcode );
    my $type = uc( $step->{credit} // 'Payment' );
    unless ( Koha::Account::CreditTypes->find($type) ) {
        Koha::Account::CreditType->new(
            { code => $type, description => ucfirst( lc $type ), can_be_added_manually => 1 } )->store;
    }
    $patron->account->pay(
        {
            amount     => $step->{amount_cents} / 100,
            type       => $type,
            library_id => $patron->branchcode,
            interface  => 'intranet',
        }
    );
    return 'ok';
}

# Voids the patron's newest credit that is not void yet (item 4); with no staff member, as
# `commandline`, so that `manager_id` and the branch stay empty.
sub void_credit {
    my ($patron) = @_;
    my $credit = Koha::Account::Lines->search(
        {
            borrowernumber => $patron->borrowernumber,
            credit_type_code => { '!=' => undef },
            -or => [ status => undef, status => { '!=' => 'VOID' } ],
        },
        { order_by => { -desc => 'accountlines_id' }, rows => 1 }
    )->next;
    return 'none' unless $credit;
    $credit->void( { interface => 'commandline' } );
    return 'ok';
}

my @steps;
for my $step (@$plan) {
    my $op     = $step->{op} // '';
    my $item   = defined $step->{itemnumber} ? Koha::Items->find( $step->{itemnumber} ) : undef;
    my $patron = defined $step->{borrowernumber} ? Koha::Patrons->find( $step->{borrowernumber} ) : undef;
    # The patron of a checkin, renewal or loss is the one who has the loan; a checkin of
    # an Item not on loan reads the account of the patron the step names, if any.
    if ( ( $op eq 'checkin' || $op eq 'renew' || $op eq 'lose' || $op eq 'transfer' ) && $item && $item->checkout ) {
        $patron = $item->checkout->patron;
    }
    my $at = $format->( dt_from_string() );
    my $answer;
    if ( $op eq 'may' ) {
        $answer = may($step);
    } elsif ( $op eq 'pay' ) {
        $answer = $patron ? pay( $step, $patron ) : 'unknown';
    } elsif ( $op eq 'void' ) {
        $answer = $patron ? void_credit($patron) : 'unknown';
    } elsif ( !$item ) {
        $answer = 'unknown';
    } elsif ( $op eq 'checkout' ) {
        $answer = $patron ? checkout( $step, $patron, $item ) : 'unknown';
    } elsif ( $op eq 'checkin' ) {
        $answer = checkin( $step, $item );
    } elsif ( $op eq 'renew' ) {
        $answer = $patron ? renew( $patron, $item ) : 'no_checkout';
    } elsif ( $op eq 'lose' ) {
        $answer = lose( $step, $item );
    } elsif ( $op eq 'transfer' ) {
        $answer = transfer( $step, $item );
    } elsif ( $op eq 'where' ) {
        $answer = whereabouts($item);
    } elsif ( $op eq 'hold' ) {
        $answer = $patron ? hold( $step, $patron, $item ) : 'unknown';
    } else {
        die "step " . ( @steps + 1 ) . ": unknown op '$op'\n";
    }
    # The balance is read again, after the step changed it.
    $patron = Koha::Patrons->find( $patron->borrowernumber ) if $patron;
    push @steps,
        {
        %$step,
        at            => $at,
        answer        => $answer,
        balance_cents => balance($patron),
        lines         => lines($patron),
        };
}

print to_json(
    {
        koha_version => C4::Context->preference('Version'),
        steps        => \@steps,
    },
    { canonical => 1, pretty => 1 }
);
