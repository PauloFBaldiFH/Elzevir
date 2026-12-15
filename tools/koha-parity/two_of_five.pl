#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's Industrial 2 of 5 and COOP 2 of 5 (docs/specs/catalog/labels.md, items 73
# and 78, part f2): the patterns `GD::Barcode` gives fictional numbers of 1 to 20 digits and
# its refusals, the barcode block `C4::Labels::Label::create_label` places on a fictional
# labels template for a fictional barcode range in a layout of each symbology, and the
# barcode block `C4::Patroncards::Patroncard::draw_barcode` places on a fictional cards
# template with a card layout of each symbology, with what both hand `PDF::Reuse::Barcode`.
# The output reads as a dump: the templates and layouts as `creator_templates` and
# `creator_layouts` rows, then comment lines, tab-separated, lengths in PDF points from the
# page's bottom left corner:
#   -- pattern  type  data  pattern                 (`GD::Barcode::<type>->barcode`)
#   -- refused  type  data  error                   (`$GD::Barcode::<type>::errStr`)
#   -- label    layout  index  page  llx  lly  width  height
#   -- barcode  layout  index  llx  lly  width  y_scale  data   (the block create_label asks for)
#   -- card     layout  index  page  llx  lly  width  height
#   -- cardbar  layout  index  llx  lly  width  y_scale  data   (the block draw_barcode asks for)
#   -- reuse    layout  index  type  x  y  xSize  ySize  pattern  (what PDF::Reuse::Barcode draws)
# Nothing in it is a patron or an Item: the label range prints numbers as Koha prints a
# range, and the cards get fictional card numbers. Everything runs inside one transaction
# that is undone at the end, and the next ids are put back as they were. Run it on the
# disposable oracle only, with
# `koha-shell library -c 'perl two_of_five.pl' > koha-two-of-five-oracle.sql`.
use Modern::Perl;
use utf8;
use C4::Context;
use C4::Creators::PDF;
use C4::Labels::Label;
use C4::Labels::Layout;
use C4::Labels::Template;
use C4::Patroncards::Layout;
use C4::Patroncards::Patroncard;
use C4::Patroncards::Template;
use GD::Barcode::COOP2of5;
use GD::Barcode::Industrial2of5;
use Koha::Database;
use PDF::Reuse::Barcode;
use Storable    qw( dclone );
use XML::Simple qw( XMLin );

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

# What is being drawn: the layout and the label's or card's index.
our ( $layout_now, $index ) = ( 0, 0 );
our @comments;

my %GD = ( Industrial2of5 => 'GD::Barcode::Industrial2of5', COOP2of5 => 'GD::Barcode::COOP2of5' );

{
    no warnings qw( redefine once );
    no strict 'refs';
    for my $type ( sort keys %GD ) {
        my $drawn = \&{"PDF::Reuse::Barcode::$type"};
        *{"PDF::Reuse::Barcode::$type"} = sub {
            my %params = @_;
            my $pattern = $GD{$type}->new( $params{value} )->barcode();
            push @comments, [
                'reuse', $layout_now, $index, $type, map( { points($_) } @params{qw(x y xSize ySize)} ),
                $pattern
            ];
            return $drawn->(@_);
        };
    }
    my $label_barcode = \&C4::Labels::Label::barcode;
    *C4::Labels::Label::barcode = sub {
        my ( $self, %params ) = @_;
        push @comments, [
            'barcode', $layout_now, $index, map( { points($_) } @params{qw(llx lly width y_scale_factor)} ),
            $self->{barcode}
        ];
        return $label_barcode->(@_);
    };
    my $card_barcode = \&C4::Patroncards::Patroncard::_draw_barcode;
    *C4::Patroncards::Patroncard::_draw_barcode = sub {
        my ( $self, %params ) = @_;
        push @comments, [
            'cardbar', $layout_now, $index, map( { points($_) } @params{qw(llx lly width y_scale_factor)} ),
            $params{barcode_data}
        ];
        return $card_barcode->(@_);
    };
}

