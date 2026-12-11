#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which issues Koha's daily job `misc/cronjobs/serialsUpdate.pl -c` marks late,
# and the next issues it makes (docs/specs/serials/late-issues.md, item 9). It writes the
# fictional frequencies and patterns of `serials-switch-setup.sql`, a fictional branch and
# records, and one subscription per scenario with Koha's own
# `C4::Serials::NewSubscription`, dated from the copy's today. It prints the expected
# issue of each, runs the job's own file with `-c` in the same process, and prints every
# issue of each fictional subscription afterwards, with its missing list. Everything runs
# inside one transaction that is undone at the end, and the next ids are put back exactly
# where they were, so the copy keeps none of it. The job also reads the copy's own
# subscriptions, but only the fictional ones are printed. Run it on the disposable oracle
# only, with `koha-shell library -c 'perl serials_late.pl serials-switch-setup.sql
# /usr/share/koha/bin/cronjobs/serialsUpdate.pl' > koha-late-issues-oracle.tsv`.
use Modern::Perl;
use C4::Context;
use C4::Serials qw( NewSubscription );
use Koha::Database;
binmode STDOUT, ':encoding(UTF-8)';

my ( $setup, $job ) = @ARGV;
die "the setup file and serialsUpdate.pl are required\n" unless $setup && $job;

my $monthly   = 7;    # 'Monthly' in serials-switch-setup.sql
my $irregular = 5;    # 'Irregular'
my $number    = 11;   # 'No. {X}'

# name, frequency, days before today of the first issue, grace days, and what is changed
# after NewSubscription: the subscription closed, its end date (days before today), the
# issue without a published date, a note, a "published on" text, and a missing list.
my @scenarios = (
    { name => 'last-day-of-grace', frequency => $monthly, first => 5, grace => 5,
      note => 'Nota ficticia', text => 'Primavera ficticia', missing => 'No. 1; No. 7' },
    { name => 'one-day-past-grace', frequency => $monthly,   first => 6,  grace => 5 },
    { name => 'within-grace',       frequency => $monthly,   first => 4,  grace => 5 },
    { name => 'irregular',          frequency => $irregular, first => 30, grace => 0 },
    { name => 'closed',      frequency => $monthly, first => 30, grace => 0, closed => 1 },
    { name => 'unpublished', frequency => $monthly, first => 30, grace => 0, unpublished => 1 },
    { name => 'ended',       frequency => $monthly, first => 40, grace => 0, ended => 10 },
    { name => 'next-also-late', frequency => $monthly, first => 70, grace => 0 },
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
    numberpattern => $number, locale => 'en',
);

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(subscription_frequencies subscription_numberpatterns subscription serial
    biblio action_logs);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;

# One line per issue of a fictional subscription, in the order Koha made them.
sub issues {
    my ( $stage, $name, $id ) = @_;
    my $rows = $dbh->selectall_arrayref(
        'SELECT serialseq, status, planneddate, publisheddate, publisheddatetext, notes
         FROM serial WHERE subscriptionid = ? ORDER BY serialid', undef, $id
    );
    say join "\t", $stage, $name, map { $_ // '' } @$_ for @$rows;
    my ($missing) = $dbh->selectrow_array(
        'SELECT missinglist FROM subscriptionhistory WHERE subscriptionid = ?', undef, $id );
    say join "\t", "$stage-missing", $name, $missing // '';
}

$schema->storage->txn_begin;
eval {
    $dbh->do('DELETE FROM subscription_numberpatterns');
    $dbh->do('DELETE FROM subscription_frequencies');
    open my $in, '<', $setup or die "$setup: $!\n";
    my $sql = join '', grep { !/^\s*--/ } <$in>;
    close $in;
    $dbh->do($_) for grep {/\S/} split /;\s*\n/, $sql;
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FIC', 'Biblioteca Ficticia')});
    my ($today) = $dbh->selectrow_array('SELECT CURDATE()');
    say join "\t", 'today', $today;
    say join "\t", 'preserve-notes', C4::Context->preference('PreserveSerialNotes') // '';
    my $day = sub {
        my ($before) = @_;
        my ($date) = $dbh->selectrow_array( 'SELECT CURDATE() - INTERVAL ? DAY', undef, $before );
        return $date;
    };
    my %ids;
    my $biblionumber = 990200;
    for my $scenario (@scenarios) {
        $biblionumber++;
        $dbh->do(
            q{INSERT INTO biblio (biblionumber, frameworkcode, title, serial, datecreated)
              VALUES (?, '', ?, 1, CURDATE())}, undef, $biblionumber,
            "Periodico ficticio $scenario->{name}"
        );
        my $first = $day->( $scenario->{first} );
        my %arguments = (
            %defaults,
            biblionumber   => $biblionumber,
            periodicity    => $scenario->{frequency},
            startdate      => $first,
            firstacquidate => $first,
            graceperiod    => $scenario->{grace},
            ( $scenario->{ended} ? ( enddate => $day->( $scenario->{ended} ) ) : () ),
        );
        my $id = NewSubscription( map { $arguments{$_} } @order );
        $ids{ $scenario->{name} } = $id;
        $dbh->do( 'UPDATE subscription SET closed = 1 WHERE subscriptionid = ?', undef, $id )
            if $scenario->{closed};
        $dbh->do( 'UPDATE serial SET publisheddate = NULL WHERE subscriptionid = ?', undef, $id )
            if $scenario->{unpublished};
        $dbh->do( 'UPDATE serial SET notes = ?, publisheddatetext = ? WHERE subscriptionid = ?',
            undef, $scenario->{note}, $scenario->{text}, $id )
            if $scenario->{note};
        $dbh->do( 'UPDATE subscriptionhistory SET missinglist = ? WHERE subscriptionid = ?',
            undef, $scenario->{missing}, $id )
            if $scenario->{missing};
        my ( $closed, $enddate ) = $dbh->selectrow_array(
            'SELECT closed, enddate FROM subscription WHERE subscriptionid = ?', undef, $id );
        say join "\t", 'subscription', $scenario->{name},
            $scenario->{frequency} == $monthly ? 'monthly' : 'irregular', $first,
            $scenario->{grace}, $closed, $enddate // '';
        issues( 'before', $scenario->{name}, $id );
    }
    {
        # The job's own file, as cron runs it, in this process and transaction.
        local @ARGV = ('-c');
        do $job;
        die "serialsUpdate.pl: $@" if $@;
    }
    issues( 'after', $_->{name}, $ids{ $_->{name} } ) for @scenarios;
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;
