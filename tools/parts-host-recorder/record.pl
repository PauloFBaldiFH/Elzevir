#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's component list ("Components" on a host's detail page) for the hosts of the
# fictional catalog of fictional.py (task 9.5e), for
# crates/elzevir-store/tests/data/koha-parts-host.tsv.
#
#   koha-shell library -c 'perl record.pl add parts-host-fictional.mrc'   # prints FIRST
#   koha-shell library -c 'perl record.pl components FIRST' > koha-parts-host.tsv
#   koha-shell library -c 'perl record.pl hosts FIRST' >> koha-parts-host.tsv
#   koha-shell library -c 'perl record.pl remove FIRST LOG QUEUE'
#
# Koha finds components with a Zebra search, so the records must be committed and indexed:
# `add` stores them with AddBiblio in one stretch of biblionumbers, in file order, and the
# indexer daemon indexes them. `components` asks Koha::Biblio::get_marc_components (with
# MaxComponentRecords) for each host, once with UseControlNumber off, as in the copy, and
# once with it on, and puts the preference back. `hosts` asks Koha::Biblio::get_marc_host for
# each record, with MARCOrgCode set to the fixture's agency (the library's own agency, as
# for a catalog's own records), and puts the preference back. Only records in the stretch
# are named, as positions in the file from 1, so the output says nothing about the rest of
# the catalog.
# `remove` deletes the records with DelBiblio and then takes away every trace they left:
# their deleted* rows, their cataloguing log lines after action_id LOG and their indexing
# queue lines after id QUEUE (both read before `add`: earlier tests left log lines for the
# same numbers, which stay), once the indexer has taken them out of Zebra, and the log lines
# of the two preferences changed after LOG. The table counters are put back apart, with
# koha-mysql, to the values read before `add`. Output is TSV. `components` lines: the word
# components, UseControlNumber (0 or 1), host position, part positions (comma-separated, in
# Koha's order), other hits (a count). `host` lines: the word host, the record's position,
# its host's position (0 for none, -1 for a record outside the stretch), the place (`$g`).
use Modern::Perl;
use utf8;
use open qw(:std :encoding(UTF-8));
use C4::Biblio qw(AddBiblio DelBiblio);
use C4::Context;
use C4::Search qw(new_record_from_zebra);
use Koha::Biblios;
use MARC::Batch;

my ( $command, $argument, $log, $queue ) = @ARGV;
die "usage: record.pl add FILE | components FIRST | hosts FIRST | remove FIRST LOG QUEUE\n"
    unless $command && $argument;
my $count = 8;
my @hosts = ( 1, 7 );
my $agency = 'XX-Ficticia';

if ( $command eq 'add' ) {
    my $batch = MARC::Batch->new( 'USMARC', $argument );
    $batch->warnings_off;
    my @numbers;
    while ( my $record = $batch->next ) {
        my ($biblionumber) = AddBiblio( $record, '' );
        push @numbers, $biblionumber;
    }
    die "expected $count records\n" unless @numbers == $count;
    for my $at ( 1 .. $#numbers ) {
        die "biblionumbers are not one stretch\n" unless $numbers[$at] == $numbers[0] + $at;
    }
    say $numbers[0];
} elsif ( $command eq 'components' ) {
    my $first   = $argument;
    my $was     = C4::Context->preference('UseControlNumber');
    my $maximum = C4::Context->preference('MaxComponentRecords');
    for my $mode ( 0, 1 ) {
        C4::Context->set_preference( 'UseControlNumber', $mode );
        for my $host (@hosts) {
            my $biblio = Koha::Biblios->find( $first + $host - 1 ) or die "no host $host\n";
            my ( @parts, $others );
            $others = 0;
            for my $raw ( @{ $biblio->get_marc_components($maximum) } ) {
                my $record = new_record_from_zebra( 'biblioserver', $raw );
                my $number = $record->subfield( '999', 'c' ) // 0;
                if ( $number >= $first && $number < $first + $count ) {
                    push @parts, $number - $first + 1;
                } else {
                    $others++;
                }
            }
            say join "\t", 'components', $mode, $host, join( ',', @parts ), $others;
        }
    }
    C4::Context->set_preference( 'UseControlNumber', $was );
} elsif ( $command eq 'hosts' ) {
    my $first = $argument;
    my $was   = C4::Context->preference('MARCOrgCode');
    C4::Context->set_preference( 'MARCOrgCode', $agency );
    for my $at ( 1 .. $count ) {
        my $biblio = Koha::Biblios->find( $first + $at - 1 ) or die "no record $at\n";
        my ( $host, $place ) = $biblio->get_marc_host;
        my $position = 0;
        if ($host) {
            my $number = $host->biblionumber;
            $position = $number >= $first && $number < $first + $count ? $number - $first + 1 : -1;
        }
        say join "\t", 'host', $at, $position, $place // '';
    }
    C4::Context->set_preference( 'MARCOrgCode', $was );
} elsif ( $command eq 'remove' ) {
    my $first   = $argument;
    my $last    = $first + $count - 1;
    my $dbh     = C4::Context->dbh;
    die "remove needs the last action_id and zebraqueue id read before add\n" unless $log && $queue;
    for my $number ( $first .. $last ) {
        my $error = DelBiblio($number);
        die "DelBiblio $number: $error\n" if $error;
    }
    # The indexer daemon takes the records out of Zebra; their queue lines go only after.
    for my $try ( 1 .. 120 ) {
        my ($waiting) = $dbh->selectrow_array(
            'SELECT COUNT(*) FROM zebraqueue WHERE done = 0 AND server = ? AND biblio_auth_number BETWEEN ? AND ?',
            undef, 'biblioserver', $first, $last );
        last unless $waiting;
        die "the indexer did not take the records out\n" if $try == 120;
        sleep 1;
    }
    $dbh->do( "DELETE FROM $_ WHERE biblionumber BETWEEN ? AND ?", undef, $first, $last )
        for qw(deletedbiblio_metadata deletedbiblioitems deletedbiblio);
    $dbh->do(
        q{DELETE FROM action_logs WHERE module = 'CATALOGUING' AND object BETWEEN ? AND ? AND action_id > ?},
        undef, $first, $last, $log );
    $dbh->do(
        q{DELETE FROM action_logs WHERE module = 'SYSTEMPREFERENCE' AND action_id > ?
          AND (info LIKE 'UseControlNumber |%' OR info LIKE 'MARCOrgCode |%')},
        undef, $log );
    $dbh->do( 'DELETE FROM zebraqueue WHERE biblio_auth_number BETWEEN ? AND ? AND server = ? AND id > ?',
        undef, $first, $last, 'biblioserver', $queue );
    say "removed $first to $last";
} else {
    die "unknown command $command\n";
}
