#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records where Koha's patron card creator puts each card, text line, barcode and image,
# and the PDF it makes (docs/specs/circulation/patron-cards.md, item 49, part e8), for
# fictional patrons, a fictional library image, fictional card templates (a sheet of cards
# in millimetres with unequal margins, and a one-card printer page) and fictional layouts
# (a front with three left-aligned texts, a barcode and the image; a back). Each run prints
# the patrons the way `patroncards/create-pdf.pl` prints a list of borrower numbers with
# `order_by` (the same loop, its `redo` for backs included). The output reads as a dump:
# the templates, layouts and image as `creator_templates`, `creator_layouts` and
# `creator_images` rows, then comment lines, tab-separated, lengths in PDF points from the
# page's bottom left corner:
#   -- patron   borrowernumber  cardnumber  firstname  surname
#   -- run      run  template  front  back  start  order_by
#   -- card     run  index  side  borrowernumber  page  llx  lly  width  height
#   -- line     run  index  font  size  x  baseline  text
#   -- barcode  run  index  llx  lly  width  y_scale  data
#   -- image    run  index  x  y  width  height  cm      (`cm` as Koha writes it)
#   -- pdf      run  base64
# Everything runs inside one transaction that is undone at the end, and the next ids are
# put back as they were. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl card_positions.pl' > koha-card-positions-oracle.sql`.
use Modern::Perl;
use utf8;
use C4::Context;
use C4::Creators::PDF;
use C4::Patroncards;
use C4::Patroncards::Patroncard;
use C4::Patroncards::Template;
use Graphics::Magick;
use Koha::Database;
use Koha::Patrons;
use MIME::Base64 qw( encode_base64 );
use POSIX        qw( ceil );
use Storable     qw( dclone );
use XML::Simple  qw( XMLin );

binmode STDOUT, ':encoding(UTF-8)';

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

# What is being drawn: the run, the card's index in it, the font and size set last.
our ( $run, $index, $font, $size ) = ( '', 0, '', 0 );
our @comments;

{
    no warnings qw( redefine once );
    my $text = \&C4::Creators::PDF::Text;
    *C4::Creators::PDF::Text = sub {
        my ( $self, $x, $y, $line ) = @_;
        push @comments, [ 'line', $run, $index, $font, $size, points($x), points($y), $line ];
        return $text->(@_);
    };
    my $set_font = \&C4::Creators::PDF::Font;
    *C4::Creators::PDF::Font = sub { $font = $_[1]; return $set_font->(@_) };
    my $set_size = \&C4::Creators::PDF::FontSize;
    *C4::Creators::PDF::FontSize = sub { $size = $_[1]; return $set_size->(@_) };
    my $barcode = \&C4::Patroncards::Patroncard::_draw_barcode;
    *C4::Patroncards::Patroncard::_draw_barcode = sub {
        my ( $self, %params ) = @_;
        push @comments, [
            'barcode', $run, $index, map( { points($_) } @params{qw(llx lly width y_scale_factor)} ),
            $params{barcode_data}
        ];
        return $barcode->(@_);
    };
    # Where `draw_image` puts each image, as it computes it, and the `cm` it writes.
    my $add = \&C4::Creators::PDF::Add;
    *C4::Creators::PDF::Add = sub {
        my ( $self, $stream ) = @_;
        if ( $stream =~ /\bDo\b/ ) {
            my ($cm) = $stream =~ /^q\n(.*?) cm\n/s;
            $comments[-1][7] = $cm if @comments && $comments[-1][0] eq 'image';
        }
        return $add->(@_);
    };
    my $image = \&C4::Patroncards::Patroncard::draw_image;
    *C4::Patroncards::Patroncard::draw_image = sub {
        my ( $self, $pdf ) = @_;
        my $images = $self->{layout}{images};
        for my $name ( keys %$images ) {
            my $placed = $images->{$name};
            next if $placed->{data_source}[0]{image_source} eq 'none' || !$placed->{data};
            push @comments, [
                'image', $run, $index,
                points( $self->{llx} + $placed->{Tx} * $self->{unitvalue} ),
                points( $self->{lly} + $placed->{Ty} * $self->{unitvalue} ),
                points( $placed->{Sx} * $placed->{scale} ),
                points( $placed->{Sy} * $placed->{scale} ), ''
            ];
        }
        return $image->(@_);
    };
}

