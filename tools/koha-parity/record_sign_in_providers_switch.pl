#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with fictional identity providers
# (docs/specs/operations/institutional-login.md, items 45 to 48): Koha's own code stores
# them, says which person of each e-mail address enters each interface and what is done with
# them, and which patron the provider's answer finds. No provider is ever contacted: the
# answer is a fictional identity token made here. The script then prints the rows the switch
# reads, in the shape of a dump, after one fictional patron, since a dump without patrons is
# refused.
# Everything runs inside one transaction that is undone at the end, so the copy keeps its
# own providers, which are never printed. Run it on the disposable oracle only, with
# `koha-shell library` and this file on its standard input (`perl -`).
use utf8;
use Modern::Perl;
use JSON qw( encode_json );
use MIME::Base64 qw( encode_base64url );
use C4::Context;
use Koha::Auth::Client::OAuth;
use Koha::Auth::Identity::Provider::Domain;
use Koha::Auth::Identity::Provider::OAuth;
use Koha::Auth::Identity::Provider::OIDC;
use Koha::Database;
use Koha::Library;
use Koha::Patron;
use Koha::Patron::Category;

binmode STDOUT, ':encoding(UTF-8)';

my $ending = '/.well-known/openid-configuration';
my %oidc = ( key => 'biblioteca', secret => 'segredo-ficticio' );
my %mapping = ( email => 'email', cardnumber => 'numero', userid => 'preferred_username' );
my @providers = (
    { code => 'campus', description => 'Universidade Fictícia', protocol => 'OIDC', matchpoint => 'cardnumber',
        config => { %oidc, well_known_url => "https://login.ficticia.example/realms/campus$ending" },
        domains => [ { domain => undef, allow_opac => 1, allow_staff => 1, auto_register_opac => 1, update_on_auth => 1 } ] },
    { code => 'google', description => 'Conta Google', protocol => 'OIDC', matchpoint => 'email',
        config => { %oidc, well_known_url => "https://accounts.google.com$ending" },
        domains => [
            { domain => 'ficticia.example', allow_opac => 1, allow_staff => 1 },
            { domain => '*aluno.ficticia.example', allow_opac => 1, allow_staff => 0 },
            { domain => 'fechada.example', allow_opac => 0, allow_staff => 0 },
        ] },
    { code => 'todos', description => 'Google de todos', protocol => 'OIDC', matchpoint => 'email',
        config => { %oidc, key => 'todos', well_known_url => "https://accounts.google.com$ending" },
        domains => [ { domain => undef, allow_opac => 1, allow_staff => 0 } ] },
    { code => 'alunos', description => 'Só alunos', protocol => 'OIDC', matchpoint => 'userid',
        config => { %oidc, well_known_url => "https://alunos.ficticia.example$ending" },
        domains => [ { domain => 'aluno.ficticia.example', allow_opac => 1, allow_staff => 0, auto_register_staff => 1 } ] },
    { code => 'antigo', description => 'Protocolo antigo', protocol => 'OAuth', matchpoint => 'email',
        config => { %oidc, authorize_url => 'https://antigo.example/a', token_url => 'https://antigo.example/t' },
        domains => [ { domain => undef, allow_opac => 1, allow_staff => 0 } ] },
    { code => 'ninguem', description => 'Sem domínio', protocol => 'OIDC', matchpoint => 'email',
        config => { %oidc, well_known_url => "https://ninguem.ficticia.example$ending" }, domains => [] },
);
my @people = qw( ana@ficticia.example bia@aluno.ficticia.example caio@novo.aluno.ficticia.example davi@fechada.example eva@outra.example );

my $schema = Koha::Database->schema;
$schema->storage->txn_begin;
my $dbh = C4::Context->dbh;
eval {
    $dbh->do('DELETE FROM identity_providers');
    Koha::Library->new( { branchcode => 'FICT', branchname => 'Ficticia' } )->store;
    Koha::Patron::Category->new( { categorycode => 'FICT', description => 'Ficticia', category_type => 'A', enrolmentperiod => 12 } )->store;
    # Two patrons with the same e-mail, to say which of them Koha takes.
    my $number = 0;
    for my $surname (qw( Primeira Segunda )) {
        $number++;
        Koha::Patron->new( {
            surname => $surname, cardnumber => "ficticio-$number", userid => "ficticia-$number",
            email => 'ana@ficticia.example', branchcode => 'FICT', categorycode => 'FICT',
        } )->store;
    }
    my $client = Koha::Auth::Client::OAuth->new;
    for my $written (@providers) {
        my %columns = %$written;
        my $domains = delete $columns{domains};
        my $config = delete $columns{config};
        my $class = "Koha::Auth::Identity::Provider::$columns{protocol}";
        my $provider = $class->new( { %columns, config => '{}', mapping => '{}' } );
        $provider->set_config($config);
        $provider->set_mapping( \%mapping );
        $provider->store->discard_changes;
        Koha::Auth::Identity::Provider::Domain->new( {
            identity_provider_id => $provider->id, auto_register_opac => 0, auto_register_staff => 0,
            update_on_auth => 0, default_library_id => 'FICT', default_category_id => 'FICT', %$_,
        } )->store for @$domains;
        for my $email (@people) {
            for my $interface (qw( opac staff )) {
                my $domain = $client->get_valid_domain_config( { provider => $provider, email => $email, interface => $interface } );
                my $register = "auto_register_$interface";
                say join "\t", '-- enters', $columns{code}, $interface, $email,
                    $domain ? 'yes' : 'no',
                    $domain && $domain->$register ? 'made' : 'not made',
                    $domain && $domain->update_on_auth ? 'changed' : 'not changed';
            }
        }
        my %claims = ( email => 'ana@ficticia.example', numero => 'ficticio-2', preferred_username => 'ficticia-2' );
        my $token = join '.', map { encode_base64url( encode_json($_) ) } {}, \%claims, {};
        my ( undef, $patron ) = $client->_get_data_and_patron( { provider => $provider, data => { id_token => $token }, config => {} } );
        say join "\t", '-- finds', $columns{code}, $columns{matchpoint}, $patron ? $patron->surname : 'nobody';
    }
    say 'CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);';
    say "INSERT INTO `borrowers` VALUES (1,'Ficticia');";
    dump_table('identity_providers');
    dump_table('identity_provider_domains');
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
