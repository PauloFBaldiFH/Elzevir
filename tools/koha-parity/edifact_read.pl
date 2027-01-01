#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# What Koha's own reader of EDIFACT (Koha::Edifact) takes from files, one value a line:
# file, message, line (0 for the message itself), what, value. It reads the files named and
# writes nothing but this: no database, no network, no message sent.
#
#   perl tools/koha-parity/edifact_read.pl reference/koha FILE... > koha-edifact-oracle.tsv
use strict;
use warnings;
use File::Basename qw( basename );

# Modules the reader loads and the values below do not use.
BEGIN {
    for my $module (qw( File/Slurp MARC/Record MARC/Field )) {
        $INC{"$module.pm"} ||= __FILE__;
    }
    no strict 'refs';
    *{'File::Slurp::import'} = sub { *{'Koha::Edifact::read_file'} = sub { die } };
}
my $koha;
BEGIN { $koha = shift @ARGV or die "usage: $0 KOHA FILE...\n"; unshift @INC, $koha; }
use Koha::Edifact;

binmode STDOUT, ':encoding(UTF-8)';
my ( $file, $number, $at );

sub say_of {
    my ( $what, $value ) = @_;
    return unless defined $value && $value ne q{};
    print join( "\t", $file, $number, $at, $what, $value ), "\n";
    return;
}

print "# Koha 26.05.06, tools/koha-parity/edifact_read.pl\nfile\tmessage\tline\twhat\tvalue\n";
for my $path (@ARGV) {
    $file = basename($path);
    open my $in, '<:encoding(UTF-8)', $path or die "$path: $!";
    my $text = do { local $/; <$in> };
    $text =~ s/[\r\n]//g;
    my $read = Koha::Edifact->new( { transmission => $text } );
    ( $number, $at ) = ( 0, 0 );
    say_of( $_, $read->interchange_header($_) ) for qw( interchange_control_reference application_reference );
    for my $message ( @{ $read->message_array } ) {
        ++$number;
        $at = 0;
        say_of( 'type',     $message->message_type );
        say_of( 'code',     $message->message_code );
        say_of( 'number',   $message->docmsg_number );
        say_of( 'date',     $message->message_date );
        say_of( 'tax_date', $message->tax_point_date );
        say_of( 'expires',  $message->expiry_date );
        say_of( 'buyer',    $message->buyer_ean );
        say_of( 'supplier', $message->supplier_ean );
        say_of( 'order',    $message->purchase_order_number );
        say_of( 'delivery', $message->shipment_charge );
        for my $line ( @{ $message->lineitems } ) {
            ++$at;
            say_of( 'line',         $line->line_item_number );
            say_of( 'action',       $line->{action_notification} );
            say_of( 'product',      $line->item_number_id );
            say_of( 'also',         join q{ }, map { $_->{item_number} } @{ $line->additional_product_ids } );
            my $about = $line->item_description;
            say_of( "about.$_", $about->{$_} ) for sort keys %{$about};
            say_of( 'quantity',     $line->quantity );
            say_of( 'invoiced',     $line->quantity_invoiced );
            say_of( 'available',    $line->{availability_date} );
            for my $copy ( 0 .. $line->number_of_girs - 1 ) {
                for my $fact (qw( copy barcode branch fund_allocation sequence_code stock_category
                    shelfmark copy_value library_rotation_plan )) {
                    say_of( "copy.$copy.$fact", $line->girfield( $fact, $copy ) );
                }
            }
            say_of( 'note',          $line->free_text );
            say_of( 'internal',      $line->internal_notes );
            say_of( 'line_text',     $line->orderline_free_text );
            say_of( 'line_code',     $line->{coded_orderline_text}->{code} );
            say_of( 'line_list',     $line->{coded_orderline_text}->{table} );
            say_of( 'net',           $line->price_net );
            say_of( 'gross',         $line->price_gross );
            say_of( 'information',   $line->price_info );
            say_of( 'amount',        $line->amt_lineitem );
            say_of( 'discount',      $line->amt_discount );
            say_of( 'tax',           $line->amt_taxoncharge );
            say_of( 'quote',         $line->reference );
            say_of( 'order_line',    $line->ordernumber );
            say_of( 'supplier_line', $line->orderline_reference_number );
        }
    }
}