# Fictional patrons, out of surname order; one surname starts with an accent and one in
# lower case, which the collation sorts as letters.
my @patrons = (
    [ 'FICT-C04', 'Rui',   'Teixeira' ],
    [ 'FICT-C01', 'Lia',   'Ávila' ],
    [ 'FICT-C07', 'Caio',  'barros' ],
    [ 'FICT-C02', 'Ana',   'Moura' ],
    [ 'FICT-C06', 'Davi',  'Correia' ],
    [ 'FICT-C03', 'Eva',   'Nunes' ],
    [ 'FICT-C05', 'Ivo',   'Lemos' ],
);

my $front_xml = <<'XML';
<opt guide_box="0" guide_grid="0" page_side="F" units="MM">
  <barcode height_scale="0.012" llx="6" lly="2" text_print="0" type="CODE39" width_scale="0.5" />
  <images name="image_1" Dx="20" Ox="0" Oy="0" Tx="60" Ty="30">
    <data_source image_name="Logo ficticio" image_source="creator_images" />
  </images>
  <text>Nome: &lt;firstname&gt; &lt;surname&gt;</text>
  <text font="TR" font_size="9" llx="6" lly="44" text_alignment="L" />
  <text>Cartão &lt;cardnumber&gt;</text>
  <text font="HB" font_size="8" llx="6" lly="36.5" text_alignment="L" />
  <text>Biblioteca Fictícia</text>
  <text font="TI" font_size="7" llx="6" lly="28" text_alignment="L" />
</opt>
XML
my $back_xml = <<'XML';
<opt guide_box="0" guide_grid="0" page_side="B" units="POINT">
  <barcode height_scale="0.01" llx="20" lly="12" text_print="0" type="CODE39" width_scale="0.8" />
  <text>Se achar, devolva: &lt;cardnumber&gt;</text>
  <text font="H" font_size="7" llx="14" lly="120" text_alignment="L" />
