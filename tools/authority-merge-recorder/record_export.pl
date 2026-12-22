#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha exports fictional authority records (item W3-12,
# docs/specs/catalog/authority-export.md, §4), for
# crates/elzevir-store/tests/data/koha-authority-export*.
#
#   OVERRIDE_SYSPREF_MARCOrgCode= perl record_export.pl OUT
#
# writes OUT.sql (the rows of `auth_header` as Koha stored them), OUT.mrc and OUT.xml (Koha's
# own export of them, `Koha::Exporter::Record::export` with `record_type` "auths", which
# `tools/export.pl` and `misc/export_records.pl` call), and OUT-renamed.mrc (the export after
# one of them is renamed with `ModAuthority`).
#
# Everything happens in one database transaction that is rolled back at the end. Nothing is
# indexed and nothing stays; the caller resets the AUTO_INCREMENT of `auth_header` and
# `action_logs` afterwards. MARCOrgCode is overridden for this process alone, with nothing,
# as in a library that never filled it in, so the library's own code does not enter the
# fixture.
use Modern::Perl;
use utf8;
use C4::Context;
use C4::AuthoritiesMarc qw(AddAuthority ModAuthority);
use Koha::Authorities;
use Koha::Authority::Type;
use Koha::Authority::Types;
use Koha::Database;
use Koha::Exporter::Record;
use MARC::Field;
use MARC::Record;

my ($out) = @ARGV;
die "usage: record_export.pl OUT\n" unless $out;
die "MARCOrgCode is not overridden\n" if C4::Context->preference('MARCOrgCode');
my $agency = 'XX-Ficticia';

my $schema = Koha::Database->new->schema;
my $dbh    = C4::Context->dbh;
$schema->storage->txn_begin;

# The types Koha installs by default for MARC21 that this copy does not have, for this
# transaction alone.
my %types = (
    MEETI_NAME => '111', UNIF_TITLE => '130', CHRON_TERM => '148', GEOGR_NAME => '151',
    'GENRE/FORM' => '155',
);
for my $type ( sort keys %types ) {
    next if Koha::Authority::Types->find($type);
    Koha::Authority::Type->new(
        {
            authtypecode => $type, authtypetext => $type, auth_tag_to_report => $types{$type},
            summary      => ''
        }
    )->store;
}

sub authority {
    my ( $type, @fields ) = @_;
    my $record = MARC::Record->new;
    $record->leader('     nz  a22     o  4500');
    $record->append_fields(
        map { MARC::Field->new(@$_) } @fields
    );
    return AddAuthority( $record, undef, $type, { skip_record_index => 1 } );
}

# What most records carry: whose number it is, and who made the record.
my @made = ( [ '003', $agency ], [ '040', ' ', ' ', a => $agency, b => 'por', c => $agency ] );

my $person = authority(
    'PERSO_NAME', @made,
    [ '008', '261221|| azannaabn          |a aaa      ' ],
    [ '100', '1', ' ', a => 'Valente, Ana,', d => '1961-' ],
    [ '400', '1', ' ', a => 'Valente, A.' ],
    [ '400', '1', ' ', a => 'Valente, Ana Fictícia,', d => '1961-' ],
    [ '670', ' ', ' ', a => 'Almanaque fictício, 2001' ],
    [ '678', '0', ' ', a => 'Nota biográfica fictícia.' ],
);
my $body = authority(
    'CORPO_NAME', @made,
    [ '110', '2', ' ', a => 'Cooperativa Fictícia do Vale.', b => 'Núcleo de Hortas' ],
    [ '410', '2', ' ', a => 'Hortas do Vale (Cooperativa)' ],
    # A relation with qualifiers: whom the body was founded by.
    [ '500', '1', ' ', w => 'r', i => 'Fundadora:', a => 'Valente, Ana,', d => '1961-', 9 => $person ],
);
my $meeting = authority(
    'MEETI_NAME', @made,
    [ '111', '2', ' ', a => 'Encontro Fictício de Hortas', n => '(3. :', d => '2004 :', c => 'Vale)' ],
);
my $title = authority( 'UNIF_TITLE', @made, [ '130', ' ', '0', a => 'Cancioneiro fictício' ] );
my $work  = authority( 'PERSO_NAME', @made, [ '100', '1', ' ', a => 'Pinto, Rui.', t => 'Crônicas' ] );
my $urban = authority( 'TOPIC_TERM', @made, [ '150', ' ', ' ', a => 'Agricultura urbana' ] );
my $garden = authority(
    'TOPIC_TERM', @made,
    [ '150', ' ', ' ', a => 'Hortas comunitárias' ],
    [ '450', ' ', ' ', a => 'Hortas coletivas' ],
    [ '550', ' ', ' ', a => 'Agricultura urbana', 9 => $urban ],
    # A number no authority has, and a heading that was never linked.
    [ '550', ' ', ' ', a => 'Jardinagem', 9 => 999999 ],
    [ '550', ' ', ' ', a => 'Compostagem' ],
    [ '680', ' ', ' ', i => 'Use para hortas cuidadas por moradores.' ],
);
my $history = authority( 'TOPIC_TERM', @made, [ '150', ' ', ' ', a => 'Hortas', x => 'História' ] );
my $place   = authority( 'GEOGR_NAME', @made, [ '151', ' ', ' ', a => 'Vale Fictício' ] );
my $genre   = authority( 'GENRE/FORM', @made, [ '155', ' ', ' ', a => 'Almanaques' ] );
my $period  = authority( 'CHRON_TERM', @made, [ '148', ' ', ' ', a => '1961-1999' ] );
# Without 003, 008 or 040, as a cataloger's quick record: Koha writes its own.
my $quick = authority( 'TOPIC_TERM', [ '150', ' ', ' ', a => 'Sementes crioulas' ] );

my @authids = (
    $person, $body, $meeting, $title, $work, $urban, $garden, $history, $place, $genre, $period,
    $quick
);

open my $sql, '>:encoding(UTF-8)', "$out.sql" or die "$out.sql: $!";
say $sql 'CREATE TABLE `auth_header` (`authid` bigint unsigned NOT NULL, `authtypecode` varchar(10) NOT NULL, `marcxml` longtext NOT NULL);';
for my $authid (@authids) {
    my $authority = Koha::Authorities->find($authid);
    say $sql sprintf 'INSERT INTO `auth_header` (`authid`, `authtypecode`, `marcxml`) VALUES (%d,%s,%s);',
        $authid, $dbh->quote( $authority->authtypecode ), $dbh->quote( $authority->marcxml );
}
# No records: the switch's reader asks for the table.
say $sql 'CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL, `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);';
close $sql;

sub export {
    my ( $format, $file ) = @_;
    my $before = select;
    Koha::Exporter::Record::export(
        { record_type => 'auths', record_ids => \@authids, format => $format, output_filepath => $file } );
    select $before;
}

export( 'iso2709', "$out.mrc" );
export( 'xml',     "$out.xml" );

my $renamed = Koha::Authorities->find($urban)->record;
$renamed->field('150')->update( a => 'Agricultura nas cidades' );
ModAuthority( $urban, $renamed, 'TOPIC_TERM', { skip_record_index => 1, skip_merge => 1 } );
export( 'iso2709', "$out-renamed.mrc" );

$schema->storage->txn_rollback;
