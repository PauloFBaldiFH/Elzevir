#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha keeps of its electronic resources, for the switch to Elzevir (ADR 0044;
# docs/specs/acquisitions/electronic-resources.md, section 11):
#
# - `value`: the words of the lists of authorised values that the module uses;
# - `row`: every row of the `erm_*` tables after the pages' own classes wrote two agreements with
#   periods, licences, people, a document and a relation, two packages, the list of titles of a file
#   and next month's, and three usage reports, the last with a month that changed;
# - `kbart`: what the job of the file of titles said it did, each time;
# - `usage`: what a report by title of the module adds up for each month.
#
# Every number of a row is written as the place it was first seen in (`vendor_id=#1`), so the
# recording does not depend on what the copy already had. Everything is written inside one
# transaction that is undone at the end; only the next ids move on. The names are invented, no index
# is updated, no job is queued, nothing is sent and nothing is read from the network. Run it on the
# disposable oracle only, with `koha-shell <instance> -c "perl <this file>"`.
use Modern::Perl;
use utf8;
use C4::Context;
use Koha::Acquisition::Booksellers;
use Koha::BackgroundJob::ImportKBARTFile;
use Koha::Database;
use Koha::ERM::Agreement;
use Koha::ERM::Agreements;
use Koha::ERM::EHoldings::Package;
use Koha::ERM::EUsage::CounterFile;
use Koha::ERM::EUsage::UsageDataProvider;
use Koha::ERM::License;
use Koha::Patron;

binmode STDOUT, ':encoding(UTF-8)';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my $code   = 'FICTERM';

{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue = sub { return };
}