</opt>
XML

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
# Every table's next id, since storing a patron touches several.
sub next_ids {
    my $statuses = $dbh->selectall_arrayref( 'SHOW TABLE STATUS', { Slice => {} } );
    return map { ( $_->{Name} => $_->{Auto_increment} ) } grep { defined $_->{Auto_increment} } @$statuses;
}
my %next = next_ids();
my ( %templates, %layouts, $image_id );
$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICA', 'Biblioteca Fictícia A')});
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, enrolmentperiod, category_type)
          VALUES ('FICC', 'Leitor fictício', 12, 'A')}
    );
    my @borrowernumbers;
    for my $made (@patrons) {
        my ( $cardnumber, $firstname, $surname ) = @$made;
        my $patron = Koha::Patron->new(
            {
                cardnumber   => $cardnumber,
                firstname    => $firstname,
                surname      => $surname,
                branchcode   => 'FICA',
                categorycode => 'FICC',
                dateenrolled => '2026-02-01',
                dateexpiry   => '2027-02-01',
            }
        )->store;
        push @borrowernumbers, $patron->borrowernumber;
        push @comments, [ 'patron', $patron->borrowernumber, $cardnumber, $firstname, $surname ];
    }

    my $logo = Graphics::Magick->new( size => '160x80' );
    $logo->Read('xc:white');
    $logo->Draw( primitive => 'rectangle', points => '10,10 150,70', fill => 'navy' );
    $logo->Set( magick => 'png' );
    my ($png) = $logo->ImageToBlob();
    $dbh->do( 'INSERT INTO creator_images (imagefile, image_name) VALUES (?, ?)', undef, $png, 'Logo ficticio' );
    $image_id = $dbh->last_insert_id( undef, undef, 'creator_images', 'image_id' );

    $templates{sheet} = C4::Patroncards::Template->new(
        profile_id    => 0,
        template_code => 'Folha ficticia 2x4',
        template_desc => '2 colunas, 4 linhas',
        page_width    => 210,
        page_height   => 297,
        label_width   => 86,
        label_height  => 54,
        top_margin    => 18,
        left_margin   => 12,
        cols          => 2,
        rows          => 4,
        col_gap       => 6,
        row_gap       => 4,
        units         => 'MM',
    )->save;
    $templates{printer} = C4::Patroncards::Template->new(
        profile_id    => 0,
        template_code => 'Impressora ficticia',
        template_desc => 'Um cartao por pagina',
        page_width    => 86,
        page_height   => 54,
        label_width   => 86,
        label_height  => 54,
        cols          => 1,
        rows          => 1,
        units         => 'MM',
    )->save;
    die 'templates not stored' if grep { $_ < 1 } values %templates;
    for my $layout ( [ front => 'Frente ficticia', $front_xml ], [ back => 'Verso ficticio', $back_xml ] ) {
        my ( $key, $name, $xml ) = @$layout;
        $dbh->do(
            q{INSERT INTO creator_layouts (layout_name, layout_xml, units, creator)
              VALUES (?, ?, 'POINT', 'Patroncards')}, undef, $name, $xml
        );
        $layouts{$key} = $dbh->last_insert_id( undef, undef, 'creator_layouts', 'layout_id' );
    }

    # A sheet of fronts from position 3, then a card printer with fronts and backs.
    print_run( 'sheet',   $templates{sheet},   $layouts{front}, undef,         3, \@borrowernumbers );
    print_run( 'printer', $templates{printer}, $layouts{front}, $layouts{back}, 1, [ @borrowernumbers[ 0 .. 2 ] ] );

    dump_table( 'creator_templates', 'template_id', [ sort { $a <=> $b } values %templates ] );
    dump_table( 'creator_layouts',   'layout_id',   [ sort { $a <=> $b } values %layouts ] );
    dump_table( 'creator_images',    'image_id',    [$image_id] );
    comment( "-- $_->[0]", @{$_}[ 1 .. $#$_ ] ) for @comments;
};
my $failure = $@;
$schema->storage->txn_rollback;
my %now = next_ids();
$dbh->do("ALTER TABLE `$_` AUTO_INCREMENT = $next{$_}") for grep { ( $now{$_} // 0 ) != $next{$_} } keys %next;
die $failure if $failure;

# `patroncards/create-pdf.pl` for `borrower_number`s with `order_by=surname`, recording what
# it places.
sub print_run {
    my ( $name, $template_id, $layout_id, $layout_back_id, $start_card, $borrowers ) = @_;
    local $run   = $name;
    local $index = 0;
    push @comments, [ 'run', $name, $template_id, $layout_id, $layout_back_id // '', $start_card, 'surname' ];
    my $pdf         = C4::Creators::PDF->new( InitVars => 0 );
    my $pc_template = C4::Patroncards::Template->retrieve( template_id => $template_id, profile_id => 1 );
    my $layout      = C4::Patroncards::Layout->retrieve( layout_id => $layout_id );
    my $layout_back = $layout_back_id ? C4::Patroncards::Layout->retrieve( layout_id => $layout_back_id ) : undef;
    $pdf->Compress(1);
    $pdf->Mbox( 0, 0, $pc_template->get_attr('page_width'), $pc_template->get_attr('page_height') );
    my ( undef, undef, $llx, $lly ) = $pc_template->get_label_position($start_card);
    my @items = map { { borrower_number => $_->borrowernumber } }
        Koha::Patrons->search( { borrowernumber => { -in => $borrowers } }, { order_by => ['surname'] } )->as_list;
    my $layout_xml      = XMLin( $layout->get_attr('layout_xml'), ForceArray => 1 );
    my $layout_back_xml = defined $layout_back ? XMLin( $layout_back->get_attr('layout_xml'), ForceArray => 1 ) : undef;
    my $page       = 0;
    my $cardscount = 0;
    my $new_page;

CARD_ITEMS:
    foreach my $item (@items) {
        my $back             = ( $cardscount % 2 == 1 ) && $layout_back_id;
        my $print_layout_xml = $back ? dclone($layout_back_xml) : dclone($layout_xml);
        $cardscount++;
        my $borrower_number = $item->{borrower_number};
        $print_layout_xml->{barcode}->[0]->{data} = Koha::Patrons->find($borrower_number)->cardnumber
            if $print_layout_xml->{barcode};
        my $patron_card = C4::Patroncards::Patroncard->new(
            batch_id        => 1,
            borrower_number => $borrower_number,
            llx             => $llx,
            lly             => $lly,
            height          => $pc_template->get_attr('label_height'),
            width           => $pc_template->get_attr('label_width'),
            layout          => $print_layout_xml,
            text_wrap_cols  => 30,
        );
        push @comments, [
            'card', $run, $index, $back ? 'B' : 'F', $borrower_number, $page,
            map { points($_) } $llx, $lly, $pc_template->get_attr('label_width'),
            $pc_template->get_attr('label_height')
        ];
        $patron_card->draw_barcode($pdf) if $print_layout_xml->{barcode};
        my $images = $print_layout_xml->{images};
        for my $card_image ( sort keys %{$images} ) {
            my $source = $images->{$card_image}{data_source}[0];
            next unless $source->{image_source} eq 'creator_images';
            my ($binary_data) = $dbh->selectrow_array( 'SELECT imagefile FROM creator_images WHERE image_name = ?',
                undef, $source->{image_name} );
            next unless $binary_data;
            my $image = Graphics::Magick->new;
            $image->BlobToImage($binary_data);
            my $alt_image = Graphics::Magick->new;
            $alt_image->BlobToImage($binary_data);
            $alt_image->Set( magick => 'jpg', quality => 100 );
            my $oversize_factor = 8;
            my $alt_width       = ceil( $image->Get('width') );
            my $alt_height      = ceil( $image->Get('height') );
            my $ratio           = $alt_width / $alt_height;
            my $display_height  = ceil( $images->{$card_image}{Dx} );
            my $display_width   = ceil( $ratio * $display_height );
            $image->Resize( width => $oversize_factor * $display_width, height => $oversize_factor * $display_height );
            $image->Set( magick => 'jpg', quality => 100 );
            $images->{$card_image}{scale}       = 1 / $oversize_factor;
            $images->{$card_image}{alt}{Sx}     = $oversize_factor * $alt_width;
            $images->{$card_image}{alt}{Sy}     = $oversize_factor * $alt_height;
            $images->{$card_image}{alt}{data}   = $alt_image->ImageToBlob();
            $images->{$card_image}{Sx}          = $oversize_factor * $display_width;
            $images->{$card_image}{Sy}          = $oversize_factor * $display_height;
            $images->{$card_image}{data}        = $image->ImageToBlob();
            $patron_card->draw_image($pdf);
        }
        $patron_card->draw_text($pdf);
        $index++;
        ( $llx, $lly, $new_page ) = $pc_template->get_next_label_pos();
        if ( ( $cardscount % 2 == 1 ) && $layout_back_id ) {
            $pdf->Page();
            $page++;
            redo CARD_ITEMS;
        }
        if ($new_page) {
            $pdf->Page();
            $page++;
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
    push @comments, [ 'pdf', $name, encode_base64( $bytes, '' ) ];
}

# Prints a table as a dump does: its definition, then the chosen rows, numbers bare and
# the image file in hexadecimal.
sub dump_table {
    my ( $table, $key, $ids ) = @_;
    my ( undef, $create ) = $dbh->selectrow_array("SHOW CREATE TABLE `$table`");
    say "$create;";
    return unless @$ids;
    my $sth = $dbh->prepare(
        "SELECT * FROM `$table` WHERE `$key` IN (" . join( ',', map {'?'} @$ids ) . ') ORDER BY 1' );
    $sth->execute(@$ids);
    my @types = map { $_ // 0 } @{ $sth->{TYPE} };
    my @numeric = map { my $type = $_; scalar grep { $type == $_ } ( -6, -5, 2, 3, 4, 5, 6, 7, 8 ) } @types;
    # MariaDB's driver gives text columns a binary type too, so the blob is named.
    my @binary = map { $_ eq 'imagefile' } @{ $sth->{NAME} };
    my @rows;
    while ( my $row = $sth->fetchrow_arrayref ) {
        push @rows, '(' . join( ',', map {
                  !defined $row->[$_] ? 'NULL'
                : $numeric[$_]        ? $row->[$_]
                : $binary[$_]         ? q{X'} . unpack( 'H*', $row->[$_] ) . q{'}
                :                       $dbh->quote( $row->[$_] )
        } 0 .. $#$row ) . ')';
    }
    say "INSERT INTO `$table` VALUES " . join( ',', @rows ) . ';';
}
