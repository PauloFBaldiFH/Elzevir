#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records where Koha's label creator puts each line and barcode, and the PDF it makes
# (docs/specs/catalog/labels.md, item 70, part c9b), for a fictional template and fictional
# layouts of every printing type, on fictional records and Items. Each layout prints the
# Items the way `labels/label-create-pdf.pl` prints a batch (the same loop, the `ALT` type
# included). The output reads as a dump: the template and layouts as `creator_templates`
# and `creator_layouts` rows, then comment lines, tab-separated, lengths in PDF points from
# the page's bottom left corner:
#   -- marcxml  record                                 (as Koha exports it, Items embedded)
#   -- name     branch|itemtype  code  name
#   -- item     barcode  itype
#   -- label    layout  index  type  page  llx  lly  width  height
#   -- line     layout  index  font  size  x  baseline  width  text   (width from StrWidth)
#   -- barcode  layout  index  llx  lly  width  y_scale  data
#   -- pdf      layout  base64
# Everything runs inside one transaction that is undone at the end, and the next ids are
# put back as they were. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl label_positions.pl' > koha-label-positions-oracle.sql`.
use Modern::Perl;
use utf8;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use C4::Creators::PDF;
use C4::Labels::Label;
use C4::Labels::Layout;
use C4::Labels::Template;
use Koha::Biblios;
use Koha::Database;
use Koha::Item;
use MARC::Field;
use MARC::Record;
use MIME::Base64 qw( encode_base64 );

binmode STDOUT, ':encoding(UTF-8)';

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

sub cell {
    my ($text) = @_;
    $text //= '';
    $text =~ s/\\/\\\\/g;
    $text =~ s/\t/\\t/g;
    $text =~ s/\n/\\n/g;
    return $text;
}

sub comment { say join "\t", map { cell($_) } @_ }

sub points { sprintf '%.6f', $_[0] }

my @records = (
    [
        [
            [ '100', '1', ' ', a => 'Silva, Ana Fictícia,', d => '1950-' ],
            [ '245', '1', '0', a => 'Livro fictício :', b => 'um estudo /' ],
            [ '942', ' ', ' ', c => 'FICL' ],
        ],
        [
            [ 'FICT-P1', itemcallnumber => '869.3 S586l', copynumber => 'ex. 1', stocknumber => 'T-1' ],
            [ 'FICT-P3', itemcallnumber => '869.3 S586l', copynumber => 'ex. 2', homebranch => 'FICB',
                holdingbranch => 'FICB' ],
        ],
    ],
    [
        [
            [ '110', '2', ' ', a => 'Sociedade Fictícia' ],
            [ '245', '0', '0', a => 'Boletim fictício' ],
            [ '942', ' ', ' ', c => 'FICR' ],
        ],
        [ [ 'FICT-P2', itemcallnumber => '050 S678b', stocknumber => 'T-22', itype => 'FICR' ] ],
    ],
);