# Patterns: the first 1 to 20 digits of a fictional number, every digit, and refusals.
my $digits = '31415926535897932384';
for my $type ( sort keys %GD ) {
    for my $data ( ( map { substr $digits, 0, $_ } 1 .. 20 ), '0123456789', '0', '00000' ) {
        my $made = $GD{$type}->new($data) or die "$type refused $data";
        push @comments, [ 'pattern', $type, $data, $made->barcode() ];
    }
    for my $data ( '12a4', '1 2', '-5', '1.5', "\x{663}" ) {
        no strict 'refs';
        my $made = $GD{$type}->new($data);
        push @comments, [ 'refused', $type, $data, defined $made ? '' : ${"$GD{$type}::errStr"} ];
    }
}

# The fictional range: numbers of different lengths, as the range form pads them.
my @range = ( '7', '0042', '12345678', '00000098765', $digits );

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(creator_templates creator_layouts);
my %next    = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
my ( @templates, @layouts );
$schema->storage->txn_begin;
eval {
    my $labels = C4::Labels::Template->new(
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
    die 'labels template not stored' if $labels < 1;
    push @templates, $labels;
    for my $made ( [ 'Ficticio Industrial', 'INDUSTRIAL2OF5', 0.8 ], [ 'Ficticio COOP', 'COOP2OF5', 0.6 ] ) {
        my ( $name, $type, $width ) = @$made;
        my $layout_id = C4::Labels::Layout->new(
            layout_name   => $name,
            printing_type => 'BAR',
            barcode_type  => $type,
            font          => 'TR',
            font_size     => 10,
            text_justify  => 'L',
            oblique_title => 0,
            format_string => 'barcode',
            scale_width   => $width,
            scale_height  => 0.01,
            guidebox      => 0,
            callnum_split => 0,
            units         => 'POINT',
            start_label   => 1,
        )->save;
        die "layout $name not stored" if $layout_id < 1;
        push @layouts, $layout_id;
        print_range( $labels, $layout_id );
    }

    my $cards = C4::Patroncards::Template->new(
        profile_id    => 0,
        template_code => 'Cartoes ficticios 2x4',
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
    die 'cards template not stored' if $cards < 1;
    push @templates, $cards;
    for my $made (
        [ 'Carteirinha Industrial', 'INDUSTRIAL2OF5', 'MM',    6,  4,  '0.8', '0.012' ],
        [ 'Carteirinha COOP',       'COOP2OF5',       'POINT', 20, 12, '0.6', '0.01' ],
    ) {
        my ( $name, $type, $units, $llx, $lly, $width, $height ) = @$made;
        my $xml = <<"XML";
<opt guide_box="0" guide_grid="0" page_side="F" units="$units">
  <barcode height_scale="$height" llx="$llx" lly="$lly" text_print="1" type="$type" width_scale="$width" />
</opt>
XML
        $dbh->do(
            q{INSERT INTO creator_layouts (layout_name, layout_xml, units, creator)
              VALUES (?, ?, 'POINT', 'Patroncards')}, undef, $name, $xml
        );
        my $layout_id = $dbh->last_insert_id( undef, undef, 'creator_layouts', 'layout_id' );
        push @layouts, $layout_id;
        print_cards( $cards, $layout_id );
    }

    dump_table( 'creator_templates', 'template_id', \@templates );
    dump_table( 'creator_layouts',   'layout_id',   \@layouts );
    comment( "-- $_->[0]", @{$_}[ 1 .. $#$_ ] ) for @comments;
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;

# `labels/label-create-pdf.pl` for a range (its `from`/`to` branch, the number set as the
# label's barcode), recording what it places.
sub print_range {
    my ( $template_id, $layout_id ) = @_;
    local $layout_now = $layout_id;
    local $index      = 0;
    my $pdf      = C4::Creators::PDF->new( InitVars => 0 );
    my $template = C4::Labels::Template->retrieve( template_id => $template_id, profile_id => 1 );
    my $layout   = C4::Labels::Layout->retrieve( layout_id => $layout_id );
    my $attr     = sub { $template->get_attr( $_[0] ) };
    $pdf->Mbox( 0, 0, $attr->('page_width'), $attr->('page_height') );
    my ( undef, $col_count, $llx, $lly ) = $template->get_label_position(1);
    for my $number (@range) {
        my $label = C4::Labels::Label->new(
            item_number      => $number,
            llx              => $llx,
            lly              => $lly,
            width            => $attr->('label_width'),
            height           => $attr->('label_height'),
            top_text_margin  => $attr->('top_text_margin'),
            left_text_margin => $attr->('left_text_margin'),
            barcode_type     => $layout->get_attr('barcode_type'),
            printing_type    => $layout->get_attr('printing_type'),
            guidebox         => 0,
            oblique_title    => 0,
            font             => $layout->get_attr('font'),
            font_size        => $layout->get_attr('font_size'),
            scale_width      => $layout->get_attr('scale_width'),
            scale_height     => $layout->get_attr('scale_height'),
            callnum_split    => 0,
            justify          => $layout->get_attr('text_justify'),
            format_string    => $layout->get_attr('format_string'),
            text_wrap_cols   => 30,
        );
        $label->{barcode} = $number;
        push @comments, [ 'label', $layout_id, $index, 0, map { points($_) } $llx, $lly,
            $attr->('label_width'), $attr->('label_height') ];
        $label->create_label();
        $index++;
        # Five numbers fit the first two rows of three columns.
        if ( $col_count < $attr->('cols') ) {
            $llx += $attr->('label_width') + $attr->('col_gap');
            $col_count++;
        } else {
            $llx = $attr->('left_margin');
            $lly -= $attr->('row_gap') + $attr->('label_height');
            $col_count = 1;
        }
    }
    finished($pdf);
}

# `patroncards/create-pdf.pl`'s loop for fictional card numbers on fronts only, recording
# what `draw_barcode` places.
sub print_cards {
    my ( $template_id, $layout_id ) = @_;
    local $layout_now = $layout_id;
    local $index      = 0;
    my $pdf         = C4::Creators::PDF->new( InitVars => 0 );
    my $pc_template = C4::Patroncards::Template->retrieve( template_id => $template_id, profile_id => 1 );
    my $layout      = C4::Patroncards::Layout->retrieve( layout_id => $layout_id );
    $pdf->Mbox( 0, 0, $pc_template->get_attr('page_width'), $pc_template->get_attr('page_height') );
    my ( undef, undef, $llx, $lly ) = $pc_template->get_label_position(1);
    my $layout_xml = XMLin( $layout->get_attr('layout_xml'), ForceArray => 1 );
    for my $card_number ( '2026', '000123', '9876543210', $digits ) {
        my $print_layout_xml = dclone($layout_xml);
        $print_layout_xml->{barcode}->[0]->{data} = $card_number;
        my $patron_card = C4::Patroncards::Patroncard->new(
            batch_id        => 1,
            borrower_number => 0,
            llx             => $llx,
            lly             => $lly,
            height          => $pc_template->get_attr('label_height'),
            width           => $pc_template->get_attr('label_width'),
            layout          => $print_layout_xml,
            text_wrap_cols  => 30,
        );
        push @comments, [
            'card', $layout_id, $index, 0, map { points($_) } $llx, $lly,
            $pc_template->get_attr('label_width'), $pc_template->get_attr('label_height')
        ];
        $patron_card->draw_barcode($pdf);
        $index++;
        ( $llx, $lly ) = $pc_template->get_next_label_pos();
    }
    finished($pdf);
}

# `End` prints the document on STDOUT; nothing reads it, so it is thrown away.
sub finished {
    my ($pdf) = @_;
    my $bytes = '';
    open my $saved, '>&', \*STDOUT or die "STDOUT: $!";
    close STDOUT;
    open STDOUT, '>:raw', \$bytes or die "buffer: $!";
    $pdf->End();
    close STDOUT;
    open STDOUT, '>&', $saved or die "STDOUT: $!";
    binmode STDOUT, ':encoding(UTF-8)';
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
