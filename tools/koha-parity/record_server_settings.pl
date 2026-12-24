#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the messages Koha sends to a Z39.50 server that has a user, a password or query
# attributes of its own (docs/specs/catalog/copy-cataloging.md, items 10 to 12c). The two
# searches of `C4::Breeding` run whole against a listener on this computer, which accepts
# the greeting, answers that nothing was found and prints what it received. No server is
# contacted, and the fictional rows live in one transaction that is undone at the end.
# Run it on the disposable oracle only, with `koha-shell library` and this file on its
# standard input (`perl -`).
use Modern::Perl;
use C4::Breeding;
use C4::Context;
use IO::Socket::INET;
use Koha::Database;
use Koha::Z3950Server;

my %zed = ( host => '127.0.0.1', db => 'livros', syntax => 'USMARC', encoding => 'utf8', timeout => 5, servertype => 'zed', recordtype => 'biblio' );
my @servers = (
    { %zed, servername => 'plain' },
    { %zed, servername => 'phrase', attributes => '@attr 4=1' },
    { %zed, servername => 'several', attributes => '@attr 2=3 @attr 4=6 @attr 5=100' },
    { %zed, servername => 'use', attributes => '@attr 1=1016 @attr 3=3' },
    { %zed, servername => 'both', userid => 'ficticio', password => 'segredo-ficticio' },
    { %zed, servername => 'user', userid => 'ficticio' },
    { %zed, servername => 'password', password => 'segredo-ficticio' },
    { %zed, servername => 'names', recordtype => 'authority', attributes => '@attr 4=1 @attr 1=1003' },
);
my %typed = (
    biblio    => [ { title => 'Dom Casmurro' }, { isbn => '9788535902771' }, { author => 'Assis', title => 'Dom Casmurro', srchany => 'Capitu' } ],
    authority => [ { authorpersonal => 'Assis' }, { nameany => 'Machado', uniformtitle => 'Esau e Jaco' } ],
);
# The rest of Koha's form (item 16c), asked only of the server without attributes: each field
# alone, and the whole form at once.
my %rest = (
    issn => '0000-0019', publicationyear => '1899', subject => 'Ciume', lccall => 'PQ9697.M18',
    controlnumber => '000123', dewey => '869.3', stdid => '9788535902771',
);
my $whole = { %rest, %{ $typed{biblio}[1] }, %{ $typed{biblio}[2] } };
my @rest  = ( ( map { { $_ => $rest{$_} } } sort keys %rest ), $whole );
# The indexes of SRU servers: some of their own with one for any field, some without it, one
# left empty, and none.
my %indexes = (
    some  => 'isbn=bath.isbn,srchany=cql.anywhere,publicationyear=dc.date,lccall=,subject=dc.subject',
    short => 'title=dc.title,stdid=dc.identifier',
    none  => '',
);

# The bytes of one BER element, whose length may be left open until two zero bytes.
sub element {
    my ($from) = @_;
    my $take = sub { my ($count) = @_; read( $from, my $bytes, $count ) == $count or die 'the client left'; return $bytes; };
    my $all = $take->(1);
    if ( ( ord($all) & 0x1F ) == 0x1F ) {
        do { $all .= $take->(1) } while ord( substr $all, -1 ) & 0x80;
    }
    $all .= $take->(1);
    my $length = ord substr $all, -1;
    if ( $length == 0x80 ) {
        my $child;
        do { $child = element($from); $all .= $child; } until $child eq "\0\0";
        return $all;
    }
    if ( $length > 0x80 ) {
        my $bytes = $take->( $length & 0x7F );
        $all .= $bytes;
        $length = unpack 'N', substr "\0\0\0\0$bytes", -4;
    }
    return $length ? $all . $take->($length) : $all;
}

my $listener = IO::Socket::INET->new( LocalAddr => '127.0.0.1', Listen => 5, Proto => 'tcp' ) or die "no listener: $!";
my $port     = $listener->sockport;
pipe my $told, my $tell or die "no pipe: $!";
my $child = fork // die "no child: $!";
if ( !$child ) {
    close $told;
    $tell->autoflush(1);
    while ( my $client = $listener->accept ) {
        binmode $client;
        my $init = element($client);
        print {$client} pack 'H*', 'b5138302' . '05e0' . '840206c0' . '85020400' . '86020400' . '8c01ff';
        $client->flush;
        my $search = element($client);
        print {$client} pack 'H*', 'b70c' . '970100' . '980100' . '990100' . '9601ff';
        $client->flush;
        say {$tell} join "\t", unpack( 'H*', $init ), unpack( 'H*', $search );
        close $client;
    }
    exit 0;
}
close $tell;

{
    package Recorded;
    sub new { return bless {}, shift }
    sub param { return }
}

my $schema = Koha::Database->schema;
$schema->storage->txn_begin;
eval {
    for my $columns (@servers) {
        my $server = Koha::Z3950Server->new( { %$columns, port => $port } )->store;
        my $kind   = $columns->{recordtype};
        my $search = $kind eq 'biblio' ? \&C4::Breeding::Z3950Search : \&C4::Breeding::Z3950SearchAuth;
        for my $query ( @{ $typed{$kind} }, $columns->{servername} eq 'plain' ? @rest : () ) {
            $search->( { %$query, id => [ $server->id ], page => 1 }, Recorded->new );
            my $line = <$told>;
            my ( $init, $message ) = split /\s+/, $line;
            say join "\t", 'init', $columns->{servername}, $init if $query == $typed{$kind}[0];
            say join "\t", 'search', $columns->{servername}, join( ',', sort keys %$query ), $message;
        }
    }
    for my $name ( sort keys %indexes ) {
        for my $query ( @{ $typed{biblio} }, @rest ) {
            my ( undef, $asked ) = C4::Breeding::_bib_build_query($query);
            my $cql = C4::Breeding::_translate_query( { sru_fields => $indexes{$name} }, $asked );
            say join "\t", 'cql', $name, join( ',', sort keys %$query ), $cql;
        }
    }
};
my $failure = $@;
$schema->storage->txn_rollback;
kill 'TERM', $child;
die $failure if $failure;
