#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records how Koha counts on barcodes for several copies at once
# (docs/specs/catalog/item-batches.md, items 35 to 37, part c): `C4::Barcodes::next_value`
# for a set of barcodes, in the format the copy uses (`autoBarcode`) and in `OFF`, then the
# "Add multiple copies" loop of `cataloguing/additem.pl` over fictional Items, run here with
# Koha's own `next_value`, its `Koha::Items` search for a taken barcode and `Koha::Item`
# store, in the script's order (the script itself needs a signed-in browser session). It
# prints, tab-separated:
#   pref       name, value: the preference the count reads;
#   next       format, barcode, the next barcode (empty when Koha has none);
#   copynumber copy number, the copy number after Perl's `++`;
#   copies     scenario, starting barcode, copies asked, barcodes taken before (space
#              separated; stored in the case given);
#   copy       scenario, barcode, copy number: each Item stored, in order;
#   error      scenario, Koha's error (`no_next_barcode`).
# Everything runs inside one transaction that is undone at the end, and the next ids are
# put back to what they were, so the copy keeps none of it. Reindexing and background jobs
# are turned off in this process. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl item_batch_copies.pl' > koha-item-batch-copies-oracle.tsv`.
use Modern::Perl;
use utf8;
use C4::Barcodes;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use Koha::Database;
use Koha::Item;
use Koha::Items;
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

# The barcodes whose next one is recorded.
my @NEXT = (
    'ABC0099', '99', 'X-1', 'ABC', '2026-0009', '0', '9', '00', 'ab999', 'x9y19', '12a', 'FICT-C0009',
    'A-0999', '1-2-3', 'LV 0099',
);
# Copy numbers counted on by `$copynumber++` when made of digits.
my @COPY_NUMBERS = ( '1', '09', '099', '9', '0' );
# Name, starting barcode, copies, barcodes taken before, starting copy number.
my @SCENARIOS = (
    [ 'none taken',            'FICT-C0099', 3, [],                             '1' ],
    [ 'one taken',             'FICT-C0199', 3, ['FICT-C0200'],                 '09' ],
    [ 'start taken',           'FICT-C0299', 2, ['FICT-C0299'],                 '' ],
    [ 'taken in another case', 'FICT-C0399', 3, [ 'fict-c0399', 'Fict-C0401' ], '' ],
    [ 'nines widen',           'FICT-C9',    2, [],                             '' ],
    [ 'no number',             'FICT-CX',    2, [],                             '' ],
);

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my @counted = qw( biblio biblioitems biblio_metadata items action_logs zebraqueue background_jobs );
my %next = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    $status && defined $status->{Auto_increment} ? ( $_ => $status->{Auto_increment} ) : ()
} @counted;

say join "\t", 'pref', 'autoBarcode', C4::Context->preference('autoBarcode') // '';

{
    # `parse` complains about a barcode without digits; the empty answer says it.
    local $SIG{__WARN__} = sub { };
    for my $format ( C4::Context->preference('autoBarcode'), 'OFF' ) {
        my $barcodes = C4::Barcodes->new($format);
        for my $barcode (@NEXT) {
            say join "\t", 'next', $format, $barcode, $barcodes->next_value($barcode) // '';
        }
    }
}
for my $copy (@COPY_NUMBERS) {
    my $after = $copy;
    $after++ if $after =~ m/^\d+$/;
    say join "\t", 'copynumber', $copy, $after;
}

$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICA', 'Ficticia A')});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICL', 'Livro ficticio')});
    local $SIG{__WARN__} = sub { };
    for my $scenario (@SCENARIOS) {
        my ( $name, $start, $copies, $taken, $first_copy ) = @$scenario;
        my $marc = MARC::Record->new;
        $marc->append_fields( MARC::Field->new( '245', '0', '0', a => "Registro ficticio ($name)" ) );
        my ($biblionumber) = AddBiblio( $marc, '' );
        my %fields = (
            biblionumber    => $biblionumber,
            homebranch      => 'FICA',
            holdingbranch   => 'FICA',
            itype           => 'FICL',
            dateaccessioned => '2025-01-15',
        );
        Koha::Item->new( { %fields, barcode => $_ } )->store for @$taken;
        say join "\t", 'copies', $name, $start, $copies, join( ' ', @$taken );

        # cataloguing/additem.pl, "Add multiple copies", with the form's barcode and copy
        # number in place of the posted Item.
        my $copynumber = $first_copy;
        my $oldbarcode = $start;
        my $barcodeobj = C4::Barcodes->new;
        my $testbarcode = $barcodeobj ? $barcodeobj->next_value($oldbarcode) : undef;
        if ( $oldbarcode && !$testbarcode ) {
            say join "\t", 'error', $name, 'no_next_barcode';
            next;
        }
        my $barcodevalue = $oldbarcode;
        my $exist_itemnumber;
        for ( my $i = 0 ; $i < $copies ; ) {
            die "too many tries\n" if $i > 1000;
            $barcodevalue = $barcodeobj->next_value($oldbarcode) if ( $i > 0 || $exist_itemnumber );
            $exist_itemnumber = Koha::Items->search( { barcode => $barcodevalue } )->count;
            if ( !$exist_itemnumber ) {
                my %item = ( %fields, barcode => $barcodevalue );
                $item{copynumber} = $copynumber if $copynumber;
                my $stored = Koha::Item->new( \%item )->store;
                say join "\t", 'copy', $name, $stored->barcode, $stored->copynumber // '';
                $i++;
                $copynumber++ if ( $copynumber && $copynumber =~ m/^\d+$/ );
            }
            $oldbarcode = $barcodevalue;
        }
    }
};
my $failed = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for sort keys %next;
die $failed if $failed;
