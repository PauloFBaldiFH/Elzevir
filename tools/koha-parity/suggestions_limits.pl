#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records which purchase suggestions Koha's OPAC form accepts and refuses
# (docs/specs/acquisitions/suggestions.md, item 30, part c3c2): a fictional reader signs
# in to the OPAC over HTTP and posts the form (`opac-suggestions.pl`, op `cud-add_confirm`,
# as "Suggest anyway" does), with Koha's limits (`MaxTotalSuggestions`,
# `NumberOfSuggestionDays`, `MaxOpenSuggestions`) and the reader's earlier suggestions set
# by each scenario. The form answers in English (`KohaOpacLanguage=en`); the script reads
# which message it gave and checks the row it added or did not add. It prints one line per
# scenario, tab-separated: name, MaxTotalSuggestions, NumberOfSuggestionDays,
# MaxOpenSuggestions, the earlier suggestions (`days back,STATUS,title,author,whose`,
# separated by `;`), the form (`title|author|note`) and Koha's answer.
#
# The OPAC writes for real, so the copy is backed up first and restored afterwards, in
# three steps run under `koha-shell library -c 'perl suggestions_limits.pl STEP'` on the
# disposable oracle only:
#   backup   dumps the whole database to /tmp and keeps each table's checksum and next id;
#   run      adds the fictional branch, category and readers and records the scenarios;
#   restore  puts the three preferences back, reloads from the dump every table whose
#            checksum or next id changed, and checks that every table matches again.
#            Sessions are reloaded too, though visitors may open new ones meanwhile.
# The reader's password is made at random and never printed. Database credentials come
# from Koha's configuration and go to the clients through a file only this user can read.
use Modern::Perl;
use utf8;
use C4::Context;
use Encode qw( encode );
use Koha::DateUtils qw( dt_from_string );
use Koha::Patrons;
use HTTP::Cookies;
use LWP::UserAgent;

binmode STDOUT, ':encoding(UTF-8)';
my $step    = shift // '';
my $dump    = '/tmp/suggestions-limits-backup.sql';
my $state   = '/tmp/suggestions-limits-state.tsv';
my $opac    = 'http://127.0.0.1/cgi-bin/koha';
my @prefs   = qw(MaxTotalSuggestions NumberOfSuggestionDays MaxOpenSuggestions);
my $reader  = 990001;
my $other   = 990002;
my $dbh     = C4::Context->dbh;
my $db_name = C4::Context->config('database');
# Tables other visitors of the copy write to while the steps run (each visit to the OPAC
# may open a session): they are always reloaded from the dump, and rows added after that
# are not counted as a difference.
my %LIVE = ( sessions => 1 );

