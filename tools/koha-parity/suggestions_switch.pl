#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with fictional purchase suggestions
# (docs/specs/acquisitions/suggestions.md, items 29 and 30): Koha's own code makes them
# (`Koha::Suggestion->store`, which fills the status and day Koha gives a new one) and
# changes their status as the staff page's "update status" does (`suggestion.pl`,
# op `cud-update_status`: the day and staff member of the decision, `managedby`, then
# `C4::Suggestions::ModSuggestion`). For each change the script prints the letters Koha
# queued for the reader (`message_queue`: letter, patron, transport), then prints the
# rows the switch reads, in the shape of a dump: `SHOW CREATE TABLE` and one `INSERT`
# per table. Days are fixed so the recording does not depend on the day it is made.
# Everything runs inside one transaction that is undone at the end, so the copy keeps
# its own rows and next ids. Run it on the disposable oracle only, with
# `koha-shell library -c 'perl suggestions_switch.pl suggestions-switch-setup.sql'`.
use Modern::Perl;
use C4::Context;
use C4::Suggestions qw( ModSuggestion );
use Koha::Database;
use Koha::Suggestion;
use Koha::Suggestions;

binmode STDOUT, ':encoding(UTF-8)';
my $setup = shift or die "the setup file is required\n";
open my $in, '<:encoding(UTF-8)', $setup or die "$setup: $!\n";
my $sql = join '', grep { !/^\s*--/ } <$in>;
close $in;

my $staff = 990003;
my %new = (
    rios => {
        suggestedby => 990001, suggesteddate => '2026-11-02', title => 'Rios do interior',
        author => 'Mendes, Clara', publishercode => 'Editora Serra', place => 'Curitiba',
        isbn => '85-7232-040-x', copyrightdate => 2019, collectiontitle => 'Coleção Águas',
        itemtype => 'BOOK', quantity => 2, patronreason => 'Leitura de lazer fictícia',
        note => "Para o clube\nde leitura", branchcode => 'FIC', biblionumber => 990001,
    },
    atlas => {
        suggestedby => 990002, suggesteddate => '2026-11-03', title => 'Atlas escolar',
        publicationyear => 2024, branchcode => 'FIC',
    },
    acervo => { suggesteddate => '2026-11-04', title => 'Coleção para o acervo' },
    contos => {
        suggestedby => 990001, suggesteddate => '2026-11-05', title => 'Contos do rio',
        branchcode => 'FIC',
    },
);
# Name, new status, day, reason.
my @changes = (
    [ rios   => CHECKED   => '2026-11-06' ],
    [ rios   => ACCEPTED  => '2026-11-07', 'Muito pedido (fictício)' ],
    [ rios   => ORDERED   => '2026-11-08' ],
    [ rios   => AVAILABLE => '2026-11-20' ],
    [ atlas  => REJECTED  => '2026-11-06', 'Fora do orçamento' ],
    [ atlas  => ASKED     => '2026-11-07' ],
    [ atlas  => ACCEPTED  => '2026-11-08' ],
    [ atlas  => ACCEPTED  => '2026-11-09' ],
    [ acervo => ACCEPTED  => '2026-11-06' ],
);

# Koha's letters open nested transactions of their own, so the outer one is the
# schema's, as Koha's tests do.
my $schema = Koha::Database->schema;
$schema->storage->txn_begin;
my $dbh = C4::Context->dbh;
eval {
    $dbh->do($_) for grep { /\S/ } split /;\s*\n/, $sql;
    my %id;
    for my $name ( sort keys %new ) {
        $id{$name} = Koha::Suggestion->new( $new{$name} )->store->suggestionid;
        say "-- made: $name is suggestion $id{$name}";
    }
    for my $change (@changes) {
        my ( $name, $status, $day, $reason ) = @$change;
        my $before = Koha::Suggestions->find( $id{$name} )->STATUS;
        my ($last) = $dbh->selectrow_array('SELECT COALESCE(MAX(message_id), 0) FROM message_queue');
        my %update = (
            suggestionid => $id{$name}, STATUS => $status, manageddate => $day,
            managedby    => $staff,
        );
        if ( $status eq 'ACCEPTED' || $status eq 'REJECTED' ) {
            $update{ lc($status) . 'date' } = $day;
            $update{ lc($status) . 'by' }   = $staff;
        }
        $update{reason} = $reason if $reason;
        ModSuggestion( \%update );
        my $letters = $dbh->selectall_arrayref(
            q{SELECT letter_code, borrowernumber, message_transport_type FROM message_queue
              WHERE message_id > ? ORDER BY message_id}, undef, $last
        );
        my $queued = join ', ', map { "$_->[0] to $_->[1] by $_->[2]" } @$letters;
        say "-- change: $name $before -> $status: ", $queued || 'nothing';
    }
    ModSuggestion( { suggestionid => $id{contos}, archived => 1 } );

    dump_table( 'branches',   q{branchcode = 'FIC'} );
    dump_table( 'categories', q{categorycode = 'FICAD'} );
    dump_table( 'borrowers',  q{borrowernumber BETWEEN 990001 AND 990003} );
    dump_table( 'authorised_values',
        q{category IN ('OPAC_SUG', 'SUGGEST') AND authorised_value LIKE 'FIC%'} );
    dump_table( 'suggestions', 'suggestionid IN (' . join( ',', sort { $a <=> $b } values %id ) . ')' );
};
my $failure = $@;
$schema->storage->txn_rollback;
# Undoing the transaction leaves the next ids where the fictional rows took them; 1 puts
# each back after the copy's highest one.
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = 1")
    for qw(suggestions message_queue borrowers biblio authorised_values action_logs);
die $failure if $failure;

# Prints a table as a dump does: its definition, then its rows, numbers bare.
sub dump_table {
    my ( $table, $where ) = @_;
    my ( undef, $create ) = $dbh->selectrow_array("SHOW CREATE TABLE `$table`");
    say "$create;";
    my $sth = $dbh->prepare("SELECT * FROM `$table` WHERE $where ORDER BY 1");
    $sth->execute;
    my @numeric = map { my $type = $_ // 0; scalar grep { $type == $_ } ( -6, -5, 2, 3, 4, 5, 6, 7, 8 ) }
        @{ $sth->{TYPE} };
    my @rows;
    while ( my $row = $sth->fetchrow_arrayref ) {
        push @rows, '(' . join( ',', map {
            !defined $row->[$_] ? 'NULL' : $numeric[$_] ? $row->[$_] : $dbh->quote( $row->[$_] )
        } 0 .. $#$row ) . ')';
    }
    say "INSERT INTO `$table` VALUES " . join( ',', @rows ) . ';' if @rows;
}
