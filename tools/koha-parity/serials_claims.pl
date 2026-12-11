#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's claims of late and missing serial issues (docs/specs/serials/late-issues.md,
# item 23). It writes the fictional frequencies and patterns of `serials-switch-setup.sql`,
# a fictional branch, a fictional claim letter, fictional vendors and contacts with
# `Koha::Acquisition::Bookseller`, and one subscription per scenario with
# `C4::Serials::NewSubscription`, dated from the copy's today, whose first issue
# `ModSerialStatus` moves to the scenario's state. Then it does what `serials/claims.pl`
# does: the vendors offered with their counts (`GetSuppliersWithLateIssues`,
# `GetLateOrMissingIssues`), and claims sent with `SendAlerts('claimissues')` and recorded
# with `updateClaim` when the e-mail went. Mail never leaves the VM: `Email::Stuffer`'s
# `send_or_die`, which Koha's own calls last, only prints the message's addresses here.
# Preferences are answered in this process (nothing is written to the copy or its cache).
# Everything runs inside one transaction that is undone at the end, and the next ids are put
# back exactly where they were, so the copy keeps none of it. Run it on the disposable
# oracle only, with `koha-shell library -c 'perl serials_claims.pl serials-switch-setup.sql'
# > koha-serial-claims-oracle.tsv`.
use Modern::Perl;
use C4::Context;
use C4::Letters;
use C4::Serials qw( NewSubscription ModSerialStatus GetSuppliersWithLateIssues
    GetLateOrMissingIssues updateClaim );
use Email::Stuffer;
use Koha::Acquisition::Bookseller;
use Koha::Database;
binmode STDOUT, ':encoding(UTF-8)';

my ($setup) = @ARGV;
die "the setup file is required\n" unless $setup;

my $monthly = 7;     # 'Monthly' in serials-switch-setup.sql
my $number  = 11;    # 'No. {X}'

# The preferences the claim reads, answered here so the copy's own stay as they are.
my %preferences = (
    SerialsDefaultEmailAddress => 'periodicos@example.org',
    SerialsDefaultReplyTo      => 'respostas@example.org',
    PreserveSerialNotes        => 1,
    ClaimsBccCopy              => 0,
    ClaimsLog                  => 0,
    SendAllEmailsTo            => '',
    ReplytoDefault             => '',
    ReturnpathDefault          => '',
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
            qw(From To Cc Reply-To Subject);
        say join "\t", 'mail-recipients', $stage, join ' ', @{ $args->{to} // [] };
        return 1;
    };
}

# Vendors: key, name, active, and contacts (name, e-mail, receives claims, serials primary).
my @vendors = (
    [ 'agency', 'Agencia Ficticia', 1,
        [ [ 'Ana', 'ana@example.org', 1, 0 ], [ 'Bia', 'bia@example.org', 1, 1 ],
          [ 'Caio', 'caio@example.org', 0, 0 ], [ 'Duda', 'duda@example.org', 1, 0 ] ] ],
    [ 'bookshop', 'Livraria Imaginaria', 0, [ [ '', 'livraria@example.org', 1, 0 ] ] ],
    [ 'no-contact', 'Distribuidora Sem Contato', 1, [ [ 'Edu', 'edu@example.org', 0, 1 ] ] ],
    [ 'closed-only', 'Editora Fechada', 1, [ [ 'Fabi', 'fabi@example.org', 1, 0 ] ] ],
    [ 'on-time', 'Editora Em Dia', 1, [ [ 'Gil', 'gil@example.org', 1, 0 ] ] ],
);

# Subscriptions: name, vendor key, days from today of the first issue, the state Koha's
# ModSerialStatus gives it (1 leaves it expected), closed, ISSN and note.
my @scenarios = (
    [ '01-expected-yesterday', 'agency', -1, 1, 0, '1234-5679', 'Nota ficticia' ],
    [ '02-expected-today',    'agency', 0,  1, 0 ],
    [ '03-expected-tomorrow', 'agency', 1,  1, 0 ],
    [ '04-late',              'agency', -5, 3, 0 ],
    [ '05-claimed',           'agency', -5, 7, 0 ],
    [ '06-missing',           'agency', -5, 4, 0 ],
    [ '07-missing-never-received', 'agency', -5, 41, 0 ],
    [ '08-missing-sold-out',  'agency', -5, 42, 0 ],
    [ '09-missing-damaged',   'agency', -5, 43, 0 ],
    [ '10-missing-lost',      'agency', -5, 44, 0 ],
    [ '11-arrived',           'agency', -5, 2, 0 ],
    [ '12-not-issued',        'agency', -5, 5, 0 ],
    [ '13-closed-late',       'agency', -5, 3, 1 ],
    [ '14-inactive-vendor',   'bookshop', -5, 3, 0 ],
    [ '15-no-claims-contact', 'no-contact', -5, 3, 0 ],
    [ '16-closed-only',       'closed-only', -5, 3, 1 ],
    [ '17-arrived-only',      'on-time', -5, 2, 0 ],
);