# name, printing type, barcode type, font, size, alignment, oblique title, format string.
my @layouts = (
    [ 'Ficticio BIB esquerda', 'BIB',    'CODE39',    'TR', 10, 'L', 1, 'title, author, callnumber' ],
    [ 'Ficticio BIB centro',   'BIB',    'CODE39',    'HB', 9,  'C', 0, 'branchname, "itemcallnumber copynumber", barcode' ],
    [ 'Ficticio BIB direita',  'BIB',    'CODE39',    'CO', 8,  'R', 0, 'itemcallnumber, stocknumber' ],
    [ 'Ficticio BAR',          'BAR',    'CODE39',    'TR', 10, 'L', 0, 'barcode' ],
    [ 'Ficticio BIBBAR',       'BIBBAR', 'CODE39MOD', 'TR', 8,  'L', 0, 'title, itemcallnumber' ],
    [ 'Ficticio BARBIB',       'BARBIB', 'CODE39',    'TB', 8,  'C', 0, 'itemcallnumber' ],
    [ 'Ficticio ALT',          'ALT',    'CODE39',    'H',  9,  'L', 0, 'title, barcode' ],
);
# The layout that starts at a later position, and that position.
my %START = ( 'Ficticio BIB direita' => 5 );

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(biblio biblioitems biblio_metadata items action_logs zebraqueue background_jobs
    creator_templates creator_layouts);
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
my ( @comments, @layout_ids, $template_id );
$schema->storage->txn_begin;
eval {
    for my $branch ( [ 'FICA', 'Biblioteca Fictícia A' ], [ 'FICB', 'Biblioteca Fictícia B' ] ) {
        $dbh->do( 'INSERT INTO branches (branchcode, branchname) VALUES (?, ?)', undef, @$branch );
        push @comments, [ 'name', 'branch', @$branch ];
    }
    for my $type ( [ 'FICL', 'Livro fictício' ], [ 'FICR', 'Referência fictícia' ] ) {
        $dbh->do( 'INSERT INTO itemtypes (itemtype, description) VALUES (?, ?)', undef, @$type );
        push @comments, [ 'name', 'itemtype', @$type ];
    }
    my @items;
    for my $made (@records) {
        my ( $fields, $items ) = @$made;
        my $record = MARC::Record->new;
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
            push @items, [ $barcode, $stored->itemnumber ];
            push @comments, [ 'item', $barcode, $stored->itype ];
        }
        my $xml = Koha::Biblios->find($biblionumber)->metadata_record( { embed_items => 1 } )
            ->as_xml_record('MARC21');
        $xml =~ s/<\?xml[^>]*\?>//;
        $xml =~ s/>\s+</></g;
        $xml =~ s/\s*\n\s*/ /g;
        push @comments, [ 'marcxml', $xml ];
    }
    # In print order: FICT-P1, FICT-P2, FICT-P3.
    @items = sort { $a->[0] cmp $b->[0] } @items;

    $template_id = C4::Labels::Template->new(
        profile_id       => 0,
        template_code    => 'Folha ficticia 3x8',
        template_desc    => '3 colunas, 8 linhas',
        page_width       => 210,
        page_height      => 297,
        label_width      => 70,
        label_height     => 36,
        top_text_margin  => 4,
        left_text_margin => 2,
        top_margin       => 4.5,
        left_margin      => 0,
        cols             => 3,
        rows             => 8,
        col_gap          => 0,
        row_gap          => 0,
        units            => 'MM',
    )->save;
    die 'template not stored' if $template_id < 1;
    for my $made (@layouts) {
        my ( $name, $printing, $barcode, $font, $size, $justify, $oblique, $format ) = @$made;
        my $layout_id = C4::Labels::Layout->new(
            layout_name   => $name,
            printing_type => $printing,
            barcode_type  => $barcode,
            font          => $font,
            font_size     => $size,
            text_justify  => $justify,
            oblique_title => $oblique,
            format_string => $format,
            scale_width   => 0.8,
            scale_height  => 0.01,
            guidebox      => 0,
            callnum_split => 0,
            units         => 'POINT',
            start_label   => 1,
        )->save;
        die "layout $name not stored" if $layout_id < 1;
        push @layout_ids, $layout_id;
        print_layout( $layout_id, $START{$name} // 1, \@items );
    }
    dump_table( 'creator_templates', 'template_id', [$template_id] );
    dump_table( 'creator_layouts',   'layout_id',   \@layout_ids );
    comment( "-- $_->[0]", @{$_}[ 1 .. $#$_ ] ) for @comments;
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;

# `labels/label-create-pdf.pl` for one layout and the Items, recording what it places.
sub print_layout {
    my ( $layout_id, $start, $items ) = @_;
    our $pdf = C4::Creators::PDF->new( InitVars => 0 );
    my $template = C4::Labels::Template->retrieve( template_id => $template_id, profile_id => 1 );
    my $layout   = C4::Labels::Layout->retrieve( layout_id => $layout_id );
    my $attr     = sub { $template->get_attr( $_[0] ) };
    $pdf->Compress(1);
    $pdf->Mbox( 0, 0, $attr->('page_width'), $attr->('page_height') );
    my ( $row_count, $col_count, $llx, $lly ) = $template->get_label_position($start);
    my $page  = 0;
    my $index = 0;
    my $next  = sub {
        if ( $col_count < $attr->('cols') ) {
            $llx += $attr->('label_width') + $attr->('col_gap');
            $col_count++;
            return;
        }
        $llx = $attr->('left_margin');
        if ( $row_count == $attr->('rows') ) {
            $pdf->Page();
            $page++;
            $lly = $attr->('page_height') - $attr->('top_margin') - $attr->('label_height');
            $row_count = 1;
        } else {
            $lly -= $attr->('row_gap') + $attr->('label_height');
            $row_count++;
        }
        $col_count = 1;
    };
    my $place = sub {
        my ( $item_number, $printing ) = @_;
        my $label = C4::Labels::Label->new(
            item_number      => $item_number,
            llx              => $llx,
            lly              => $lly,
            width            => $attr->('label_width'),
            height           => $attr->('label_height'),
            top_text_margin  => $attr->('top_text_margin'),
            left_text_margin => $attr->('left_text_margin'),
            barcode_type     => $layout->get_attr('barcode_type'),
            printing_type    => $printing,
            guidebox         => $layout->get_attr('guidebox'),
            oblique_title    => $layout->get_attr('oblique_title'),
            font             => $layout->get_attr('font'),
            font_size        => $layout->get_attr('font_size'),
            scale_width      => $layout->get_attr('scale_width'),
            scale_height     => $layout->get_attr('scale_height'),
            callnum_split    => $layout->get_attr('callnum_split'),
            justify          => $layout->get_attr('text_justify'),
            format_string    => $layout->get_attr('format_string'),
            text_wrap_cols   => $layout->get_text_wrap_cols(
                label_width      => $attr->('label_width'),
                left_text_margin => $attr->('left_text_margin')
            ),
        );
        push @comments, [ 'label', $layout_id, $index, $printing, $page, map { points($_) } $llx, $lly,
            $attr->('label_width'), $attr->('label_height') ];
        my $texts = $label->create_label() // [];
        for my $text (@$texts) {
            $pdf->Font( $text->{font} );
            $pdf->FontSize( $text->{font_size} );
            $pdf->Text( $text->{text_llx}, $text->{text_lly}, $text->{line} );
            push @comments, [
                'line', $layout_id, $index, $text->{font}, $text->{font_size},
                points( $text->{text_llx} ), points( $text->{text_lly} ),
                points( C4::Creators::PDF->StrWidth( $text->{line}, $text->{font}, $text->{font_size} ) ),
                $text->{line}
            ];
        }
        if ( $printing =~ /BAR/ ) {
            # The same subroutine create_label called, for the barcode block it drew.
            no strict 'refs';
            my ( undef, undef, undef, $bar_llx, $bar_lly, $width, $y_scale ) =
                &{"C4::Labels::Label::_$printing"}($label);
            push @comments, [ 'barcode', $layout_id, $index, map( { points($_) } $bar_llx, $bar_lly, $width, $y_scale ),
                C4::Labels::Label::_get_label_item( $item_number, 1 ) ];
        }
        $index++;
        $next->();
    };
    for my $item (@$items) {
        if ( $layout->get_attr('printing_type') eq 'ALT' ) {
            $place->( $item->[1], 'BIB' );
            $place->( $item->[1], 'BAR' );
        } else {
            $place->( $item->[1], $layout->get_attr('printing_type') );
        }
    }
    # `End` prints the document on STDOUT; it is kept here instead.
    my $bytes = '';
    {
        open my $saved, '>&', \*STDOUT or die "STDOUT: $!";
        close STDOUT;
        open STDOUT, '>:raw', \$bytes or die "buffer: $!";
        $pdf->End();
        close STDOUT;
        open STDOUT, '>&', $saved or die "STDOUT: $!";
        binmode STDOUT, ':encoding(UTF-8)';
    }
    push @comments, [ 'pdf', $layout_id, encode_base64( $bytes, '' ) ];
}

# Prints a table as a dump does: its definition, then the chosen rows, numbers bare.
sub dump_table {
    my ( $table, $key, $ids ) = @_;
    my ( undef, $create ) = $dbh->selectrow_array("SHOW CREATE TABLE `$table`");
    say "$create;";
    return unless @$ids;
    my $sth = $dbh->prepare( "SELECT * FROM `$table` WHERE `$key` IN (" . join( ',', map {'?'} @$ids ) . ') ORDER BY 1' );
    $sth->execute(@$ids);
    my @numeric = map { my $type = $_ // 0; scalar grep { $type == $_ } ( -6, -5, 2, 3, 4, 5, 6, 7, 8 ) }
        @{ $sth->{TYPE} };
    my @rows;
    while ( my $row = $sth->fetchrow_arrayref ) {
        push @rows, '(' . join( ',', map {
            !defined $row->[$_] ? 'NULL' : $numeric[$_] ? $row->[$_] : $dbh->quote( $row->[$_] )
        } 0 .. $#$row ) . ')';
    }
    say "INSERT INTO `$table` VALUES " . join( ',', @rows ) . ';';
}
