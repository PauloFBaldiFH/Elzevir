#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the text Koha's label creator prints for each token of a label layout
# (docs/specs/catalog/labels.md, item 70), on fictional records and Items. For each Item and
# token, a label whose format string is that token alone is drawn with
# `C4::Labels::Label::draw_label_text`, on a label wide enough that no line wraps, and its
# `csv_data` is read too. Output is tab-separated, one line each:
#   pref     item-level_itypes  value
#   name     branch|itemtype|LOC|CCODE  code  name          (the names Koha shows for codes)
#   marcxml  record                                         (as Koha exports it, Items embedded)
#   item     barcode  itype                                 (the Item's own type)
#   token    barcode  token  line|line|...  csv              (what the label prints, and the CSV cell)
# Everything runs inside one transaction that is undone at the end, and the next ids are
# put back as they were, so the copy keeps none of it. Reindexing and background jobs are
# turned off in this process. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl label_tokens.pl' > koha-label-tokens-oracle.tsv`.
use Modern::Perl;
use utf8;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Creators::PDF;
use C4::Labels::Label;
use Koha::Biblios;
use Koha::Database;
use Koha::Item;
use MARC::Field;
use MARC::Record;

binmode STDOUT, ':encoding(UTF-8)';

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

# Shown as \t, \n and \\ so a field never breaks the line.
sub cell {
    my ($text) = @_;
    $text //= '';
    $text =~ s/\\/\\\\/g;
    $text =~ s/\t/\\t/g;
    $text =~ s/\n/\\n/g;
    return $text;
}

sub line { say join "\t", map { cell($_) } @_ }

# Every token of the switch's table (item 51), `callnumber` included.
my @TOKENS = qw(
    branchname homebranch_description title 245a subtitle 245b author 100a 110a 100d
    itemcallnumber callnumber 952o seriestitle 490a volume 490v place 260a 264a
    publishercode 260b 264b publicationyear copyrightdate 260c 264c pages 300a illus 300b
    size 300c isbn 020a issn 022a 650a itemtype itype location location_description
    permanent_location_description ccode ccode_description copynumber stocknumber barcode
);

my %NAMES = (
    branch   => [ [ 'FICA', 'Biblioteca Fictícia A' ], [ 'FICB', 'Biblioteca Fictícia B' ] ],
    itemtype => [ [ 'FICL', 'Livro fictício' ], [ 'FICR', 'Referência fictícia' ] ],
    LOC      => [ [ 'FICEST', 'Estante fictícia' ] ],
    CCODE    => [ [ 'FICCOL', 'Coleção fictícia' ] ],
);

# Each record: its fields, then its Items (barcode, then columns).
my @records = (
    [
        [
            [ '020', ' ', ' ', a => '9788500000000' ],
            [ '100', '1', ' ', a => 'Silva, Ana Fictícia,', d => '1950-' ],
            [ '245', '1', '0', a => 'Livro fictício de etiquetas :', b => 'um estudo inventado /',
                c => 'Ana Fictícia Silva.' ],
            [ '260', ' ', ' ', a => 'Curitiba :', b => 'Editora Fictícia,', c => '2020.' ],
            [ '300', ' ', ' ', a => '120 p. :', b => 'il. ;', c => '21 cm.' ],
            [ '490', '1', ' ', a => 'Coleção Fictícia ;', v => '3' ],
            [ '650', ' ', '0', a => 'Etiquetas.' ],
            [ '942', ' ', ' ', c => 'FICL' ],
        ],
        [
            [ 'FICT-T1', itemcallnumber => '869.3 S586l', copynumber => 'ex. 1', stocknumber => 'T-1',
                location => 'FICEST', permanent_location => 'FICEST', ccode => 'FICCOL', itype => 'FICL' ],
            [ 'FICT-T2', itemcallnumber => '869.3 S586l', copynumber => 'ex. 2', itype => 'FICR',
                homebranch => 'FICB', holdingbranch => 'FICB' ],
        ],
    ],
    [
        [
            [ '022', ' ', ' ', a => '0000-0000' ],
            [ '110', '2', ' ', a => 'Sociedade Fictícia de Leitura.' ],
            [ '245', '0', '0', a => 'Boletim fictício' ],
            [ '264', ' ', '1', a => 'Londrina', b => 'Sociedade Fictícia', c => '2024' ],
            [ '300', ' ', ' ', a => '48 p.' ],
            [ '942', ' ', ' ', c => 'FICR' ],
        ],
        [ [ 'FICT-T3', itemcallnumber => '050 S678b', itype => 'FICR' ] ],
    ],
    [ [ [ '245', '0', '0', a => 'Só um título' ] ], [ ['FICT-T4'] ] ],
);

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
# The undone rows still move the counters: they are put back as they were.
my @counted = qw(biblio biblioitems biblio_metadata items action_logs zebraqueue background_jobs
    authorised_values);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
