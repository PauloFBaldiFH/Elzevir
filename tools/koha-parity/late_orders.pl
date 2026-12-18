#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's late orders and their claims (docs/specs/acquisitions/late-orders.md,
# item 16). It makes fictional vendors with their contacts (`Koha::Acquisition::Bookseller`),
# baskets open, standing and closed some days before the run, and lines in every state,
# with and without an expected date of their own (`Koha::Acquisition::Order`). Then it does
# what `acqui/lateorders.pl` does: the lines `filter_by_lates` returns for some delays and
# windows, with the vendors the page offers, and claims sent with
# `SendAlerts('claimacquisition')` and recorded with `Order::claim` when the e-mail went.
# Mail never leaves the VM: `Email::Stuffer`'s `send_or_die`, which Koha's own call uses
# last, only prints the message's addresses here. Preferences are answered in this process
# (nothing is written to the copy or its cache).
#
# Days are printed as offsets from the day of the run (0 is today, -3 three days before),
# so Elzevir replays the recording on any day. Everything runs inside one transaction that
# is undone at the end, and the next ids are put back exactly where they were, so the copy
# keeps none of it. The record is two bare rows, so no search index sees it. Run it on the
# disposable oracle only:
# `koha-shell library -c 'perl late_orders.pl' > koha-late-orders-oracle.tsv`.
use Modern::Perl;
use C4::Context;
use C4::Letters;
use Email::Stuffer;
use Koha::Acquisition::Bookseller;
use Koha::Acquisition::Booksellers;
use Koha::Acquisition::Order;
use Koha::Acquisition::Orders;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
binmode STDOUT, ':encoding(UTF-8)';

# The preferences the claim reads, answered here so the copy's own stay as they are.
my %preferences = (
    AcquisitionsDefaultEmailAddress => 'compras@example.org',
    AcquisitionsDefaultReplyTo      => 'respostas@example.org',
    ClaimsBccCopy                   => 0,
    ClaimsLog                       => 0,
    IndependentBranches             => 0,
    SendAllEmailsTo                 => '',
    ReplytoDefault                  => '',
    ReturnpathDefault               => '',
);
{
    no warnings 'redefine';
    my $preference = \&C4::Context::preference;
    *C4::Context::preference = sub {
        my ( $self, $name ) = @_;
        return $preferences{$name} if defined $name && exists $preferences{$name};
        return $preference->(@_);
    };
}