# Name, (MaxTotalSuggestions, NumberOfSuggestionDays, MaxOpenSuggestions), earlier
# suggestions [days back, STATUS, title, author, whose], form [title, author, note].
my @scenarios = (
    [ 'period: two today', [ 2, 1, '' ],
        [ [ 0, 'ASKED', 'Um' ], [ 0, 'ACCEPTED', 'Dois' ] ], ['Três'] ],
    [ 'period: two yesterday', [ 2, 1, '' ],
        [ [ 1, 'ASKED', 'Um' ], [ 1, 'ASKED', 'Dois' ] ], ['Três'] ],
    [ 'period: last day of three', [ 2, 3, '' ],
        [ [ 2, 'ASKED', 'Um' ], [ 3, 'ASKED', 'Dois' ] ], ['Três'] ],
    [ 'period: both inside three', [ 2, 3, '' ],
        [ [ 2, 'REJECTED', 'Um' ], [ 1, 'ASKED', 'Dois' ] ], ['Três'] ],
    [ 'period: another reader', [ 1, 1, '' ],
        [ [ 0, 'ASKED', 'Um', undef, 'other' ] ], ['Dois'] ],
    [ 'open: one pending', [ '', '', 1 ],
        [ [ 5, 'ASKED', 'Um' ], [ 5, 'ACCEPTED', 'Dois' ] ], ['Três'] ],
    [ 'open: checked is not pending', [ '', '', 1 ],
        [ [ 5, 'CHECKED', 'Um' ], [ 5, 'ACCEPTED', 'Dois' ] ], ['Três'] ],
    [ 'open: below the limit', [ '', '', 2 ], [ [ 5, 'ASKED', 'Um' ] ], ['Dois'] ],
    [ 'both: the period first', [ 1, 1, 1 ], [ [ 0, 'ASKED', 'Um' ] ], ['Dois'] ],
    [ 'none: no limits', [ '', '', '' ],
        [ map { [ 0, 'ASKED', "Livro $_" ] } 1 .. 5 ], ['Outro'] ],
    [ 'same: title and author', [ '', '', '' ],
        [ [ 10, 'REJECTED', 'Rios do interior', 'Clara Mendes' ] ],
        [ 'Rios do interior', 'Clara Mendes' ] ],
    [ 'same: title only', [ '', '', '' ],
        [ [ 10, 'REJECTED', 'Rios do interior', 'Clara Mendes' ] ], ['Rios do interior'] ],
    [ 'same: another author', [ '', '', '' ],
        [ [ 10, 'REJECTED', 'Rios do interior', 'Clara Mendes' ] ],
        [ 'Rios do interior', 'Bruno Lima' ] ],
    [ 'same: with a note', [ '', '', '' ],
        [ [ 10, 'ASKED', 'Rios do interior', 'Clara Mendes' ] ],
        [ 'Rios do interior', 'Clara Mendes', 'Para o clube' ] ],
    [ 'same: other case', [ '', '', '' ],
        [ [ 10, 'ASKED', 'Rios do interior', 'Clara Mendes' ] ],
        [ 'RIOS DO INTERIOR', 'clara mendes' ] ],
    [ 'same: accented title', [ '', '', '' ],
        [ [ 10, 'ASKED', 'Águas do planalto', 'Clara Mendes' ] ],
        [ 'Águas do planalto', 'Clara Mendes' ] ],
    [ 'same: accent left out', [ '', '', '' ],
        [ [ 10, 'ASKED', 'Rios do interior', 'Clara Mendes' ] ],
        [ 'Rios do ínterior', 'Clara Mendes' ] ],
    [ 'same: another reader', [ '', '', '' ],
        [ [ 10, 'ASKED', 'Rios do interior', 'Clara Mendes', 'other' ] ],
        [ 'Rios do interior', 'Clara Mendes' ] ],
);

my %steps = ( backup => \&backup, run => \&run, restore => \&restore );
my $code  = $steps{$step} or die "usage: suggestions_limits.pl backup|run|restore\n";
$code->();

