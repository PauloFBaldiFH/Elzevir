#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records where Koha puts each label of fictional label and card templates
# (docs/specs/catalog/labels.md, items 27 to 31 and section 4). The templates and printer
# profiles are stored by Koha's own code (`C4::Labels::Template->new(...)->save` and the
# Patroncards and Profile counterparts, as `labels/label-edit-template.pl` and
# `label-edit-profile.pl` store them), in centimetres, millimetres, inches, points and
# agates, with and without offset and creep. The script prints the rows the switch reads,
# in the shape of a dump (`SHOW CREATE TABLE` and one `INSERT` per table, holding only the
# fictional rows), then one comment line per label position, tab-separated:
#   -- position  template_id  position  row  column  x  y  width  height
# where x and y are the label's top-left corner from the page's top-left corner, and every
# length is in PostScript points as Koha computes it: the template retrieved as
# `labels/label-create-pdf.pl` and `patroncards/create-pdf.pl` retrieve it (`profile_id =>
# 1`, so the profile is applied), `get_label_position` for the position, and y turned from
# Koha's lower-left corner into a top edge (page_height - lly - label_height).
# Everything runs inside one transaction that is undone at the end, and the next ids are
# put back exactly where they were, so the copy keeps none of it. Run it on the disposable
# oracle only, with
# `koha-shell library -c 'perl print_positions.pl' > koha-print-positions-oracle.sql`.
use Modern::Perl;
use C4::Context;
use C4::Labels::Profile;
use C4::Labels::Template;
use C4::Patroncards::Profile;
use C4::Patroncards::Template;
use Koha::Database;

binmode STDOUT, ':encoding(UTF-8)';

# name, creator, units, page width and height, label width and height, top and left
# padding, top and left margins, columns, rows, column and row gaps, then the profile (or
# undef): name, tray, offset across and down, creep across and down, units.
my @templates = (
    [
        'Lombada ficticia', 'Labels', 'CM', 21.1, 29.8, 3.8, 2.12, 0.2, 1.4, 2.03, 0.4, 5, 13,
        0.3, 0.01, undef
    ],
    [
        'Registro ficticio', 'Labels', 'MM', 210, 297, 38.1, 21.2, 0, 0, 10.7, 4.7, 5, 13, 2.5,
        0, [ 'Laser ficticia', 'Bandeja 2', 1.5, -0.75, 0.2, 0.1, 'MM' ]
    ],
    [
        'Endereco ficticio', 'Labels', 'INCH', 8.5, 11, 2.625, 1, 0.05, 0.1, 0.5, 0.1875, 3,
        10, 0.125, 0, [ 'Jato ficticio', 'Bypass', 0.05, 0.02, 0, 0.004, 'INCH' ]
    ],
    [
        'Pontos ficticios', 'Labels', 'POINT', 612, 792, 189.5, 72.25, 4.5, 9, 36.75, 13.5, 3,
        10, 8.75, 0.5, [ 'Pontos ajustada', 'Bypass', 2.5, -1.5, 0.5, 0.25, 'POINT' ]
    ],
    [
        'Agatas ficticias', 'Labels', 'AGATE', 117.6, 154, 28, 14, 0, 0, 7, 7.7, 4, 10, 1.4, 0,
        [ 'Agatas ajustada', 'Bypass', 1, 0.5, 0.1, 0, 'AGATE' ]
    ],
    [
        'Carteirinha ficticia', 'Patroncards', 'CM', 21, 29.7, 8.56, 5.4, 0.4, 0.4, 0.75, 1.44,
        2, 5, 1, 0.3, [ 'Cartoes ficticia', 'Bandeja 1', -0.2, 0.15, 0, 0, 'CM' ]
    ],
);

my $schema  = Koha::Database->schema;
my $dbh     = C4::Context->dbh;
my @counted = qw(creator_templates printers_profile);
my %next    = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
my ( @template_ids, @profile_ids, @positions );
$schema->storage->txn_begin;
eval {
    for my $scenario (@templates) {
        my (
            $name, $creator, $units, $page_width, $page_height, $label_width, $label_height,
            $top_text, $left_text, $top_margin, $left_margin, $cols, $rows, $col_gap, $row_gap,
            $profile
        ) = @$scenario;
        my ( $template_class, $profile_class ) =
            $creator eq 'Labels'
            ? ( 'C4::Labels::Template', 'C4::Labels::Profile' )
            : ( 'C4::Patroncards::Template', 'C4::Patroncards::Profile' );
        my $profile_id = 0;
        if ($profile) {
            my ( $printer, $bin, $offset_horz, $offset_vert, $creep_horz, $creep_vert, $profile_units ) =
                @$profile;
            $profile_id = $profile_class->new(
                printer_name => $printer,
                paper_bin    => $bin,
                offset_horz  => $offset_horz,
                offset_vert  => $offset_vert,
                creep_horz   => $creep_horz,
                creep_vert   => $creep_vert,
                units        => $profile_units,
            )->save;
            die "profile $printer not stored" if $profile_id < 1;
            push @profile_ids, $profile_id;
        }
        my $template_id = $template_class->new(
            profile_id       => $profile_id,
            template_code    => $name,
            template_desc    => "$cols colunas, $rows linhas",
            page_width       => $page_width,
            page_height      => $page_height,
            label_width      => $label_width,
            label_height     => $label_height,
            top_text_margin  => $top_text,
            left_text_margin => $left_text,
            top_margin       => $top_margin,
            left_margin      => $left_margin,
            cols             => $cols,
            rows             => $rows,
            col_gap          => $col_gap,
            row_gap          => $row_gap,
            units            => $units,
        )->save;
        die "template $name not stored" if $template_id < 1;
        push @template_ids, $template_id;
        # The edit page links the profile back to its template.
        $dbh->do( 'UPDATE printers_profile SET template_id = ? WHERE profile_id = ?', undef, $template_id, $profile_id )
            if $profile_id;

        my $template = $template_class->retrieve( template_id => $template_id, profile_id => 1 );
        my ( $page, $width, $height ) = map { $template->get_attr($_) } qw(page_height label_width label_height);
        for my $position ( 1 .. $cols * $rows ) {
            my ( $row, $column, $llx, $lly ) = $template->get_label_position($position);
            push @positions, join "\t", '-- position', $template_id, $position, $row, $column,
                map { sprintf '%.9f', $_ } $llx, $page - $lly - $height, $width, $height;
        }
    }
    dump_table( 'printers_profile',  'profile_id', \@profile_ids );
    dump_table( 'creator_templates', 'template_id', \@template_ids );
    say for @positions;
};
my $failure = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failure if $failure;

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
