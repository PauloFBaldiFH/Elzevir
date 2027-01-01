#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's SIP2 server does with the patron's password (`AD`) when it is wrong many
# times in a row (docs/specs/circulation/sip2.md, item 21b), in
# `crates/elzevir/tests/data/koha-sip2-patron-passwords-oracle.tsv`.
#
# Each message goes through `C4::SIP::Sip::MsgType` and its handler, as in `sip_choices.pl`,
# the preference is given to this process only, and the fictional rows are inserted in one
# transaction that is undone at the end. Each case has a patron of its own and its steps:
#
#   23|63|25 wrong|right|none|empty|zero   the message, with that in `AD` (`none`: no `AD`)
#   opac wrong|right                       a sign-in on the OPAC (`C4::Auth::checkpw`)
#   staff lock                             the lock the staff places on the account
#
# The script prints one tab-separated line per step: the case, `FailedLoginAttempts`, the
# step, the answer, and the wrong passwords Koha has counted with whether the account is
# locked. No patron data. Run it on the disposable oracle only, feeding it to
# `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Auth qw( checkpw );
use C4::Context;
use C4::SIP::ILS;
use C4::SIP::Sip;
use C4::SIP::Sip::MsgType;
use Koha::Database;
use Koha::Patrons;

my $here   = 'FICTRA';
my $right  = 'Certa-fict-1';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;

{
    no warnings qw( redefine once );
    *Koha::BackgroundJob::enqueue = sub { return };
}

my $now      = '20261126    143005';
my %password = ( wrong => 'AD0000|', right => "AD$right|", none => '', empty => 'AD|', zero => 'AD0|' );
my %message  = (
    23 => sub { "23001${now}AO$here|AA$_[0]|AC|$_[1]" },
    63 => sub { "63001$now          AO$here|AA$_[0]|AC|$_[1]" },
    25 => sub { "25${now}AO$here|AA$_[0]|AC|$_[1]" },
);

my @cases = (
    ( map { [ "status_$_->[0]", $_->[1], ( '23 wrong' ) x 4, '23 right', '23 wrong' ] }
            [ unset => '' ], [ zero => 0 ], [ three => 3 ] ),
    [ 'information', 3, ( '63 wrong' ) x 4, '63 right', '63 none' ],
    [ 'enable',      3, ( '25 wrong' ) x 4, '25 right', '25 none' ],
    [ 'reset',       3, ( '23 wrong' ) x 2, '23 right', ( '23 wrong' ) x 2, '23 right' ],
    [ 'not_looked',  3, '23 none', '23 empty', '23 zero', '63 none', '63 empty', '63 zero', '23 right' ],
    [ 'mixed',       3, '23 wrong', '63 wrong', '25 wrong', '23 right', '63 right' ],
    [ 'to_opac',     3, ( '23 wrong' ) x 3, 'opac right', '23 right' ],
    [ 'from_opac',   3, ( 'opac wrong' ) x 3, '23 right', '63 right', 'opac right' ],
    [ 'staff_lock',  '', 'staff lock', '23 right', '63 right', '23 none' ],
);

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/sip_patron_passwords.pl';
say "# case\tFailedLoginAttempts\tstep\tanswer\tcounted";

C4::Context->interface('sip');

sub answer {
    my ($message) = @_;
    my $server = {
        ils     => C4::SIP::ILS->new( { id => $here, policy => {} } ),
        account => { terminator => 'CR', institution => $here }, config => {}, policy => {},
    };
    $C4::SIP::Sip::protocol_version = 2;
    my $written = '';
    my $lived   = eval {
        local *STDOUT;
        open STDOUT, '>', \$written or die $!;
        my $read = C4::SIP::Sip::MsgType->new( $message, 0 );
        $read ? $read->{handler}->( $read, $server ) : ( $written = 'NOT READ' );
        1;
    };
    $written = 'DIED ' . ( ref $@ || $@ =~ s/ at .*//sr ) unless $lived;
    $written =~ s/\r\z//;
    $written =~ s/\d{8} {4}\d{6}/NOW/;
    return $written;
}

# The next id of each table that gets fictional rows, put back at the end.
my $next_id = q{SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?};
my %next    = map { $_ => $dbh->selectrow_array( $next_id, {}, $_ ) } qw( borrowers action_logs message_queue );

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname, pickup_location) VALUES (?, 'Biblioteca Ficticia', 1)}, {}, $here );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $here
    );
    my %always = (
        noissuescharge => 5, maxoutstanding => 5, dateformat => 'metric', BorrowersLog => 0, AuthFailureLog => 0,
        AuthSuccessLog => 0, TrackLastPatronActivityTriggers => '', SIP2AddOpacMessagesToScreenMessage => 0,
        NoIssuesChargeGuarantees => '', NoIssuesChargeGuarantorsWithGuarantees => '', NotifyPasswordChange => 0,
        EnhancedMessagingPreferences => 0, NotifyBorrowerDeparture => 0,
    );
    my $number = 0;
    for my $case (@cases) {
        my ( $name, $limit, @steps ) = @$case;
        delete $ENV{$_} for grep { /^OVERRIDE_SYSPREF_/ } keys %ENV;
        $ENV{"OVERRIDE_SYSPREF_$_"} = $always{$_} for keys %always;
        $ENV{OVERRIDE_SYSPREF_FailedLoginAttempts} = $limit;
        my $card   = $here . ++$number;
        my $patron = Koha::Patron->new(
            {
                categorycode => $here, branchcode => $here, surname => 'Ficticia', firstname => 'Ana',
                cardnumber   => $card, userid => "fict$number", dateexpiry => '2099-12-31',
            }
        )->store;
        $patron->set_password( { password => $right, skip_validation => 1 } );
        for my $step (@steps) {
            my ( $what, $how ) = split / /, $step;
            my $said;
            if ( $what eq 'opac' ) {
                C4::Context->interface('opac');
                my ($in) = checkpw( $patron->userid, $how eq 'right' ? $right : '0000', undef, undef, 1 );
                $said = $in ? 'in' : 'refused';
                C4::Context->interface('sip');
            } elsif ( $what eq 'staff' ) {
                $patron->discard_changes;
                $patron->lock;
                $said = 'locked';
            } else {
                $said = answer( $message{$what}->( $card, $password{$how} ) );
            }
            $patron = Koha::Patrons->find( $patron->borrowernumber );
            say join "\t", $name, $limit eq '' ? '-' : $limit, $step, $said,
                ( $patron->login_attempts // 0 ) . ( $patron->account_locked ? ' locked' : ' open' );
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for keys %next;
die $failure if $failure;
