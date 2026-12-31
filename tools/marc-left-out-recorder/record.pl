#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with records created in Elzevir
# (docs/specs/catalog/marc-left-out.md, section 5), for
# crates/elzevir-app/tests/data/koha-marc-left-out.tsv.
#
#   koha-shell library -c 'perl record.pl koha-marc-left-out.mrc' > koha-marc-left-out.tsv
#
# The file has six fictional records, in this order: a journal, an article of it with
# Leader/07 `m` and the same with `a`, a book in a series in `440` and one in a series in
# `490` and `830`, and a book with every text of the form filled. Koha finds components and
# series with a Zebra search, so the records are committed and indexed by the indexer
# daemon. At the end, also after an error, they leave the database, the index, the log and
# the queue, the preferences go back, and the script says so on standard error. The table
# counters stay where they are: this is the disposable instance only.
#
# Output is TSV, and says nothing of the rest of the catalog but how many hits it had:
#   components  UseControlNumber (0 or 1)  positions of the parts of record 1  other hits
#   host        position  position of its host (0 for none, -1 for another)     place (`$g`)
#   series      position of the record whose series is searched  positions found  other hits
#   field       position 6: tag, indicators and subfields as Koha stored them
use Modern::Perl;
use utf8;
use open qw(:std :encoding(UTF-8));
use C4::Biblio qw(AddBiblio DelBiblio);
use C4::Context;
use C4::Search qw(new_record_from_zebra);
use Koha::Biblios;
use Koha::SearchEngine;
use Koha::SearchEngine::Search;
use MARC::Batch;

my ($file) = @ARGV;
die "usage: record.pl FILE\n" unless $file;
my $count = 6;
my $dbh   = C4::Context->dbh;
my ($log)   = $dbh->selectrow_array('SELECT COALESCE(MAX(action_id), 0) FROM action_logs');
my ($queue) = $dbh->selectrow_array('SELECT COALESCE(MAX(id), 0) FROM zebraqueue');
my %was = map { $_ => C4::Context->preference($_) } qw(UseControlNumber MARCOrgCode);
my @numbers;

my $wait = sub {
    for ( 1 .. 180 ) {
        my ($waiting) = $dbh->selectrow_array(
            'SELECT COUNT(*) FROM zebraqueue WHERE done = 0 AND server = ? AND id > ?',
            undef, 'biblioserver', $queue );
        return 1 unless $waiting;
        sleep 1;
    }
    return 0;
};

# The hits as positions in the file, from 1, and how many are other records.
my $positions = sub {
    my ($hits) = @_;
    my ( @found, $others );
    $others = 0;
    for my $raw ( @{ $hits // [] } ) {
        my $number = new_record_from_zebra( 'biblioserver', $raw )->subfield( '999', 'c' ) // 0;
        my ($at) = grep { $numbers[ $_ - 1 ] == $number } 1 .. @numbers;
        if ($at) { push @found, $at }
        else     { $others++ }
    }
    return ( join( ',', sort @found ), $others );
};

my $done = eval {
    my $batch = MARC::Batch->new( 'USMARC', $file );
    $batch->warnings_off;
    while ( my $record = $batch->next ) {
        my ($number) = AddBiblio( $record, '' );
        push @numbers, $number;
    }
    die "expected $count records\n" unless @numbers == $count;
    die "the indexer did not take the records in\n" unless $wait->();

    say '# Koha ' . C4::Context->preference('Version')
        . ' on the oracle: tools/marc-left-out-recorder/record.pl';
    my $host = $numbers[0];
    for my $mode ( 0, 1 ) {
        C4::Context->set_preference( 'UseControlNumber', $mode );
        my $parts = Koha::Biblios->find($host)->get_marc_components(100);
        say join "\t", 'components', $mode, $positions->($parts);
    }
    C4::Context->set_preference( 'MARCOrgCode', 'XX-Ficticia' );
    for my $at ( 1 .. $count ) {
        my ( $found, $place ) = Koha::Biblios->find( $numbers[ $at - 1 ] )->get_marc_host;
        my $position = 0;
        if ($found) {
            ($position) = grep { $numbers[ $_ - 1 ] == $found->biblionumber } 1 .. @numbers;
            $position //= -1;
        }
        say join "\t", 'host', $at, $position, $place // '';
    }
    my $searcher = Koha::SearchEngine::Search->new( { index => $Koha::SearchEngine::BIBLIOS_INDEX } );
    for my $at ( 4, 5 ) {
        my $record = Koha::Biblios->find( $numbers[ $at - 1 ] )->metadata->record;
        my ($field) = $record->field( '440', '830' );
        my $name = $field->subfield('a');
        my ( $error, $hits ) = $searcher->simple_search_compat( qq{se,phr:"$name"}, 0, 100 );
        die "series search: $error\n" if $error;
        say join "\t", 'series', $at, $positions->($hits);
    }
    for my $field ( Koha::Biblios->find( $numbers[5] )->metadata->record->fields ) {
        next if $field->tag eq '999' || $field->tag eq '005';
        if ( $field->is_control_field ) {
            say join "\t", 'field', $field->tag, '', $field->data;
            next;
        }
        ( my $indicators = $field->indicator(1) . $field->indicator(2) ) =~ tr/ /#/;
        say join "\t", 'field', $field->tag, $indicators,
            join ' ', map { "\$$_->[0] $_->[1]" } $field->subfields;
    }
    1;
};
my $failed = $@;

C4::Context->set_preference( $_, $was{$_} ) for sort keys %was;
for my $number (@numbers) {
    my $error = DelBiblio($number);
    warn "DelBiblio $number: $error\n" if $error;
}
if (@numbers) {
    my $list = join ',', map { int } @numbers;
    # The indexer takes the records out of Zebra; their queue lines go only after.
    if ( $wait->() ) {
        $dbh->do("DELETE FROM $_ WHERE biblionumber IN ($list)")
            for qw(deletedbiblio_metadata deletedbiblioitems deletedbiblio);
        $dbh->do( "DELETE FROM action_logs WHERE module = 'CATALOGUING' AND object IN ($list) AND action_id > ?",
            undef, $log );
        $dbh->do(
            "DELETE FROM zebraqueue WHERE server = 'biblioserver' AND biblio_auth_number IN ($list) AND id > ?",
            undef, $queue );
        warn 'removed ' . @numbers . " records\n";
    } else {
        warn "the records left the database, but the indexer did not take them out yet\n";
    }
}
$dbh->do(
    q{DELETE FROM action_logs WHERE module = 'SYSTEMPREFERENCE' AND action_id > ?
      AND (info LIKE 'UseControlNumber |%' OR info LIKE 'MARCOrgCode |%')}, undef, $log );
die $failed unless $done;
