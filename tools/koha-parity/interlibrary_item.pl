#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with the Item of a book another library lent us, from the lending
# (`Koha::ILL::Request::check_out`) to the return, for the evolution roadmap item W6-03
# (docs/specs/circulation/interlibrary-loan.md, section 14), in
# `crates/elzevir-domain/tests/data/koha-interlibrary-item-oracle.tsv`.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variables, so none is written. Fictional branches, categories, Item types, rules, patrons,
# records, Items, holds and requests are inserted inside one transaction that is undone at the
# end, and the next ids are put back. Nothing is sent: jobs, the index and the notices are cut
# off, and no backend is loaded. It prints tab-separated lines:
#   made <what> <value>                the Item the lending creates
#   lend <case> <lent, or what stops it> <state of the request after>
#   desk <who> <what refuses> <what asks to be confirmed>
#   hold <case> <what is said to who asks for it>
#   back <case> <what the desk is told> <state of the request after>
#   gone <case> <value>
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddReturn CanBookBeIssued );
use C4::Context;
use C4::Reserves qw( AddReserve CanItemBeReserved );
use Koha::Account::Lines;
use Koha::Checkouts;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Holds;
use Koha::ILL::Request;
use Koha::ILL::Requests;
use Koha::Items;
use Koha::Patron;
use Koha::Patrons;
use MARC::Field;
use MARC::Record;

my ( $code, $other ) = qw( FICTILLA FICTILLB );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
{
    no warnings qw( redefine once );
    require Koha::BackgroundJob;
    require Koha::SearchEngine::Indexer;
    *Koha::BackgroundJob::enqueue          = sub { return };
    *C4::Biblio::ModZebra                  = sub { return };
    *C4::Circulation::SendCirculationAlert = sub { return };
    *Koha::ILL::Request::send_staff_notice  = sub { return };
    *Koha::ILL::Request::send_patron_notice = sub { return };
}
my %prefs = (
    SearchEngine => 'Zebra', RealTimeHoldsQueue => 0, ILLModule => 1, CirculateILL => 1, IllLog => 0,
    AllowNotForLoanOverride => 1, IssueLostItem => 'confirm', AutoReturnCheckedOutItems => 0, IndependentBranches => 0,
    AllowReturnToBranch => 'anywhere', RecordStaffUserOnCheckout => 0, UpdateTotalIssuesOnCirc => 0, AutomaticItemReturn => 0,
    useDaysMode => 'Calendar', ReturnBeforeExpiry => 0, UseRecalls => 0, noissuescharge => 5, AllFinesNeedOverride => 1,
    AllowFineOverride => 0, OpacSuppression => 1, RecordLocalUseOnReturn => 0,
);
$ENV{"OVERRIDE_SYSPREF_$_"} = $prefs{$_} for keys %prefs;

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/interlibrary_item.pl';

