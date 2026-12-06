#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with the fictional frequencies and patterns of
# `serials-switch-setup.sql` (docs/specs/serials/frequencies-and-patterns.md, items 21 to
# 25): the order of `GetSubscriptionFrequencies` and `GetSubscriptionNumberpatterns`, as
# the subscription form lists them, and the first issue numbers of each pattern, `GetSeq`
# for the first and `GetNextSeq` for each next one, as a subscription that starts every
# counter at its reset value (`setto`, an empty one read as 0) predicts them. Issues are
# published monthly from 2027-01-15. Everything runs inside one transaction that is
# undone at the end, so the copy keeps its own rows and next `id`. Run it on the
# disposable oracle only, with
# `koha-shell library -c 'perl serials_switch.pl serials-switch-setup.sql'`.
use Modern::Perl;
use DateTime;
use C4::Context;
use C4::Serials qw( GetNextSeq GetSeq );
use C4::Serials::Frequency qw( GetSubscriptionFrequencies );
use C4::Serials::Numberpattern qw( GetSubscriptionNumberpatterns );

my $issues = 50;
my $setup  = shift or die "the setup file is required\n";
open my $in, '<', $setup or die "$setup: $!\n";
my $sql = join '', grep { !/^\s*--/ } <$in>;
close $in;

my $dbh = C4::Context->dbh;
$dbh->begin_work;
eval {
    $dbh->do('DELETE FROM subscription_numberpatterns');
    $dbh->do('DELETE FROM subscription_frequencies');
    $dbh->do($_) for grep { /\S/ } split /;\s*\n/, $sql;

    say 'frequencies order: ', join ',', map { $_->{id} } GetSubscriptionFrequencies();
    my @patterns = GetSubscriptionNumberpatterns();
    say 'patterns order: ', join ',', map { $_->{id} } @patterns;

    my @dates = map { DateTime->new( year => 2027, month => 1, day => 15 )->add( months => $_ ) }
        0 .. $issues - 1;
    for my $pattern (@patterns) {
        my %subscription = (
            locale         => 'en',
            firstacquidate => $dates[0]->ymd,
            map { ( "lastvalue$_" => $pattern->{"setto$_"} // 0, "innerloop$_" => 0 ) } 1 .. 3,
        );
        my @numbers = ( GetSeq( \%subscription, $pattern ) );
        for my $date ( @dates[ 1 .. $#dates ] ) {
            my ( $number, @state ) =
                GetNextSeq( \%subscription, $pattern, undef, undef, $date->ymd );
            @subscription{qw(lastvalue1 lastvalue2 lastvalue3 innerloop1 innerloop2 innerloop3)} =
                @state;
            push @numbers, $number;
        }
        say "pattern $pattern->{id} issues: ", join ' | ', @numbers;
    }
};
my $failure = $@;
$dbh->rollback;
# Undoing the transaction leaves the next `id` where the fictional rows took it; 1 puts
# it back after the copy's highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(subscription_frequencies subscription_numberpatterns);
die $failure if $failure;
