#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the e-mail Koha queues when a hold is cancelled with a reason (docs/specs/
# circulation/holds.md, item 24; evolution roadmap item W2-22, PR 5), in
# `crates/elzevir-store/tests/hold_rules/koha-hold-cancellation-notice.tsv`.
#
# Each line cancels one hold as staff do (`Koha::Hold::cancel` with `cancellation_reason`)
# and tells what reached `message_queue`: how many messages, the transport, the status,
# whether it has the patron's address, and the content, from a letter written here.
#
# Fictional branches, category, Item type, patrons, record, Item, letters and holds are
# inserted inside one transaction that is undone at the end, so nothing is ever sent, and
# the next ids are put back. No patron data. Run it on the disposable oracle only, feeding
# it to `koha-shell library`.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Hold;
use Koha::Item;
use Koha::Patron;
use MARC::Field;
use MARC::Record;

my $code   = 'FICTCAN';
my ( $lives, $owns ) = ( "${code}P", "${code}I" );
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

say "# Koha " . C4::Context->preference('Version')
    . " on the oracle: tools/koha-parity/hold_cancellation_notice.pl";

# Before the transaction, as `ALTER TABLE` commits: a hold moved to the history keeps its id.
my ($next) = $dbh->selectrow_array(
    q{SELECT GREATEST(COALESCE((SELECT MAX(reserve_id) FROM reserves), 0),
                      COALESCE((SELECT MAX(reserve_id) FROM old_reserves), 0)) + 1}
);
$dbh->do("ALTER TABLE reserves AUTO_INCREMENT = $next");

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)},
        {}, $_ )
        for $lives, $owns;
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $code
    );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $code );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $owns, 'Ficticia', 0, '', '', '' );
    my %patron = map {
        my ( $name, $email ) = @$_;
        $name => Koha::Patron->new(
            {
                categorycode => $code, branchcode => $lives, surname => 'Ficticio', firstname => 'Ana',
                cardnumber   => "$code-$name", dateexpiry => '2099-12-31', email => $email,
            }
        )->store
    } [ 'mail', 'ficticio@example.org' ], [ 'none', undef ];
    my $marc = MARC::Record->new;
    $marc->append_fields( MARC::Field->new( '245', '1', '0', a => 'Titulo ficticio' ) );
    my ($biblionumber) = AddBiblio( $marc, '' );
    my $item = Koha::Item->new(
        {
            biblionumber => $biblionumber, homebranch => $owns, holdingbranch => $owns, itype => $code,
            barcode      => $code,
        }
    )->store;
    $dbh->do(
        q{INSERT INTO authorised_values (category, authorised_value, lib) VALUES ('HOLD_CANCELLATION', ?, 'Motivo ficticio')},
        {}, $code
    );
    # A letter the library itself made, if any, would answer in place of these.
    $dbh->do(q{DELETE FROM letter WHERE module = 'reserves' AND code = 'HOLD_CANCELLATION'});

    my $letter = sub {
        my ($branch) = @_;
        $dbh->do(q{DELETE FROM letter WHERE module = 'reserves' AND code = 'HOLD_CANCELLATION'});
        return unless defined $branch;
        $dbh->do(
            q{INSERT INTO letter (module, code, branchcode, name, title, content, message_transport_type, lang)
              VALUES ('reserves', 'HOLD_CANCELLATION', ?, 'Ficticia', 'Cancelada',
                      '<<borrowers.firstname>> <<borrowers.surname>>|<<branches.branchcode>>|<<biblio.title>>|<<reserves.cancellation_reason>>|[% hold.cancellation_reason %]',
                      'email', 'default')}, {}, $branch
        );
    };
    say "# notice\tcase\tmessages\ttransport\tstatus\taddress\tcontent";
    for my $case (
        [ 'no letter, reason',                undef,  'mail', undef, 1 ],
        [ 'letter, reason, queued',           '',     'mail', undef, 1 ],
        [ 'letter, reason, waiting',          '',     'mail', 'W',   1 ],
        [ 'letter, reason, in transit',       '',     'mail', 'T',   1 ],
        [ 'letter, no reason',                '',     'mail', 'W',   0 ],
        [ 'letter, reason, no address',       '',     'none', 'W',   1 ],
        [ 'letter of the patron\'s branch',   $lives, 'mail', 'W',   1 ],
        [ 'letter of the pickup branch',      $owns,  'mail', 'W',   1 ],
        )
    {
        my ( $name, $branch, $who, $found, $reason ) = @$case;
        $letter->($branch);
        my $patron = $patron{$who};
        my $hold   = Koha::Hold->new(
            {
                borrowernumber => $patron->borrowernumber, biblionumber => $biblionumber, branchcode => $owns,
                priority       => $found ? 0 : 1, reservedate => dt_from_string->ymd, found => $found,
                itemnumber     => $found ? $item->itemnumber : undef,
            }
        )->store->get_from_storage;
        $hold->cancel( { $reason ? ( cancellation_reason => $code ) : () } );
        my $sent = $dbh->selectall_arrayref(
            q{SELECT message_transport_type, status, to_address, content FROM message_queue WHERE borrowernumber = ?},
            {}, $patron->borrowernumber
        );
        my $first = $sent->[0];
        say join "\t", 'notice', $name, scalar @$sent,
            $first ? ( $first->[0], $first->[1], ( $first->[2] ? 'yes' : 'no' ), $first->[3] ) : ( ('-') x 4 );
        $dbh->do( q{DELETE FROM message_queue WHERE borrowernumber = ?}, {}, $patron->borrowernumber );
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(borrowers biblio biblioitems biblio_metadata items reserves old_reserves
    authorised_values letter message_queue action_logs);
die $failure if $failure;
