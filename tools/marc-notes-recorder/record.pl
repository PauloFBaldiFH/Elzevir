#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha receives the notes and the thesis of a record written by Elzevir
# (docs/specs/catalog/thesis.md, section 3), for
# crates/elzevir-app/tests/data/koha-marc-notes.tsv.
#
#   koha-shell library -c 'perl record.pl koha-marc-notes.mrc' > koha-marc-notes.tsv
#
# The file has one fictional record. It is added and taken out in one database transaction
# that is undone at the end, also after an error, so nothing of it stays: no record, no
# line of the log and nothing in the queue of the indexer. The table counters stay where
# they are: this is the disposable instance only.
#
# Output is TSV:
#   field  tag, indicators and subfields as Koha stored them
#   note   what the page of the record shows among its notes, in order
use Modern::Perl;
use utf8;
use open qw(:std :encoding(UTF-8));
use C4::Biblio qw(AddBiblio);
use C4::Context;
use Koha::Biblios;
use Koha::Database;
use MARC::Batch;

my ($file) = @ARGV;
die "usage: record.pl FILE\n" unless $file;
my $schema = Koha::Database->new->schema;
$schema->storage->txn_begin;
my $done = eval {
    my $batch = MARC::Batch->new( 'USMARC', $file );
    $batch->warnings_off;
    my ($number) = AddBiblio( $batch->next, '' );
    my $biblio = Koha::Biblios->find($number);
    say '# Koha ' . C4::Context->preference('Version')
        . ' on the oracle: tools/marc-notes-recorder/record.pl';
    for my $field ( $biblio->metadata->record->fields ) {
        next if $field->is_control_field || $field->tag eq '999';
        ( my $indicators = $field->indicator(1) . $field->indicator(2) ) =~ tr/ /#/;
        say join "\t", 'field', $field->tag, $indicators,
            join ' ', map { "\$$_->[0] $_->[1]" } $field->subfields;
    }
    say join "\t", 'note', $_->{marcnote} // '' for @{ $biblio->get_marc_notes };
    1;
};
my $failed = $@;
$schema->storage->txn_rollback;
die $failed unless $done;
warn "undone\n";