# Claims: stage, vendor key, scenarios whose first issue is claimed, and preferences.
my @claims = (
    [ 'claim-1', 'agency',
      [qw(01-expected-yesterday 02-expected-today 04-late 05-claimed 06-missing 07-missing-never-received)] ],
    [ 'claim-2', 'agency',
      [qw(01-expected-yesterday 02-expected-today 04-late 05-claimed 06-missing 07-missing-never-received)] ],
    [ 'claim-3', 'bookshop', [qw(14-inactive-vendor)],
      { SerialsDefaultEmailAddress => '', SerialsDefaultReplyTo => '' } ],
    [ 'claim-4', 'no-contact', [qw(15-no-claims-contact)] ],
);

my @order = qw(
    auser branchcode aqbooksellerid cost aqbudgetid biblionumber startdate periodicity
    numberlength weeklength monthlength lastvalue1 innerloop1 lastvalue2 innerloop2 lastvalue3
    innerloop3 status notes letter firstacquidate irregularity numberpattern locale callnumber
    manualhistory internalnotes serialsadditems staffdisplaycount opacdisplaycount graceperiod
    location enddate skip_serialseq itemtype previousitemtype mana_id ccode
    published_on_template preselect_issues_in_collections_table
);
my %defaults = (
    auser => undef, branchcode => 'FIC', status => 1, numberlength => 24, weeklength => 0,
    monthlength => 0, lastvalue1 => 1, innerloop1 => 0, innerloop2 => 0, innerloop3 => 0,
    irregularity => '', serialsadditems => 0, skip_serialseq => 0, manualhistory => 0,
    numberpattern => $number, locale => 'en', graceperiod => 0, periodicity => $monthly,
);

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(subscription_frequencies subscription_numberpatterns subscription serial
    biblio biblioitems aqbooksellers aqcontacts letter action_logs);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;

my ( %vendor_id, %subscription_id, %first_issue, %scenario_of_subscription );

