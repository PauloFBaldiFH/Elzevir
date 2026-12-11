#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's batch change of Item notes on fictional records
# (docs/specs/catalog/item-batches.md, item 21, part a3). For each scenario the script makes
# a fictional record with Items whose public note (`itemnotes`, 952$z) and staff note
# (`itemnotes_nonpublic`, 952$x) differ, and runs `Koha::Items::batch_update` on them the
# way `tools/batchMod.pl` asks for each note: a value sets it, a ticked "blank" empties it,
# and "Add to the end" is the regular expression `$` replaced by a space and the text. It
# prints, tab-separated:
#   marcxml   the record and its Items before any change, as Koha exports them, one line
#             (a line break inside a value is written `&#10;`);
#   change    scenario, column, `set`, `clear` or `append`, the text (without the space);
#   item      scenario, barcode, 1 when batch_update counted it modified, then itemnotes and
#             itemnotes_nonpublic after the change (`\N` for NULL, a line break `\n`);
#   result    scenario, modified_fields, errors.
# Everything runs inside one transaction that is undone at the end, and the next ids are
# put back to what they were, so the copy keeps none of it. Reindexing and background jobs
# are turned off in this process, so nothing leaves the transaction. Run it on the disposable
# oracle only, with
# `koha-shell library -c 'perl item_batch_notes.pl' > koha-item-notes-oracle.tsv`.
use Modern::Perl;
use utf8;
use C4::Biblio qw( AddBiblio );
use C4::Context;
use Koha::Biblios;
use Koha::Database;
use Koha::Item;
use Koha::Items;
use MARC::Field;
use MARC::Record;

binmode STDOUT, ':encoding(UTF-8)';

{
    no warnings qw( redefine once );
    # Nothing may leave the transaction: no search index update, no queued job.
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}

my @NOTES = qw( itemnotes itemnotes_nonpublic );
my %BASE  = ( homebranch => 'FICA', holdingbranch => 'FICA', itype => 'FICL', dateaccessioned => '2025-01-15' );

# Name; each note's change as [ column, kind, text ]; the Items as [ barcode, public, staff ].
my @scenarios = (
    [
        'append',
        [ [ itemnotes => append => 'revisado' ], [ itemnotes_nonpublic => append => 'conferir' ] ],
        [
            [ 'FICT-A01', 'Exemplar autografado', 'Doação de 2025' ],
            # Empty and "0" are false in Perl: batch_update leaves them.
            [ 'FICT-A02', '',                     undef ],
            [ 'FICT-A03', '0',                    '0' ],
            # `$` matches before a final line break.
            [ 'FICT-A04', "linha 1\nlinha 2\n",   undef ],
            [ 'FICT-A05', undef,                  'Capa solta' ],
        ],
    ],
    [
        'set',
        [ [ itemnotes => set => 'Nota pública nova' ], [ itemnotes_nonpublic => set => 'Nota interna nova' ] ],
        [
            [ 'FICT-E01', 'Exemplar autografado', 'Doação de 2025' ],
            [ 'FICT-E02', undef,                  undef ],
            # Already holds both texts: unchanged.
            [ 'FICT-E03', 'Nota pública nova',    'Nota interna nova' ],
        ],
    ],
    [
        'clear',
        [ [ itemnotes => clear => '' ], [ itemnotes_nonpublic => clear => '' ] ],
        [
            [ 'FICT-L01', 'Exemplar autografado', 'Doação de 2025' ],
            # Nothing to clear: unchanged.
            [ 'FICT-L02', undef,                  undef ],
            # An empty text is not NULL to Koha.
            [ 'FICT-L03', '',                     undef ],
        ],
    ],
);

# A value as the recording writes it.
sub shown {
    my ($value) = @_;
    return '\N' unless defined $value;
    $value =~ s/\n/\\n/g;
    return $value;
}

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
# The undone rows still move the counters: they are put back as they were.
my @counted = qw(biblio biblioitems biblio_metadata items action_logs zebraqueue background_jobs);
my %next    = map {
    my $status = $dbh->selectrow_hashref( 'SHOW TABLE STATUS LIKE ?', undef, $_ );
    ( $_ => $status->{Auto_increment} )
} @counted;
$schema->storage->txn_begin;
eval {
    $dbh->do(q{INSERT INTO branches (branchcode, branchname) VALUES ('FICA', 'Ficticia A')});
    $dbh->do(q{INSERT INTO itemtypes (itemtype, description) VALUES ('FICL', 'Livro ficticio')});
    my %made;
    for my $scenario (@scenarios) {
        my ( $name, undef, $items ) = @$scenario;
        my $record = MARC::Record->new;
        $record->append_fields( MARC::Field->new( '245', '0', '0', a => "Registro ficticio das notas ($name)" ) );
        my ($biblionumber) = AddBiblio( $record, '' );
        for my $item (@$items) {
            my ( $barcode, $public, $staff ) = @$item;
            my $stored = Koha::Item->new(
                {
                    biblionumber        => $biblionumber,
                    barcode             => $barcode,
                    itemnotes           => $public,
                    itemnotes_nonpublic => $staff,
                    %BASE
                }
            )->store;
            $made{$barcode} = $stored->itemnumber;
        }
        my $xml = Koha::Biblios->find($biblionumber)->metadata_record( { embed_items => 1 } )
            ->as_xml_record('MARC21');
        $xml =~ s/<\?xml[^>]*\?>//;
        $xml =~ s/>\s+</></g;
        # A line break inside a value stays one; the ones inside tags are spaces.
        $xml =~ s{>([^<]*)<}{ ( my $text = $1 ) =~ s/\n/&#10;/g; ">$text<" }ge;
        $xml =~ s/\s*\n\s*/ /g;
        $xml =~ s/^\s+|\s+$//g;
        say join "\t", 'marcxml', $xml;
    }
    for my $scenario (@scenarios) {
        my ( $name, $changes, $items ) = @$scenario;
        my ( %new_values, %regex_mod );
        for my $change (@$changes) {
            my ( $column, $kind, $text ) = @$change;
            say join "\t", 'change', $name, $column, $kind, $text;
            if ( $kind eq 'set' ) {
                $new_values{$column} = $text;
            } elsif ( $kind eq 'clear' ) {
                $new_values{$column} = undef;
            } else {
                # tools/batchMod.pl: `_regex_search`, `_regex_replace`, `_regex_modifiers`.
                $regex_mod{$column} = { search => '$', replace => " $text", modifiers => '' };
            }
        }
        my @itemnumbers = map { $made{ $_->[0] } } @$items;
        my ($report) = Koha::Items->search( { itemnumber => { -in => \@itemnumbers } } )
            ->batch_update( { new_values => \%new_values, regex_mod => \%regex_mod } );
        my %modified = map { $_ => 1 } @{ $report->{modified_itemnumbers} };
        for my $item (@$items) {
            my $stored = Koha::Items->find( $made{ $item->[0] } );
            say join "\t", 'item', $name, $stored->barcode, $modified{ $stored->itemnumber } ? 1 : 0,
                map { shown( $stored->$_ ) } @NOTES;
        }
        say join "\t", 'result', $name, $report->{modified_fields} // 0, scalar @{ $report->{errors} };
    }
};
my $failed = $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for @counted;
die $failed if $failed;
