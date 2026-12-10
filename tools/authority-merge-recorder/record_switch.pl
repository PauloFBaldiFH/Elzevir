#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha links fictional catalog headings to fictional authority records by `$9`
# (task 9.4c5, docs/specs/catalog/authority-merge.md, items 36 to 46), for
# crates/elzevir-store/tests/data/koha-authorities-switch.{sql,tsv}.
#
#   koha-shell library -c 'perl record_switch.pl OUT.sql OUT.tsv'
#
# Everything happens in one database transaction that is rolled back at the end: five
# fictional authorities (AddAuthority, which writes `001`, `008`, `942` and the `heading`
# column) and four fictional records (AddBiblio without linking: their `$9` are written
# here, as a cataloger's linking would). Nothing is indexed and nothing stays; the caller
# resets the tables' AUTO_INCREMENT afterwards. The records carry their own `003` and `040`
# so the library's MARCOrgCode does not enter the fixture.
#
# OUT.sql holds the rows as Koha stored them (`auth_header`, `biblio_metadata`), for the
# switch's reader. OUT.tsv has one line per heading field with `$9`: record position from
# 1, tag, the `$9` value, and what Koha finds for it (`Koha::Authorities->find`): its
# authtypecode and `heading`, or `none`.
use Modern::Perl;
use utf8;
use open qw(:std :encoding(UTF-8));
use C4::Context;
use C4::Biblio qw(AddBiblio);
use C4::AuthoritiesMarc qw(AddAuthority);
use Koha::Authorities;
use Koha::Biblios;
use Koha::Database;
use MARC::Field;
use MARC::Record;

my ( $sql_file, $tsv_file ) = @ARGV;
die "usage: record_switch.pl OUT.sql OUT.tsv\n" unless $tsv_file;
my $agency = 'XX-Ficticia';

my $schema = Koha::Database->new->schema;
my $dbh    = C4::Context->dbh;
$schema->storage->txn_begin;

sub authority {
    my ( $type, @fields ) = @_;
    my $record = MARC::Record->new;
    $record->leader('     nz  a22     o  4500');
    $record->append_fields(
        MARC::Field->new( '003', $agency ),
        MARC::Field->new( '040', ' ', ' ', a => $agency, c => $agency ),
        map { MARC::Field->new(@$_) } @fields
    );
    return AddAuthority( $record, undef, $type, { skip_record_index => 1 } );
}

my $person = authority(
    'PERSO_NAME',
    [ '100', '1', ' ', a => 'Valente, Ana,', d => '1961-' ],
    [ '400', '1', ' ', a => 'Valente, A.' ],
    [ '670', ' ', ' ', a => 'Almanaque fictício, 2001' ],
);
my $urban = authority( 'TOPIC_TERM', [ '150', ' ', ' ', a => 'Agricultura urbana' ] );
my $garden = authority(
    'TOPIC_TERM',
    [ '150', ' ', ' ', a => 'Hortas comunitárias' ],
    [ '550', ' ', ' ', a => 'Agricultura urbana', 9 => $urban ],
    [ '550', ' ', ' ', a => 'Jardinagem', 9 => 999999 ],
);
my $body = authority( 'CORPO_NAME', [ '110', '2', ' ', a => 'Cooperativa Fictícia do Vale' ] );
my $work = authority( 'PERSO_NAME', [ '100', '1', ' ', a => 'Pinto, Rui.', t => 'Crônicas' ] );

my @records = (
    [
        [ '100', '1', ' ', a => 'Valente, Ana,', d => '1961-', 9 => $person ],
        [ '245', '1', '0', a => 'Quintais da cidade' ],
        [ '650', ' ', '0', a => 'Hortas comunitárias', 9 => $garden ],
    ],
    [
        [ '100', '1', ' ', a => 'Valente, A.', 9 => $person ],
        [ '245', '1', '0', a => 'Cartas do vale' ],
        [ '650', ' ', '0', a => 'Hortas comunitárias', x => 'História', 9 => $garden ],
        [ '710', '2', ' ', a => 'Cooperativa Fictícia do Vale', 9 => $body ],
    ],
    [
        [ '245', '0', '0', a => 'Vozes da cooperativa' ],
        [ '600', '3', '0', a => 'Valente', 9 => $person ],
        [ '650', ' ', '0', a => 'Agricultura urbana', 9 => 'a8b0126a-0000-4000-8000-000000000000' ],
        [ '700', '1', ' ', a => 'Lobo, Inês', 9 => 999999 ],
        [ '700', '1', ' ', a => 'Pinto, Rui.', t => 'Crônicas', 9 => $work ],
    ],
    [
        [ '245', '0', '0', a => 'Retratos' ],
        [ '600', '1', '0', a => 'Valente, Ana,', d => '1961-', 9 => $person ],
        [ '650', ' ', '0', a => 'Valente, Ana', 9 => $person ],
    ],
);

my @biblionumbers;
for my $fields (@records) {
    my $record = MARC::Record->new;
    $record->leader('     nam a22     7a 4500');
    $record->append_fields( map { MARC::Field->new(@$_) } @$fields );
    my ($biblionumber) = AddBiblio( $record, '', { skip_record_index => 1, disable_autolink => 1 } );
    push @biblionumbers, $biblionumber;
}

open my $sql, '>', $sql_file or die "$sql_file: $!";
say $sql 'CREATE TABLE `auth_header` (`authid` bigint unsigned NOT NULL, `authtypecode` varchar(10) NOT NULL, `marcxml` longtext NOT NULL);';
for my $authid ( $person, $urban, $garden, $body, $work ) {
    my $authority = Koha::Authorities->find($authid);
    say $sql sprintf 'INSERT INTO `auth_header` (`authid`, `authtypecode`, `marcxml`) VALUES (%d,%s,%s);',
        $authid, $dbh->quote( $authority->authtypecode ), $dbh->quote( $authority->marcxml );
}
say $sql 'CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL, `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);';
for my $biblionumber (@biblionumbers) {
    my $metadata = Koha::Biblios->find($biblionumber)->metadata;
    say $sql sprintf 'INSERT INTO `biblio_metadata` VALUES (%d,%d,%s,%s,%s);',
        $metadata->id, $biblionumber, map { $dbh->quote($_) } $metadata->format, $metadata->schema,
        $metadata->metadata;
}
close $sql;

open my $tsv, '>', $tsv_file or die "$tsv_file: $!";
my $position = 0;
for my $biblionumber (@biblionumbers) {
    $position++;
    my $record = Koha::Biblios->find($biblionumber)->metadata->record;
    for my $field ( grep { defined $_->subfield('9') } $record->field('[167]..') ) {
        my $link      = $field->subfield('9');
        my $authority = $link =~ /^\d+$/ ? Koha::Authorities->find($link) : undef;
        my $found     = $authority ? join( ' ', $authority->authtypecode, $authority->heading ) : 'none';
        say $tsv join "\t", $position, $field->tag, $link, $found;
    }
}
close $tsv;

$schema->storage->txn_rollback;