my @counted = qw(
    borrowers biblio biblioitems biblio_metadata items statistics action_logs message_queue accountlines account_offsets
    circulation_rules illrequests reserves branchtransfers zebraqueue checkout_renewals
);
my %next = map {
    $_ => $dbh->selectrow_array(
        'SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?', {}, $_
    )
} @counted, 'issues';

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ ) for $code, $other;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod) VALUES (?, 'Ficticia', ?, 12)},
        {}, @$_
    ) for [ $code, 'A' ], [ $other, 'X' ];
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description, notforloan) VALUES (?, 'Ficticio', ?)}, {}, @$_ )
        for [ $code, 0 ], [ $other, 1 ];
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    Koha::CirculationRules->set_rules(
        {
            branchcode => undef, categorycode => undef, itemtype => $code,
            rules      => {
                maxissueqty => 50, reservesallowed => 50, holds_per_record => 50, holds_per_day => 50, onshelfholds => 1,
                renewalsallowed => 5, issuelength => 14, renewalperiod => 7, lengthunit => 'days',
            },
        }
    );
    Koha::CirculationRules->set_rules(
        { branchcode => undef, categorycode => $code, rules => { patron_maxissueqty => 2 } } );
    my $made       = 0;
    my $new_patron = sub {
        my (%fields) = @_;
        return Koha::Patron->new(
            {
                categorycode => $code, branchcode => $code, surname => 'Ficticio', cardnumber => 'FICTILL' . ++$made,
                dateexpiry   => '2099-12-31', %fields,
            }
        )->store;
    };
    my $say  = sub { say join "\t", @_ };
    my $keys = sub { my %h = %{ $_[0] // {} }; return join( ' ', sort grep { $h{$_} && /^[A-Za-z_]+$/ } keys %h ) || '-' };

    # A request with the record the standard form makes: hidden, and with no Item.
    my $ask = sub {
        my ( $patron, %fields ) = @_;
        my $record = MARC::Record->new;
        $record->append_fields( MARC::Field->new( '245', '0', '0', a => 'Livro ficticio' ), MARC::Field->new( '942', '', '', n => '1' ) );
        my ($biblionumber) = AddBiblio( $record, '' );
        my %row = (
            borrowernumber => $patron->borrowernumber, branchcode => $code, status => 'REQ', placed => dt_from_string->ymd,
            biblio_id      => $biblionumber, %fields
        );
        my @names = sort keys %row;
        $dbh->do( 'INSERT INTO illrequests (' . join( ',', @names ) . ') VALUES (' . join( ',', map { '?' } @names ) . ')',
            {}, @row{@names} );
        return Koha::ILL::Requests->find( $dbh->last_insert_id( undef, undef, 'illrequests', undef ) );
    };
    my $state = sub { return Koha::ILL::Requests->find( $_[0]->illrequest_id )->get_column('status') };
    my $item  = sub { return Koha::Items->search( { biblionumber => $_[0]->biblio_id } )->next };
    my $lend  = sub {
        my ( $case, $request, %how ) = @_;
        # As the page does: the request is read again each time.
        $request = Koha::ILL::Requests->find( $request->illrequest_id );
        my $answer = $request->check_out( { stage => 'form', item_type => $code, branchcode => $code, %how } );
        my $value  = $answer->{value};
        my $stops  = $value->{check_out_errors} // {};
        $say->(
            'lend', $case,
            $answer->{stage} eq 'done_check_out' ? 'lent' : join(
                '; ', map { "$_: " . $keys->( $stops->{$_} || $value->{$_} ) } grep { $stops->{$_} || $value->{$_} } qw( error confirm alerts messages errors )
            ),
            $state->($request)
        ) if $case;
        return $item->($request);
    };

    # The Item that the lending makes.
    my $patron  = $new_patron->();
    my $request = $ask->($patron);
    my $book    = $lend->( 'nothing in the way', $request );
    $say->( 'made', 'barcode', $book->barcode eq 'ILL-' . $request->illrequest_id ? 'ILL- and the number of the request' : $book->barcode );
    $say->( 'made', $_, $book->$_ eq $code ? 'the branch the desk chose' : $book->$_ // '-' ) for qw( homebranch holdingbranch location );
    $say->( 'made', 'of the record', Koha::Items->search( { biblionumber => $request->biblio_id } )->count . ' Item' );
    $say->( 'made', 'the public sees the record', $book->biblio->hidden_in_opac( { rules => {} } ) || $book->biblio->metadata->record->subfield( '942', 'n' ) ? 'no' : 'yes' );

    # What stops the lending from the page of the request.
    my $full = $new_patron->();
    $lend->( undef, $ask->($full) ) for 1, 2;
    $lend->( 'the category lends 2 and has 2', $ask->($full) );
    my $owes = $new_patron->();
    $owes->account->add_debit( { amount => 10, type => 'MANUAL', interface => 'commandline' } );
    $lend->( 'the patron owes over the limit', $ask->($owes) );
    $lend->( 'the enrolment has ended',        $ask->( $new_patron->( dateexpiry => '2001-01-01' ) ) );
    $lend->( 'an Item type that is not lent',  $ask->( $new_patron->() ), item_type => $other );
    $lend->( 'the day of return has passed',   $ask->( $new_patron->() ), duedate => dt_from_string->subtract( days => 1 )->ymd );
    my $local = $new_patron->( categorycode => $other );
    $lend->( 'used in the library, by its card', $ask->( $new_patron->() ), inhouse => $local->cardnumber );
    my $twice = $ask->( $new_patron->() );
    Koha::Item->new( { biblionumber => $twice->biblio_id, homebranch => $code, holdingbranch => $code, itype => $code, barcode => "FICTTWO$_" } )->store for 1, 2;
    $lend->( 'the record has two Items', $twice );
    my $again = $ask->( $new_patron->() );
    AddReturn( $lend->( undef, $again )->barcode, $code );
    $lend->( 'it came back and is lent again', $again );

    # The desk, with the Item back on the shelf.
    my $asked = $new_patron->();
    my $shelf = $ask->($asked);
    AddReturn( $lend->( undef, $shelf )->barcode, $code );
    for my $who ( [ 'the patron who asked', $asked ], [ 'another patron', $new_patron->() ] ) {
        my ( $impossible, $confirm ) = CanBookBeIssued( $who->[1], $item->($shelf)->barcode );
        $say->( 'desk', $who->[0], $keys->($impossible), $keys->($confirm) );
    }

    # A hold on it, and its return.
    my $wants = $new_patron->();
    my $away  = $ask->( $new_patron->() );
    my $lent  = $lend->( undef, $away );
    $say->( 'hold', 'another patron, while it is lent', CanItemBeReserved( $wants, $lent )->{status} );
    AddReserve( { branchcode => $code, borrowernumber => $wants->borrowernumber, biblionumber => $lent->biblionumber, priority => 1 } );
    my $told = sub { my ($m) = @_; return $keys->( { map { $_ => 1 } grep { defined $m->{$_} && $m->{$_} } keys %{$m} } ) };
    my $back = sub {
        my ( $case, $from, $where ) = @_;
        my ( $done, $messages ) = AddReturn( $item->($from)->barcode, $where );
        $say->( 'back', $case, $told->($messages), $state->($from) );
    };
    $back->( 'another patron waits for it', $away, $code );
    my $plain = $ask->( $new_patron->() );
    $lend->( undef, $plain );
    $back->( 'at its branch', $plain, $code );
    my $far = $ask->( $new_patron->() );
    $lend->( undef, $far );
    $back->( 'at another branch', $far, $other );
    $say->( 'back', 'at another branch, where it is then', $item->($far)->holdingbranch eq $other ? 'there' : 'its branch', $item->($far)->get_transfer ? 'a transfer home' : 'no transfer' );

    # Lost, and out of the catalog.
    my $lost = $ask->( $new_patron->() );
    my $gone = $lend->( undef, $lost );
    $gone->itemlost(1)->store;
    $say->( 'gone', 'lost while lent, the request', $state->($lost) );
    $say->( 'gone', 'may be deleted once returned', $item->($plain)->safe_to_delete ? 'yes' : 'no' );
    $say->( 'gone', 'may be deleted while lent', $gone->safe_to_delete ? 'yes' : 'no: ' . $gone->safe_to_delete->messages->[0]->message );
    $say->( 'gone', 'the request once finished leaves the Item', do { $plain->discard_changes; $plain->mark_completed; $item->($plain) ? 'in the catalog' : 'deleted' } );
    1;
} or warn $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for grep { $next{$_} } keys %next;