$schema->storage->txn_begin;
eval {
    line( 'pref', 'item-level_itypes', C4::Context->preference('item-level_itypes') );
    for my $branch ( @{ $NAMES{branch} } ) {
        $dbh->do( 'INSERT INTO branches (branchcode, branchname) VALUES (?, ?)', undef, @$branch );
        line( 'name', 'branch', @$branch );
    }
    for my $type ( @{ $NAMES{itemtype} } ) {
        $dbh->do( 'INSERT INTO itemtypes (itemtype, description) VALUES (?, ?)', undef, @$type );
        line( 'name', 'itemtype', @$type );
    }
    for my $category (qw( LOC CCODE )) {
        for my $value ( @{ $NAMES{$category} } ) {
            $dbh->do( 'INSERT INTO authorised_values (category, authorised_value, lib) VALUES (?, ?, ?)',
                undef, $category, @$value );
            line( 'name', $category, @$value );
        }
    }
    my @labels;
    for my $made (@records) {
        my ( $fields, $items ) = @$made;
        my $record = MARC::Record->new;
        # Unicode (position 9 `a`), as Koha's own editor writes it: a blank there makes
        # MARC::Record read the MARC fields as MARC-8.
        $record->leader('00000nam a2200000 a 4500');
        $record->append_fields( map { MARC::Field->new(@$_) } @$fields );
        my ($biblionumber) = AddBiblio( $record, '' );
        for my $item (@$items) {
            my ( $barcode, %columns ) = @$item;
            my $stored = Koha::Item->new(
                {
                    biblionumber    => $biblionumber,
                    barcode         => $barcode,
                    homebranch      => 'FICA',
                    holdingbranch   => 'FICA',
                    itype           => 'FICL',
                    dateaccessioned => '2026-01-15',
                    %columns,
                }
            )->store;
            push @labels, [ $barcode, $stored->itemnumber ];
            line( 'item', $barcode, $stored->itype );
        }
        my $xml = Koha::Biblios->find($biblionumber)->metadata_record( { embed_items => 1 } )
            ->as_xml_record('MARC21');
        $xml =~ s/<\?xml[^>]*\?>//;
        $xml =~ s/>\s+</></g;
        $xml =~ s/\s*\n\s*/ /g;
        line( 'marcxml', $xml );
    }
    for my $label (@labels) {
        my ( $barcode, $itemnumber ) = @$label;
        for my $token (@TOKENS) {
            # A label wide enough that no line wraps, left aligned, the call number unsplit.
            my $drawn = C4::Labels::Label->new(
                item_number      => $itemnumber,
                llx              => 0,
                lly              => 0,
                width            => 2000,
                height           => 100,
                top_text_margin  => 0,
                left_text_margin => 0,
                barcode_type     => 'CODE39',
                printing_type    => 'BIB',
                guidebox         => 0,
                oblique_title    => 0,
                font             => 'TR',
                font_size        => 10,
                scale_width      => 0.8,
                scale_height     => 0.01,
                callnum_split    => 0,
                justify          => 'L',
                format_string    => $token,
                text_wrap_cols   => 1000,
            );
            my $lines = $drawn->draw_label_text( llx => 0, lly => 0, line_spacer => 10 );
            my ($csv) = @{ $drawn->csv_data };
            line( 'token', $barcode, $token, join( '|', map { $_->{line} } @$lines ), $csv );
        }
    }
};
my $failed = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failed if $failed;