# The places of the numbers, by the column that owns them.
my %owner = (
    related_agreement_id => 'agreement_id', user_id => 'borrowernumber',
    usage_data_provider_id => 'erm_usage_data_provider_id', counter_files_id => 'erm_counter_files_id',
    biblio_id => 'biblionumber', vendor_id => 'vendor_id',
);
my ( %place, %next );
my $placed = sub {
    my ( $table, $column, $number ) = @_;
    my $owner = $owner{$column} // $column;
    # The titles of a package and those of the usage are not the same titles.
    $owner = "usage $owner" if $table =~ /^erm_usage_/ && $owner =~ /^(title|platform|database|item)_id$/;
    $place{$owner}{$number} //= ++$next{$owner};
    return "#$place{$owner}{$number}";
};
my $said = sub {
    my ($value) = @_;
    return 'NULL' unless defined $value;
    $value =~ s/\\/\\\\/g;
    $value =~ s/\n/\\n/g;
    $value =~ s/\r/\\r/g;
    $value =~ s/\t/\\t/g;
    return $value;
};
# Columns that hold the day of the recording, whatever is recorded.
my %skipped = map { $_ => 1 } qw( created_on uploaded_on date_uploaded importdate );
my %held;
my $rows = sub {
    my ( $step, @tables ) = @_;
    for my $table (@tables) {
        my $columns = $dbh->selectcol_arrayref("SHOW COLUMNS FROM $table");
        my $all = $dbh->selectall_arrayref( "SELECT * FROM $table ORDER BY 1, 2", { Slice => {} } );
        for my $row (@$all) {
            next if $held{$table}{ join ',', map { $_ // '' } @$row{ @$columns[ 0, 1 ] } };
            say join "\t", 'row', $step, $table, map {
                $_ . '=' . ( defined $row->{$_} && /_id$|^erm_counter_files_id$/ && $row->{$_} =~ /^\d+$/ && !/^(external|publisher|proprietary|customer|requestor|parent_publication_title|preceding_publication_title)_id$/
                    ? $placed->( $table, $_, $row->{$_} )
                    : $said->( $row->{$_} ) )
            } grep { !$skipped{$_} && !/content$/ } @$columns;
        }
    }
};

say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/electronic_resources.pl";
say "# value	category	value	description";
say join "\t", 'value', map { $said->($_) } @$_ for @{
    $dbh->selectall_arrayref(
        q{SELECT category, authorised_value, lib FROM authorised_values
          WHERE category LIKE 'ERM\\_%' AND category NOT LIKE '%METRICS'
          ORDER BY category, authorised_value}
    )
};

my @tables = map { $_->[0] } @{ $dbh->selectall_arrayref(q{SHOW TABLES LIKE 'erm\\_%'}) };
my @usage  = grep { /usage|counter/ } @tables;
my @titles = grep { /eholdings_(titles|resources)/ } @tables;

$schema->storage->txn_begin;
eval {
    # What the copy already has is not of the recording.
    for my $table (@tables) {
        my $columns = $dbh->selectcol_arrayref("SHOW COLUMNS FROM $table");
        $held{$table}{ join ',', map { $_ // '' } @$_ } = 1
            for @{ $dbh->selectall_arrayref("SELECT $columns->[0], `$columns->[1]` FROM $table") };
    }
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type) VALUES (?, 'Ficticia', 'S')}, {}, $code );
    my @people = map {
        Koha::Patron->new( { categorycode => $code, branchcode => $code, surname => "Ficticio $_", cardnumber => "$code$_" } )
            ->store->borrowernumber
    } 1, 2;
    my @vendors = map { Koha::Acquisition::Bookseller->new( { name => "Editora Ficticia $_" } )->store->id } 1, 2;

    my @licenses = map { Koha::ERM::License->new($_)->store } (
        {
            vendor_id => $vendors[0], name => 'Licença fictícia', description => "Uso em aula.\nSem robôs.",
            type => 'consortial', status => 'active', started_on => '2024-01-01', ended_on => '2026-12-31',
        },
        { name => 'Licença antiga', description => '', type => 'local', status => 'expired' },
    );
    $licenses[0]->user_roles( [ { user_id => $people[1], role => 'subscription_agent' } ] ) if $licenses[0]->can('user_roles');

    my @agreements = map { Koha::ERM::Agreement->new($_)->store } (
        {
            vendor_id => $vendors[0], name => 'Acordo fictício', description => 'Periódicos do portal',
            status => 'active', is_perpetual => 1, renewal_priority => 'renew', license_info => 'Ver a licença',
        },
        {
            name => 'Acordo encerrado', description => undef, status => 'closed', closure_reason => 'expired',
            is_perpetual => 0, renewal_priority => undef,
        },
    );
    $agreements[0]->periods(
        [
            { started_on => '2025-01-01', ended_on => '2025-12-31', cancellation_deadline => '2025-10-31', notes => 'Primeiro ano' },
            # Koha takes periods over each other, and one that does not end.
            { started_on => '2025-12-01', ended_on => undef, cancellation_deadline => undef, notes => undef },
        ]
    );
    $agreements[0]->user_roles(
        [ { user_id => $people[0], role => 'librarian' }, { user_id => $people[1], role => 'subscription_agent' } ] );
    $agreements[0]->agreement_licenses(
        [
            { license_id => $licenses[0]->license_id, status => 'controlling', physical_location => 'cupboard', notes => 'Assinada', uri => 'https://licenca.example/1' },
            { license_id => $licenses[1]->license_id, status => 'history', physical_location => undef, notes => undef, uri => undef },
        ]
    );
    $agreements[0]->agreement_relationships(
        [ { related_agreement_id => $agreements[1]->agreement_id, relationship => 'supersedes', notes => 'Trocou de editora' } ] );
    $dbh->do(
        q{INSERT INTO erm_documents (agreement_id, file_name, file_type, file_description, file_content, uploaded_on,
              physical_location, uri, notes)
          VALUES (?, 'contrato.txt', 'text/plain', 'Contrato', 'texto inventado', '2025-01-02 10:00:00', 'Pasta 3', 'https://documento.example', 'Original')},
        {}, $agreements[0]->agreement_id
    );

    my @packages = map { Koha::ERM::EHoldings::Package->new($_)->store } (
        { vendor_id => $vendors[0], name => 'Periódicos fictícios', package_type => 'complete', content_type => 'AggregatedFullText', notes => 'Do portal' },
        { name => 'Livros fictícios', external_id => '77', package_type => 'local', content_type => 'EBook' },
    );
    $packages[0]->package_agreements( [ { agreement_id => $agreements[0]->agreement_id } ] )
        if $packages[0]->can('package_agreements');
    $rows->( 'kept', grep { !/usage|counter/ } @tables );

    # The file of titles, then next month's: one the same, one with another last day, one gone, one new.
    my @names = qw( publication_title print_identifier online_identifier date_first_issue_online
        num_first_vol_online date_last_issue_online title_url title_id embargo_info coverage_depth notes publisher_name
        publication_type access_type );
    my %files = (
        first => [
            [ 'Revista Igual',  '1234-5679', '2345-6789', '1998',    '1', '',        'https://portal.example/1', 'A1', 'P1Y', 'fulltext', 'Sem suplementos', 'Editora', 'serial', 'P' ],
            [ 'Revista Mudada', '',          '3456-7898', '2001-05', '',  '',        'https://portal.example/2', 'A2', '',    'fulltext', '',                'Editora', 'serial', 'P' ],
            [ 'Revista Saída',  '',          '4567-8901', '2010-01-15', '', '2020', 'https://portal.example/3', 'A3', '',    'abstracts', '',               '',        'serial', 'F' ],
            [ '',               '',          '',          '',        '',  '',        '',                         'A9', '',    '',         '',                '',        '',       '' ],
        ],
        second => [
            [ 'Revista Igual',  '1234-5679', '2345-6789', '1998',    '1', '',        'https://portal.example/1', 'A1', 'P1Y', 'fulltext', 'Sem suplementos', 'Editora', 'serial', 'P' ],
            [ 'Revista Mudada', '',          '3456-7898', '2001-05', '',  '2025-06', 'https://portal.example/2b', 'A2', '',   'fulltext', '',                'Editora', 'serial', 'P' ],
            [ 'Revista Mudada', '',          '3456-7898', '2002-05', '',  '',        'https://portal.example/2', 'A2', '',    'fulltext', '',                'Editora', 'serial', 'P' ],
            [ 'Revista Nova',   '',          '5678-9012', '2025',    '',  '',        'https://portal.example/4', 'A4', '',    'fulltext', '',                'Editora', 'serial', 'P' ],
        ],
    );
    say "# kbart	file	rows	imported	duplicates	failed";
    for my $file (qw( first second )) {
        my $job = Koha::BackgroundJob::ImportKBARTFile->new( { status => 'new', size => 1, type => 'import_from_kbart_file', data => '{}', queue => 'long_tasks' } )->store;
        $job->process(
            {
                column_headers => [@names], invalid_columns => [], rows => $files{$file},
                package_id => $packages[0]->package_id, file_name => "$file.tsv", create_linked_biblio => 0,
            }
        );
        my $report = $job->discard_changes->report // {};
        say join "\t", 'kbart', $file, map { $report->{$_} // '-' } qw( total_rows titles_imported duplicates_found failed_imports );
        $rows->( "titles $file", @titles );
    }

    # Three reports: a month, the same again with another month, and the first month with other numbers.
    my $provider = Koha::ERM::EUsage::UsageDataProvider->new(
        {
            name => 'Portal fictício', description => 'Só para a gravação', active => 0, method => 'sushi',
            service_type => 'sushi', service_url => 'https://sushi.example', report_release => '5.1',
            customer_id => 'cliente', requestor_id => 'pedinte', api_key => 'chave-inventada', report_types => 'TR_J1;',
        }
    )->store;
    my $file = sub {
        my ( $release, $months, @lines ) = @_;
        my @head = (
            'Report_Name,"Journal Requests"', 'Report_ID,TR_J1', "Release,$release",
            'Institution_Name,"Biblioteca Fictícia"', 'Institution_ID,', 'Metric_Types,', 'Report_Filters,',
            'Report_Attributes,', 'Exceptions,', 'Reporting_Period,', 'Created,', 'Created_By,',
        );
        push @head, 'Registry_Record,' if $release eq '5.1';
        my $text = join "\n", @head, '',
            join( ',', qw( Title Publisher Publisher_ID Platform DOI Proprietary_ID Print_ISSN Online_ISSN URI Metric_Type Reporting_Period_Total ), map { qq{"$_"} } @$months ),
            @lines;
        utf8::encode($text);
        return "$text\n";
    };
    my $line = sub {
        my ( $title, $number, $metric, @uses ) = @_;
        my $sum = 0;
        $sum += $_ for @uses;
        return join ',', qq{"$title"}, 'Editora', '', 'Portal', '', $number, '1234-5679', '2345-6789', '', $metric, $sum, @uses;
    };
    my @reports = (
        [ 'one month', $file->( '5.1', ['Jan 2025'],
            $line->( 'Revista Igual', 'P:1', 'Unique_Item_Requests', 10 ), $line->( 'Revista Igual', 'P:1', 'Total_Item_Requests', 15 ),
            $line->( 'Revista Mudada', 'P:2', 'Unique_Item_Requests', 0 ) ) ],
        [ 'two months', $file->( '5.1', [ 'Jan 2025', 'Feb 2025' ],
            $line->( 'Revista Igual', 'P:1', 'Unique_Item_Requests', 10, 4 ), $line->( 'Revista Igual', 'P:1', 'Total_Item_Requests', 15, 6 ) ) ],
        [ 'corrected', $file->( '5.1', ['Jan 2025'],
            $line->( 'Revista Igual', 'P:1', 'Unique_Item_Requests', 12 ), $line->( 'Revista Igual', 'P:1', 'Total_Item_Requests', 15 ) ) ],
    );
    # The log of a file names who sent it: here, nobody.
    C4::Context->set_userenv( undef, $code, undef, 'Ficticio', 'Ficticio', $code, 'Biblioteca Ficticia', 0 );
    my $quiet = sub { return };
    for my $report (@reports) {
        my ( $name, $text ) = @$report;
        Koha::ERM::EUsage::CounterFile->new(
            { usage_data_provider_id => $provider->erm_usage_data_provider_id, file_content => $text, filename => "$name.csv" }
        )->store( { map { $_ => $quiet } qw( report_info_callback step_callback set_size_callback add_message_callback ) } );
        $rows->( "usage $name", @usage );
    }
    say "# usage	metric	month	sum";
    say join "\t", 'usage', @$_ for @{
        $dbh->selectall_arrayref(
            q{SELECT metric_type, CONCAT(year, '-', LPAD(month, 2, '0')), SUM(usage_count) FROM erm_usage_mus
              WHERE usage_data_provider_id = ? GROUP BY 1, 2 ORDER BY 1, 2}, {}, $provider->erm_usage_data_provider_id
        )
    };
    1;
} or say "error\t", $said->("$@");
$schema->storage->txn_rollback;
