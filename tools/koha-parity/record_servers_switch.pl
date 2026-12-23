#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with fictional Z39.50 and SRU servers
# (docs/specs/catalog/copy-cataloging.md, items 9 to 9i): Koha's own code stores them and
# lists them as the two search pages do, and `C4::Breeding` builds how each one is asked.
# The connection itself is replaced by a record of its arguments, so no server is ever
# contacted. The script then prints the rows the switch reads, in the shape of a dump,
# after one fictional patron, since a dump without patrons is refused.
# Everything runs inside one transaction that is undone at the end, so the copy keeps its
# own servers, which are never printed. Run it on the disposable oracle only, with
# `koha-shell library` and this file on its standard input (`perl -`).
use Modern::Perl;
use C4::Context;
use C4::Breeding;
use Koha::Database;
use Koha::Library;
use Koha::Z3950Server;
use Koha::Z3950Servers;

binmode STDOUT, ':encoding(UTF-8)';

my %zed = ( port => 210, syntax => 'USMARC', encoding => 'utf8', timeout => 0, servertype => 'zed', recordtype => 'biblio' );
my %sru = ( %zed, port => 80, servertype => 'sru' );
my $indexes = 'title=dc.title,isbn=bath.isbn,srchany=cql.anywhere,author=dc.creator,subject=dc.subject';
my @servers = (
    { %zed, servername => 'Zeta', host => 'zeta.example.org', db => 'livros', rank => 1, checked => 1 },
    { %zed, servername => 'beta', host => 'beta.example.org', port => 2100, db => 'livros+teses', rank => 10, checked => 0, encoding => 'MARC-8', timeout => 90 },
    { %zed, servername => 'Alfa', host => 'alfa.example.org', db => 'A', rank => 2, checked => 1, userid => 'ficticio', password => 'segredo-ficticio' },
    { %zed, servername => 'Alfa', host => 'outra.example.org', db => 'A', rank => 2, checked => 1, attributes => '@attr 4=1' },
    { %zed, servername => 'Sem ordem', host => 'ordem.example.org', db => 'A', checked => 1, syntax => 'UNIMARC', encoding => 'ISO_5426' },
    { %zed, servername => 'Outro formato', host => 'pica.example.org', db => 'A', rank => 3, checked => 1, syntax => 'PICAMARC' },
    { %sru, servername => 'Beta SRU', host => 'sru.example.org', port => 210, db => 'LCDB', rank => 4, checked => 1, sru_options => 'sru=get,sru_version=1.1', sru_fields => $indexes },
    { %sru, servername => 'Seguro', host => 'https://seguro.example.org', port => 443, db => 'view/sru', rank => 5, checked => 0, sru_options => 'sru=get,schema=marcxml', sru_fields => 'title=t,author=', add_xslt => 'Ficticio.xsl' },
    { %zed, servername => 'Nomes', host => 'zeta.example.org', db => 'nomes', rank => 2, checked => 1, recordtype => 'authority' },
    { %sru, servername => 'Nomes SRU', host => 'nomes.example.org', db => 'auth', rank => 1, checked => 1, recordtype => 'authority', sru_fields => 'nameany=n,authorpersonal=p,uniformtitle=u,title=t' },
);

my $schema = Koha::Database->schema;
$schema->storage->txn_begin;
my $dbh = C4::Context->dbh;
eval {
    $dbh->do('DELETE FROM z3950servers');
    Koha::Library->new( { branchcode => 'FICT', branchname => 'Ficticia' } )->store;
    for my $columns (@servers) {
        my $server = Koha::Z3950Server->new($columns)->store;
        $server->replace_library_limits( ['FICT'] ) if $columns->{servername} eq 'Zeta';
    }
    my %typed = (
        biblio    => { title => 'Dom Casmurro', isbn => '9788535902771', author => 'Assis', srchany => 'Capitu' },
        authority => { authorpersonal => 'Assis', nameany => 'Machado', srchany => 'Capitu' },
    );
    no warnings 'redefine';
    my @asked;
    local *ZOOM::Connection::connect = sub { my ( $self, @to ) = @_; @asked = @to; };
    for my $kind (qw( biblio authority )) {
        my $build = $kind eq 'biblio' ? \&C4::Breeding::_bib_build_query : \&C4::Breeding::_auth_build_query;
        my ( undef, $squery ) = $build->( $typed{$kind} );
        my $offered = Koha::Z3950Servers->search_with_library_limits(
            { recordtype => $kind, servertype => [ 'zed', 'sru' ] },
            { order_by => [ 'rank', 'servername' ] },
        );
        for my $server ( @{ $offered->unblessed } ) {
            my $connection = C4::Breeding::_create_connection($server);
            my $sru = $server->{servertype} eq 'sru';
            say join "\t", "-- $kind", $server->{servername}, $server->{checked} ? 'marked' : 'not marked',
                join( ' ', @asked ),
                $sru ? C4::Breeding::_translate_query( $server, $squery ) : $connection->option('databaseName'),
                $connection->option('preferredRecordSyntax'),
                $connection->option('user') ? 'user' : 'no user';
        }
    }
    say 'CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);';
    say "INSERT INTO `borrowers` VALUES (1,'Ficticia');";
    dump_table('z3950servers');
    dump_table('z3950servers_branches');
};
my $failure = $@;
$schema->storage->txn_rollback;
die $failure if $failure;

# Prints a table as a dump does: its definition, then its rows, numbers bare.
sub dump_table {
    my ($table) = @_;
    my ( undef, $create ) = $dbh->selectrow_array("SHOW CREATE TABLE `$table`");
    say "$create;";
    my $sth = $dbh->prepare("SELECT * FROM `$table` ORDER BY 1");
    $sth->execute;
    my @numeric = map { my $type = $_ // 0; scalar grep { $type == $_ } ( -6, -5, 4, 5 ) } @{ $sth->{TYPE} };
    my @rows;
    while ( my $row = $sth->fetchrow_arrayref ) {
        push @rows, '(' . join( ',', map {
            !defined $row->[$_] ? 'NULL' : $numeric[$_] ? $row->[$_] : $dbh->quote( $row->[$_] )
        } 0 .. $#$row ) . ')';
    }
    say "INSERT INTO `$table` VALUES " . join( ',', @rows ) . ';' if @rows;
}