# Every issue of each fictional subscription, in the order Koha made them, and its
# missing list.
sub issues {
    my ($at) = @_;
    for my $scenario (@scenarios) {
        my $name = $scenario->[0];
        my $id   = $subscription_id{$name};
        my $rows = $dbh->selectall_arrayref(
            'SELECT serialseq, status, planneddate, publisheddate, claims_count, claimdate, notes
             FROM serial WHERE subscriptionid = ? ORDER BY serialid', undef, $id
        );
        say join "\t", 'issue', $at, $name, map { $_ // '' } @$_ for @$rows;
        my ($missing) = $dbh->selectrow_array(
            'SELECT missinglist FROM subscriptionhistory WHERE subscriptionid = ?', undef, $id );
        say join "\t", 'missing', $at, $name, $missing // '';
    }
}

# What claims.pl shows: the vendors with their counts, then each vendor's issues in
# Koha's order.
sub offered {
    my ($at) = @_;
    for my $vendor ( @{ GetSuppliersWithLateIssues() } ) {
        my @issues = GetLateOrMissingIssues( $vendor->{id} );
        say join "\t", 'offered', $at, $vendor->{name}, scalar @issues;
    }
    for my $vendor (@vendors) {
        for my $line ( GetLateOrMissingIssues( $vendor_id{ $vendor->[0] } ) ) {
            say join "\t", 'listed', $at, $vendor->[0],
                $scenario_of_subscription{ $line->{subscriptionid} } // 'not-fictional',
                map { $line->{$_} // '' }
                qw(title issn branchcode serialseq status planneddate publisheddate claims_count
                    claimdate notes);
        }
    }
}

$schema->storage->txn_begin;
eval {
    $dbh->do('DELETE FROM subscription_numberpatterns');
    $dbh->do('DELETE FROM subscription_frequencies');
    open my $in, '<', $setup or die "$setup: $!\n";
    my $sql = join '', grep { !/^\s*--/ } <$in>;
    close $in;
    $dbh->do($_) for grep {/\S/} split /;\s*\n/, $sql;
    $dbh->do(
        q{INSERT INTO branches (branchcode, branchname, branchemail)
          VALUES ('FIC', 'Biblioteca Ficticia', 'biblioteca@example.org')}
    );
    $dbh->do(
        q{INSERT INTO letter (module, code, branchcode, name, is_html, title, content,
              message_transport_type, lang)
          VALUES ('claimissues', 'FICTCLAIM', '', 'Reclamacao ficticia', 0,
              'Reclamacao ficticia', '<order><<serial.serialseq>></order>', 'email', 'default')}
    );
    C4::Context->set_userenv( 0, 'claims', 'FICT-S1', 'Reclamacao', 'Ficticia', 'FIC',
        'Biblioteca Ficticia', 1, '' );
    my ($today) = $dbh->selectrow_array('SELECT CURDATE()');
    say join "\t", 'today', $today;

    for my $vendor (@vendors) {
        my ( $key, $name, $active, $contacts ) = @$vendor;
        my $stored = Koha::Acquisition::Bookseller->new( { name => $name, active => $active } )
            ->store;
        $stored->contacts(
            [ map {
                    { name => $_->[0], email => $_->[1], claimissues => $_->[2],
                      serialsprimary => $_->[3] }
            } @$contacts ]
        );
        $vendor_id{$key} = $stored->id;
        say join "\t", 'vendor', $key, $name, $active;
        say join "\t", 'contact', $key, @$_ for @$contacts;
    }

    my $biblionumber = 990300;
    for my $scenario (@scenarios) {
        my ( $name, $vendor, $first, $state, $closed, $issn, $note ) = @$scenario;
        $biblionumber++;
        my $title = "Revista ficticia $name";
        $dbh->do(
            q{INSERT INTO biblio (biblionumber, frameworkcode, title, serial, datecreated)
              VALUES (?, '', ?, 1, CURDATE())}, undef, $biblionumber, $title
        );
        $dbh->do( 'INSERT INTO biblioitems (biblionumber, issn) VALUES (?, ?)',
            undef, $biblionumber, $issn );
        my ($date) = $dbh->selectrow_array( 'SELECT CURDATE() + INTERVAL ? DAY', undef, $first );
        my %arguments = (
            %defaults,
            aqbooksellerid => $vendor_id{$vendor},
            biblionumber   => $biblionumber,
            startdate      => $date,
            firstacquidate => $date,
        );
        my $id = NewSubscription( map { $arguments{$_} } @order );
        $subscription_id{$name}          = $id;
        $scenario_of_subscription{$id} = $name;
        my ( $serialid, $serialseq, $planned, $published ) = $dbh->selectrow_array(
            'SELECT serialid, serialseq, planneddate, publisheddate FROM serial
             WHERE subscriptionid = ?', undef, $id
        );
        $first_issue{$name} = $serialid;
        ModSerialStatus( $serialid, $serialseq, $planned, $published, '', $state, $note // '' )
            if $state != 1 || defined $note;
        $dbh->do( 'UPDATE subscription SET closed = 1 WHERE subscriptionid = ?', undef, $id )
            if $closed;
        say join "\t", 'subscription', $name, $vendor, $title, $issn // '', $date, $state,
            $closed, $note // '';
    }
    issues('before');
    offered('before');

    for my $claim (@claims) {
        my ( $at, $vendor, $names, $changed ) = @$claim;
        local @preferences{ keys %{ $changed // {} } } = values %{ $changed // {} };
        $stage = $at;
        my @serials = map { $first_issue{$_} } @$names;
        my $sent = C4::Letters::SendAlerts( 'claimissues', \@serials, 'FICTCLAIM' );
        if ( ref $sent && exists $sent->{error} ) {
            say join "\t", 'refused', $at, $vendor, join( ' ', @$names ), $sent->{error};
        } else {
            updateClaim( \@serials );
            say join "\t", 'claimed', $at, $vendor, join ' ', @$names;
        }
        issues($at);
    }
    offered('after');
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
