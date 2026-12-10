#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha's authority merge does to the fictional records of fictional.py (task
# 9.4a3), for crates/elzevir-store/tests/data/koha-authority-merge.tsv.
#
#   koha-shell library -c 'perl record.pl authority-merge-fictional.mrc' > koha-authority-merge.tsv
#
# Everything happens in one database transaction that is rolled back at the end: four
# fictional authorities (two persons, two topics) and the five fictional records, linked by
# `$9` to the authority whose heading they carry; then "Ribeyro, Lia" is merged into
# "Ribeiro, Lia, 1950-" and "Hortas" into "Horticultura" as authorities/merge.pl does
# (C4::AuthoritiesMarc::merge, then DelAuthority with skip_merge). Nothing is indexed and
# nothing stays. Output is TSV, one line per heading field after the merges: record
# position from 1, tag, its subfields but `$9` as `code=value` joined by `|`, and the
# authority its `$9` names (kept, removed, other or none).
use Modern::Perl;
use utf8;
use open qw(:std :encoding(UTF-8));
use C4::Context;
use C4::Biblio qw(AddBiblio);
use C4::AuthoritiesMarc qw(AddAuthority GetAuthority merge DelAuthority);
use Koha::Biblios;
use Koha::Database;
use MARC::Batch;
use MARC::Field;
use MARC::Record;

my ($file) = @ARGV;
die "usage: record.pl FICTIONAL_MRC\n" unless $file;

my $schema = Koha::Database->new->schema;
$schema->storage->txn_begin;

sub authority {
    my ( $type, $tag, $indicator, @subfields ) = @_;
    my $record = MARC::Record->new;
    $record->leader('     nz  a22     o  4500');
    $record->append_fields( MARC::Field->new( $tag, $indicator, ' ', @subfields ) );
    return AddAuthority( $record, undef, $type, { skip_record_index => 1 } );
}

my %authority = (
    'Ribeyro, Lia'        => authority( 'PERSO_NAME', '100', '1', a => 'Ribeyro, Lia,' ),
    'Ribeiro, Lia, 1950-' => authority( 'PERSO_NAME', '100', '1', a => 'Ribeiro, Lia,', d => '1950-' ),
    'Hortas'              => authority( 'TOPIC_TERM', '150', ' ', a => 'Hortas' ),
    'Horticultura'        => authority( 'TOPIC_TERM', '150', ' ', a => 'Horticultura' ),
);
my %label = (
    $authority{'Ribeyro, Lia'}        => 'removed',
    $authority{'Ribeiro, Lia, 1950-'} => 'kept',
    $authority{'Hortas'}              => 'removed',
    $authority{'Horticultura'}        => 'kept',
);

# The heading of a field as the authorities above write it.
sub heading {
    my ($field) = @_;
    my $text = join ' ', map { $_->[1] } grep { $_->[0] =~ /[ad]/ } $field->subfields;
    $text =~ s/[.,]+$//;
    return $text;
}

my @biblionumbers;
my $batch = MARC::Batch->new( 'USMARC', $file );
$batch->strict_off;
while ( my $record = $batch->next ) {
    for my $field ( $record->field( '100', '700', '650' ) ) {
        my $authid = $authority{ heading($field) } or next;
        $field->add_subfields( 9 => $authid );
    }
    my ($biblionumber) = AddBiblio( $record, '', { skip_record_index => 1, disable_autolink => 1 } );
    push @biblionumbers, $biblionumber;
}

for my $pair ( [ 'Ribeyro, Lia', 'Ribeiro, Lia, 1950-' ], [ 'Hortas', 'Horticultura' ] ) {
    my ( $from, $to ) = map { $authority{$_} } @$pair;
    merge(
        {
            mergefrom     => $from,
            MARCfrom      => GetAuthority($from),
            mergeto       => $to,
            MARCto        => GetAuthority($to),
            biblionumbers => \@biblionumbers,
        }
    );
    DelAuthority( { authid => $from, skip_merge => 1, skip_record_index => 1 } );
}

my $position = 0;
for my $biblionumber (@biblionumbers) {
    $position++;
    my $record = Koha::Biblios->find($biblionumber)->metadata->record;
    for my $field ( $record->field( '100', '700', '650' ) ) {
        my $link = $field->subfield('9');
        my $named = !defined $link ? 'none' : ( $label{$link} // 'other' );
        my $subfields = join '|', map { "$_->[0]=$_->[1]" } grep { $_->[0] ne '9' } $field->subfields;
        say join "\t", $position, $field->tag, $subfields, $named;
    }
}

$schema->storage->txn_rollback;
