#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha stores and predicts for fictional subscriptions
# (docs/specs/serials/subscriptions.md, item 28). It writes the fictional frequencies and
# patterns of `serials-switch-setup.sql` and the records and branch of
# `serials-subscriptions-setup.sql`, makes each subscription with Koha's own
# `C4::Serials::NewSubscription`, and then receives its expected issue 23 times with
# `ModSerialStatus`, as the receiving page does, so that Koha makes each next expected
# issue. It prints the `subscription` table as Koha stored it (before any issue arrived),
# as SQL the switch reads, and the 24 issues each subscription expected: their date and
# number. Everything runs inside one transaction that is undone at the end, so the copy
# keeps its own rows and next `id`. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl serials_subscriptions_switch.pl serials-switch-setup.sql
# serials-subscriptions-setup.sql'`.
use Modern::Perl;
use C4::Context;
use C4::Serials qw( GetNextExpected ModSerialStatus NewSubscription );

my $issues = 24;
my @setups = @ARGV or die "the setup files are required\n";

# The columns of `subscription` the switch reads, in the order the dump prints them.
my @columns = qw(
    subscriptionid biblionumber librarian branchcode location ccode serialsadditems callnumber
    notes internalnotes periodicity numberpattern locale lastvalue1 lastvalue2 lastvalue3
    innerloop1 innerloop2 innerloop3 countissuesperunit firstacquidate startdate numberlength
    weeklength monthlength enddate graceperiod irregularity skip_serialseq closed
    aqbooksellerid cost aqbudgetid letter
);

# The fictional subscriptions: NewSubscription's arguments by name. Koha's form computes
# the end date and passes it; NewSubscription computes it with GetExpirationDate when
# none is given, as for all but the last one here.
my @subscriptions = (
    {   biblionumber => 990101, periodicity => 7, numberpattern => 11, numberlength => 12,
        startdate => '2027-01-15', firstacquidate => '2027-01-15', lastvalue1 => 1,
        locale => 'en', callnumber => '050 R454', graceperiod => 5,
    },
    {   biblionumber => 990102, periodicity => 2, numberpattern => 10, weeklength => 26,
        startdate => '2027-01-04', firstacquidate => '2027-01-04', lastvalue1 => 1,
        lastvalue2 => 1, lastvalue3 => 1, irregularity => '3;7', locale => 'en',
    },
    {   biblionumber => 990103, periodicity => 4, numberpattern => 13, monthlength => 6,
        startdate => '2027-02-01', firstacquidate => '2027-02-01', lastvalue1 => 10,
        irregularity => '2;3', skip_serialseq => 1, locale => 'en',
    },
    {   biblionumber => 990104, periodicity => 3, numberpattern => 17, numberlength => 24,
        startdate => '2027-03-01', firstacquidate => '2027-03-10', lastvalue1 => 0,
        lastvalue2 => 1, locale => 'en', enddate => '2027-09-30',
    },
    {   biblionumber => 990105, periodicity => 1, numberpattern => 15, numberlength => 18,
        startdate => '2027-01-31', firstacquidate => '2027-01-31', lastvalue1 => 5,
        innerloop1 => 0, locale => 'pt-BR',
    },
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
    auser => undef, branchcode => 'FIC', status => 1, numberlength => 0, weeklength => 0,
    monthlength => 0, innerloop1 => 0, innerloop2 => 0, innerloop3 => 0, irregularity => '',
    graceperiod => 0, serialsadditems => 0, skip_serialseq => 0, manualhistory => 0,
);

my $dbh = C4::Context->dbh;
$dbh->begin_work;
eval {
    $dbh->do('DELETE FROM subscription_numberpatterns');
    $dbh->do('DELETE FROM subscription_frequencies');
    for my $setup (@setups) {
        open my $in, '<', $setup or die "$setup: $!\n";
        my $sql = join '', grep { !/^\s*--/ } <$in>;
        close $in;
        $dbh->do($_) for grep { /\S/ } split /;\s*\n/, $sql;
    }
    my @ids;
    for my $subscription (@subscriptions) {
        my %arguments = ( %defaults, %$subscription );
        push @ids, NewSubscription( map { $arguments{$_} } @order );
    }
    my ( undef, $create ) = $dbh->selectrow_array('SHOW CREATE TABLE subscription');
    # Only the columns the switch reads, without keys that name other tables.
    my %wanted = map { $_ => 1 } @columns;
    my @lines = grep { /^\s*`(\w+)`/ && $wanted{$1} } split /\n/, $create;
    s/,\s*$// for @lines;
    say 'CREATE TABLE `subscription` (', join( ',', map { s/^\s+//r } @lines ), ');';
    my $rows = $dbh->selectall_arrayref(
        'SELECT ' . join( ',', @columns ) . ' FROM subscription WHERE subscriptionid IN ('
            . join( ',', @ids ) . ') ORDER BY subscriptionid'
    );
    say 'INSERT INTO `subscription` (', join( ',', map {"`$_`"} @columns ), ') VALUES ',
        join( ',', map { '(' . join( ',', map { $dbh->quote($_) } @$_ ) . ')' } @$rows ), ';';
    for my $id (@ids) {
        my @expected;
        for my $count ( 1 .. $issues ) {
            my $issue = GetNextExpected($id);
            push @expected, "$issue->{publisheddate} $issue->{serialseq}";
            last if $count == $issues;
            ModSerialStatus( $issue->{serialid}, $issue->{serialseq}, $issue->{planneddate},
                $issue->{publisheddate}, $issue->{publisheddatetext}, 2, '' );
        }
        say "-- subscription $id issues: ", join ' | ', @expected;
    }
};
my $failure = $@;
$dbh->rollback;
# Undoing the transaction leaves the next `id` where the fictional rows took it; 1 puts
# it back after the copy's highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(subscription_frequencies subscription_numberpatterns subscription serial
        subscriptionhistory biblio action_logs);
die $failure if $failure;