# A client options file with Koha's credentials, readable by this user only.
sub client_options {
    my $file = "/tmp/suggestions-limits-$$.cnf";
    my $mask = umask 077;
    open my $out, '>', $file or die "$file: $!\n";
    umask $mask;
    printf $out "[client]\nuser=%s\npassword=%s\nhost=%s\nport=%s\n",
        map { C4::Context->config($_) // '' } qw(user pass hostname port);
    close $out;
    return $file;
}

# Each table's checksum and next id, by name.
sub fingerprints {
    my $tables = $dbh->selectall_arrayref(
        q{SELECT TABLE_NAME, AUTO_INCREMENT FROM information_schema.TABLES
          WHERE TABLE_SCHEMA = ? AND TABLE_TYPE = 'BASE TABLE' ORDER BY TABLE_NAME},
        undef, $db_name
    );
    my %found;
    for my $table (@$tables) {
        my ( $name, $next ) = @$table;
        my ( undef, $sum ) = $dbh->selectrow_array("CHECKSUM TABLE `$name`");
        $found{$name} = join ',', $sum // 'none', $next // 'none';
    }
    return \%found;
}

sub backup {
    -e $dump and die "$dump exists: restore or remove it first\n";
    my $options = client_options();
    my $failed  = system( 'mysqldump', "--defaults-extra-file=$options", '--single-transaction',
        '--no-tablespaces', "--result-file=$dump", $db_name );
    unlink $options;
    die "mysqldump failed\n" if $failed;
    my $found = fingerprints();
    open my $out, '>', $state or die "$state: $!\n";
    say $out "pref\t$_\t", C4::Context->preference($_) // '' for @prefs;
    say $out "table\t$_\t$found->{$_}" for sort keys %$found;
    close $out;
    say 'backed up ', scalar( keys %$found ), ' tables';
}

sub run {
    -e $dump or die "back up first\n";
    my ($taken) = $dbh->selectrow_array(
        'SELECT COUNT(*) FROM borrowers WHERE borrowernumber IN (?, ?)', undef, $reader, $other );
    die "the fictional readers are already there\n" if $taken;
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FIC', 'Biblioteca Fictícia')});
    $dbh->do(q{INSERT INTO categories (categorycode, description, enrolmentperiod, category_type)
               VALUES ('FICAD', 'Leitor fictício', 12, 'A')});
    my $insert = $dbh->prepare(
        q{INSERT INTO borrowers (borrowernumber, cardnumber, surname, firstname, branchcode,
              categorycode, dateenrolled, dateexpiry, userid)
          VALUES (?, ?, ?, ?, 'FIC', 'FICAD', '2026-01-10', '2030-01-10', ?)}
    );
    $insert->execute( $reader, 'FIC0001', 'Moreira', 'Lia',   'leitora.ficticia' );
    $insert->execute( $other,  'FIC0002', 'Prado',   'Tomás', 'leitor.ficticio' );
    my $password = join '', map { ( 'a' .. 'z', 'A' .. 'Z', 0 .. 9 )[ rand 62 ] } 1 .. 24;
    Koha::Patrons->find($reader)->set_password( { password => $password, skip_validation => 1 } );

    my $browser = LWP::UserAgent->new( cookie_jar => HTTP::Cookies->new, max_redirect => 5 );
    $browser->default_header( 'Accept-Language' => 'en' );
    $browser->cookie_jar->set_cookie( 0, 'KohaOpacLanguage', 'en', '/', '127.0.0.1' );
    my $page = $browser->get("$opac/opac-user.pl");
    $browser->post(
        "$opac/opac-user.pl",
        {
            csrf_token         => csrf( $page->decoded_content ),
            login_op           => 'cud-login',
            koha_login_context => 'opac',
            login_userid       => 'leitora.ficticia',
            login_password     => $password,
        }
    );
    die "the fictional reader could not sign in\n"
        unless $browser->get("$opac/opac-user.pl")->decoded_content =~ /logout\.x=1/;

    my $today = dt_from_string()->truncate( to => 'day' );
    my $seed  = $dbh->prepare(
        q{INSERT INTO suggestions (suggestedby, suggesteddate, STATUS, title, author)
          VALUES (?, ?, ?, ?, ?)}
    );
    for my $scenario (@scenarios) {
        my ( $name, $limits, $earlier, $form ) = @$scenario;
        $dbh->do( 'DELETE FROM suggestions WHERE suggestedby IN (?, ?)', undef, $reader, $other );
        for my $made (@$earlier) {
            my ( $back, $status, $title, $author, $whose ) = @$made;
            $seed->execute( ( $whose // '' ) eq 'other' ? $other : $reader,
                $today->clone->subtract( days => $back )->ymd, $status, $title, $author );
        }
        C4::Context->set_preference( $prefs[$_], $limits->[$_] ) for 0 .. $#prefs;
        my $count = sub {
            ( $dbh->selectrow_array( 'SELECT COUNT(*) FROM suggestions WHERE suggestedby = ?',
                    undef, $reader ) )[0];
        };
        my $before = $count->();
        my $add    = $browser->get("$opac/opac-suggestions.pl?op=add_form");
        my ( $title, $author, $note ) = @$form;
        my $answer = $browser->post(
            "$opac/opac-suggestions.pl",
            {
                csrf_token => csrf( $add->decoded_content ),
                op         => 'cud-add_confirm',
                title      => encode( 'UTF-8', $title ),
                author     => encode( 'UTF-8', $author // '' ),
                note       => encode( 'UTF-8', $note // '' ),
                negcap     => '',
            }
        )->decoded_content;
        my $said  = said($answer);
        my $added = $count->() - $before;
        die "$name: Koha said $said but added $added\n"
            if ( $said eq 'success_on_inserted' ) != ( $added == 1 );
        say join "\t", $name, @$limits,
            join( ';', map { join ',', map { $_ // '' } @$_ } @$earlier ),
            join( '|', map { $_ // '' } $title, $author, $note ), $said;
    }
}

# The form's CSRF token.
sub csrf {
    my ($html) = @_;
    $html =~ /name="csrf_token" value="([^"]+)"/ or die "no CSRF token in the page\n";
    return $1;
}

# The code of the message the OPAC's English page shows in its alert; the page's other
# notes about the limits are left aside.
sub said {
    my ($html) = @_;
    my @alerts = $html =~ m{<div class="alert alert-\w+">(.*?)</div>}sg;
    my $text   = join ' ', map { s/\s+/ /gr } @alerts;
    return 'total_suggestions'   if $text =~ /You have reached your limit for suggestions you can place at this time \(\d+ in/;
    return 'too_many'            if $text =~ /Once the library has processed those/;
    return 'already_exists'      if $text =~ /A suggestion with this title already exists/;
    return 'success_on_inserted' if $text =~ /Your suggestion has been submitted/;
    die "the page shows none of the form's messages\n";
}

sub restore {
    open my $in, '<', $state or die "$state: $!\n";
    my ( %pref, %before );
    while ( my $line = <$in> ) {
        chomp $line;
        my ( $kind, $name, $value ) = split /\t/, $line, 3;
        ( $kind eq 'pref' ? \%pref : \%before )->{$name} = $value;
    }
    close $in;
    C4::Context->set_preference( $_, $pref{$_} ) for @prefs;
    my $now     = fingerprints();
    my @changed = grep { ( $now->{$_} // '' ) ne $before{$_} || $LIVE{$_} } sort keys %before;
    my @added   = grep { !exists $before{$_} } sort keys %$now;
    die "tables appeared: @added\n" if @added;
    say 'restoring: ', join( ', ', @changed ) || 'nothing';
    reload(@changed) if @changed;
    my $after = fingerprints();
    my @still = grep { $after->{$_} ne $before{$_} && !$LIVE{$_} } sort keys %before;
    die "still different: @still\n" if @still;
    say 'every table matches the backup', map { ", $_ reloaded from it" } sort keys %LIVE;
}

# Loads from the dump its header and the sections of `@tables`.
sub reload {
    my %wanted = map { $_ => 1 } @_;
    my $options = client_options();
    open my $mysql, '|-', 'mysql', "--defaults-extra-file=$options", $db_name
        or die "mysql: $!\n";
    open my $in, '<', $dump or die "$dump: $!\n";
    my $keep = 1;    # The header, until the first table.
    while ( my $line = <$in> ) {
        if ( $line =~ /^-- Table structure for table `([^`]+)`/ ) {
            $keep = $wanted{$1};
        } elsif ( $line =~ /^-- (?:Final view structure|Dump completed)/ ) {
            $keep = 0;
        }
        print $mysql $line if $keep;
    }
    close $in;
    print $mysql "SET FOREIGN_KEY_CHECKS=1;\n";
    my $closed = close $mysql;
    unlink $options;
    die "mysql failed\n" unless $closed;
}