# The stage being recorded, for the printed e-mail.
my $stage = '';
{
    no warnings 'redefine';
    *Email::Stuffer::send_or_die = sub {
        my ( $self, $args ) = @_;
        my $email = $self->email;
        say join "\t", 'mail', $stage, map { $email->header_str($_) // '' }
            qw(From To Cc Reply-To);
        return 1;
    };
}

# Vendors: key, name, active, delivery time in days ('' none), and contacts (name, e-mail,
# receives acquisitions claims, primary for acquisitions).
my @vendors = (
    [ 'delivers', 'Agencia Ficticia', 1, 2,
        [ [ 'Ana', 'ana@example.org', 1, 0 ], [ 'Bia', 'bia@example.org', 1, 1 ],
          [ 'Caio', 'caio@example.org', 0, 0 ], [ 'Duda', 'duda@example.org', 1, 0 ] ] ],
    [ 'no-time', 'Livraria Sem Prazo', 1, '', [ [ 'Edu', 'edu@example.org', 1, 0 ] ] ],
    [ 'inactive', 'Editora Inativa', 0, 4, [ [ '', 'inativa@example.org', 1, 1 ] ] ],
    [ 'no-contact', 'Distribuidora Sem Contato', 1, 1,
        [ [ 'Fabi', 'fabi@example.org', 0, 1 ] ] ],
);

# Baskets: key, vendor key, closed this many days before the run ('' open), standing.
my @baskets = (
    [ 'd-open',     'delivers',   '', 0 ],
    [ 'd-standing', 'delivers',   '', 1 ],
    [ 'd-c0',       'delivers',   0,  0 ],
    [ 'd-c1',       'delivers',   1,  0 ],
    [ 'd-c3',       'delivers',   3,  0 ],
    [ 'd-c5',       'delivers',   5,  0 ],
    [ 'd-c10',      'delivers',   10, 0 ],
    [ 'n-c3',       'no-time',    3,  0 ],
    [ 'n-c10',      'no-time',    10, 0 ],
    [ 'i-c5',       'inactive',   5,  0 ],
    [ 'x-c5',       'no-contact', 5,  0 ],
);

# Lines: key, basket key, status, copies ordered, copies received, own expected day as an
# offset ('' none).
my @lines = (
    [ 'open-new',          'd-open',     'new',       1, 0, '' ],
    [ 'standing-new',      'd-standing', 'new',       1, 0, '' ],
    [ 'standing-ordered',  'd-standing', 'ordered',   1, 0, '' ],
    [ 'c0-ordered',        'd-c0',       'ordered',   1, 0, '' ],
    [ 'c1-ordered',        'd-c1',       'ordered',   2, 0, '' ],
    [ 'c1-own-future',     'd-c1',       'ordered',   1, 0, 3 ],
    [ 'c3-ordered',        'd-c3',       'ordered',   1, 0, '' ],
    [ 'c3-own-past',       'd-c3',       'ordered',   1, 0, -2 ],
    [ 'c5-ordered',        'd-c5',       'ordered',   4, 0, '' ],
    [ 'c5-partial',        'd-c5',       'partial',   3, 1, '' ],
    [ 'c5-complete',       'd-c5',       'complete',  2, 2, '' ],
    [ 'c5-cancelled',      'd-c5',       'cancelled', 1, 0, '' ],
    [ 'c5-new',            'd-c5',       'new',       1, 0, '' ],
    [ 'c5-own-today',      'd-c5',       'ordered',   1, 0, 0 ],
    [ 'c10-ordered',       'd-c10',      'ordered',   1, 0, '' ],
    [ 'c10-own-far',       'd-c10',      'ordered',   1, 0, 20 ],
    [ 'c10-own-old',       'd-c10',      'ordered',   1, 0, -9 ],
    [ 'n-c3-ordered',      'n-c3',       'ordered',   1, 0, '' ],
    [ 'n-c3-partial',      'n-c3',       'partial',   2, 1, '' ],
    [ 'n-c10-ordered',     'n-c10',      'ordered',   1, 0, '' ],
    [ 'n-c10-own',         'n-c10',      'ordered',   1, 0, -1 ],
    [ 'i-c5-ordered',      'i-c5',       'ordered',   1, 0, '' ],
    [ 'x-c5-ordered',      'x-c5',       'ordered',   1, 0, '' ],
);

# Lists: name, delay, first and last day of the window as offsets ('' none).
my @lists = (
    [ 'delay-0',          0, '',  '' ],
    [ 'delay-1',          1, '',  '' ],
    [ 'delay-3',          3, '',  '' ],
    [ 'delay-5',          5, '',  '' ],
    [ 'delay-6',          6, '',  '' ],
    [ 'from-only',        0, -3,  '' ],
    [ 'to-only',          0, '',  -2 ],
    [ 'both',             0, -5,  1 ],
    [ 'future',           0, 2,   25 ],
    [ 'delay-3-and-both', 3, -10, 0 ],
);

# Claims: stage, vendor key, lines claimed, and preferences changed for it.
my @claims = (
    [ 'claim-1', 'delivers',   [qw(c5-ordered c5-partial c3-own-past)] ],
    [ 'claim-2', 'delivers',   [qw(c5-ordered c5-partial)] ],
    [ 'claim-3', 'no-contact', [qw(x-c5-ordered)] ],
    [ 'claim-4', '',           [] ],
    [ 'claim-5', 'inactive',   [qw(i-c5-ordered)],
      { AcquisitionsDefaultEmailAddress => '', AcquisitionsDefaultReplyTo => '' } ],
    [ 'claim-6', 'no-time',    [qw(n-c3-ordered)] ],
);

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(aqbudgetperiods aqbudgets aqbooksellers aqcontacts aqbasket aqorders
    aqorders_claims biblio biblioitems letter action_logs);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;

my $today = dt_from_string->truncate( to => 'day' );
my ( %vendor_id, %vendor_key, %basket_id, %line_id, %line_key );

# `$offset` days from the run, as `filter_by_lates` takes a day.
sub day {
    my ($offset) = @_;
    return $today->clone->add( days => $offset );
}

# The offset from the run of an SQL day or time (its day only), or '' when there is none.
sub offset {
    my ($value) = @_;
    return '' unless defined $value && $value ne '';
    my $day = dt_from_string( substr( $value, 0, 10 ), 'iso' )->truncate( to => 'day' );
    my $days = ( $day->epoch - $today->epoch ) / 86_400;
    # Rounded, so an hour of daylight saving between the two days does not shift it.
    return int( $days + ( $days < 0 ? -0.5 : 0.5 ) );
}

# What `lateorders.pl` shows for one list: the vendors offered, then each line with its
# days and claims.
sub listed {
    my ( $at, $name, $delay, $from, $to ) = @_;
    my @late = Koha::Acquisition::Orders->filter_by_lates(
        {
            delay => $delay,
            ( $from ne '' ? ( estimated_from => day($from) ) : () ),
            ( $to ne ''   ? ( estimated_to   => day($to) )   : () ),
        }
    )->as_list;
    my $offered = Koha::Acquisition::Booksellers->search(
        { id => { -in => [ map { $_->basket->booksellerid } @late ] } } );
    say join "\t", 'offered', $at, $name, $vendor_key{ $_->id } // 'not-fictional'
        for $offered->as_list;
    for my $order (@late) {
        my $calculated = $order->get_column('calculated_estimated_delivery_date');
        say join "\t", 'listed', $at, $name, $line_key{ $order->ordernumber } // 'not-fictional',
            offset( $order->basket->closedate ), offset($calculated),
            offset( $order->estimated_delivery_date ), $order->quantity,
            $order->quantityreceived, $order->claims_count, offset( $order->claimed_date );
    }
}

# Every claim of each fictional line, oldest first.
sub claims {
    my ($at) = @_;
    for my $line (@lines) {
        my $rows = $dbh->selectall_arrayref(
            'SELECT claimed_on FROM aqorders_claims WHERE ordernumber = ? ORDER BY id',
            undef, $line_id{ $line->[0] } );
        say join "\t", 'claims', $at, $line->[0], map { offset( $_->[0] ) } @$rows
            if @$rows;
    }
}

say '# Koha ', C4::Context->preference('Version'), ' on the oracle: tools/koha-parity/late_orders.pl';
say '# (docs/specs/acquisitions/late-orders.md, item 16). Fictional rows, inserted in a';
say '# transaction that was undone; preferences answered in the recording process only.';
say '# Days are offsets from the day of the run (today 0).';
say '# vendor: key, name, active, delivery days. contact: vendor, name, e-mail, claims, primary.';
say '# basket: key, vendor, closed days ago (empty open), standing.';
say '# line: key, basket, status, ordered, received, own expected day.';
say '# offered: stage, list, vendor. listed: stage, list, line, closed, calculated expected day,';
say '# own expected day, ordered, received, claims, last claim day.';
say '# mail: stage, From, To, Cc, Reply-To. refused|claimed: stage, vendor, lines, reason.';
say '# claims: stage, line, then the day of each claim.';
say join "\t", 'list', @$_ for @lists;

$schema->storage->txn_begin;
eval {
    $dbh->do(
        q{INSERT INTO branches (branchcode, branchname, branchemail)
          VALUES ('FIC', 'Biblioteca Ficticia', 'biblioteca@example.org')}
    );
    $dbh->do(
        q{INSERT INTO letter (module, code, branchcode, name, is_html, title, content,
              message_transport_type, lang)
          VALUES ('claimacquisition', 'FICTCLAIM', '', 'Reclamacao ficticia', 0,
              'Reclamacao ficticia', '<order><<aqorders.ordernumber>></order>', 'email',
              'default')}
    );
    $dbh->do(
        q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate,
          budget_period_active, budget_period_description, budget_period_total)
          VALUES ('2020-01-01', '2099-12-31', 1, 'Ficticio', 100000)}
    );
    my $period = $dbh->last_insert_id( undef, undef, 'aqbudgetperiods', 'budget_period_id' );
    $dbh->do(
        q{INSERT INTO aqbudgets (budget_period_id, budget_code, budget_name, budget_amount)
          VALUES (?, 'FICT', 'Fundo ficticio', 100000)}, undef, $period
    );
    my $fund = $dbh->last_insert_id( undef, undef, 'aqbudgets', 'budget_id' );
    $dbh->do(q{INSERT INTO biblio (title, datecreated) VALUES ('Livro ficticio', CURDATE())});
    my $biblio = $dbh->last_insert_id( undef, undef, 'biblio', 'biblionumber' );
    $dbh->do( q{INSERT INTO biblioitems (biblionumber) VALUES (?)}, undef, $biblio );
    say join "\t", 'today', $today->ymd;

    for my $vendor (@vendors) {
        my ( $key, $name, $active, $days, $contacts ) = @$vendor;
        my $stored = Koha::Acquisition::Bookseller->new(
            { name => $name, active => $active, deliverytime => ( $days eq '' ? undef : $days ) }
        )->store;
        $stored->contacts(
            [ map {
                    { name => $_->[0], email => $_->[1], claimacquisition => $_->[2],
                      acqprimary => $_->[3] }
            } @$contacts ]
        );
        $vendor_id{$key} = $stored->id;
        $vendor_key{ $stored->id } = $key;
        say join "\t", 'vendor', $key, $name, $active, $days;
        say join "\t", 'contact', $key, @$_ for @$contacts;
    }
    for my $basket (@baskets) {
        my ( $key, $vendor, $closed, $standing ) = @$basket;
        $dbh->do(
            q{INSERT INTO aqbasket (basketname, booksellerid, is_standing, creationdate,
              closedate) VALUES (?, ?, ?, ?, ?)},
            undef, "Cesta $key", $vendor_id{$vendor}, $standing, day(-30)->ymd,
            ( $closed eq '' ? undef : day( -$closed )->ymd )
        );
        $basket_id{$key} = $dbh->last_insert_id( undef, undef, 'aqbasket', 'basketno' );
        say join "\t", 'basket', $key, $vendor, $closed, $standing;
    }
    for my $line (@lines) {
        my ( $key, $basket, $status, $quantity, $received, $own ) = @$line;
        my $order = Koha::Acquisition::Order->new(
            {
                basketno                => $basket_id{$basket},
                biblionumber            => $biblio,
                budget_id               => $fund,
                quantity                => $quantity,
                quantityreceived        => $received,
                rrp                     => '20.00',
                ecost                   => '20.00',
                unitprice               => '20.00',
                orderstatus             => $status,
                estimated_delivery_date => ( $own eq '' ? undef : day($own)->ymd ),
                ( $received ? ( datereceived => day(-1)->ymd ) : () ),
                ( $status eq 'cancelled' ? ( datecancellationprinted => day(-1)->ymd ) : () ),
            }
        )->store;
        $line_id{$key} = $order->ordernumber;
        $line_key{ $order->ordernumber } = $key;
        say join "\t", 'line', $key, $basket, $status, $quantity, $received, $own;
    }

    # The claim needs a staff member's library; set only now so the lines name no creator.
    C4::Context->set_userenv( 0, 'claims', 'FICT-S1', 'Reclamacao', 'Ficticia', 'FIC',
        'Biblioteca Ficticia', 1, '' );
    listed( 'before', @$_ ) for @lists;

    for my $claim (@claims) {
        my ( $at, $vendor, $keys, $changed ) = @$claim;
        local @preferences{ keys %{ $changed // {} } } = values %{ $changed // {} };
        $stage = $at;
        my @numbers = map { $line_id{$_} } @$keys;
        my $sent    = C4::Letters::SendAlerts( 'claimacquisition', \@numbers, 'FICTCLAIM' );
        if ( ref $sent && exists $sent->{error} ) {
            say join "\t", 'refused', $at, $vendor, join( ' ', @$keys ), $sent->{error};
        } else {
            Koha::Acquisition::Orders->find($_)->claim() for @numbers;
            say join "\t", 'claimed', $at, $vendor, join ' ', @$keys;
        }
    }
    claims('after');
    listed( 'after', @{ $lists[0] } );
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; each
# goes back to what it was.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
