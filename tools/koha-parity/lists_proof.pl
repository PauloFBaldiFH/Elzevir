#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's answers on fictional patron lists (docs/specs/opac/lists.md, §3, part b6).
#
# `rules` prints, one per line and tab-separated, what `Koha::Virtualshelf` answers:
# `can_be_viewed`, `can_be_managed`, `can_be_deleted`, `can_biblios_be_added` and
# `can_biblios_be_removed` for the owner, a sharee, another patron and a visitor, on a
# private list with `allow_change_from_others` off and on; `cannot_be_transferred` from the
# OPAC; `is_shelfname_valid` for names met within and across accounts; and
# `Koha::Virtualshelfshare::has_expired` a minute before and after 14 days.
#
# `switch` prints the three tables the switch reads, in the shape of a dump (`SHOW CREATE
# TABLE` and one `INSERT` each), holding only fictional lists made with Koha's own code:
# private and public lists, entries added by the owner and by a sharee, an accepted share,
# a waiting invitation, a share of a public list, names met twice in one account, a
# 120-character name, every sort, and a list whose owner is gone. Patrons and records stay
# out: the lists name them by number only.
#
# Everything runs inside one transaction that is undone at the end, and every next id the
# run moved is put back exactly, so the copy keeps none of it. Run it on the disposable
# oracle only:
#   koha-shell library -c 'perl lists_proof.pl rules'  > koha-list-rules-oracle.tsv
#   koha-shell library -c 'perl lists_proof.pl switch' > koha-lists-oracle.sql
use Modern::Perl;
use C4::Context;
use DateTime::Duration;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Patrons;
use Koha::Virtualshelf;
use Koha::Virtualshelfshares;

binmode STDOUT, ':encoding(UTF-8)';

my $mode = shift // '';
die "usage: lists_proof.pl rules|switch\n" unless $mode eq 'rules' || $mode eq 'switch';

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my %next   = next_ids();
$schema->storage->txn_begin;
eval { $mode eq 'rules' ? rules() : switch(); };
my $failure = $@;
$schema->storage->txn_rollback;
restore_ids( \%next );
die $failure if $failure;

# A fictional patron of the copy's first category and branch.
sub patron {
    my ($name) = @_;
    my ($category) = $dbh->selectrow_array('SELECT categorycode FROM categories ORDER BY categorycode LIMIT 1');
    my ($branch)   = $dbh->selectrow_array('SELECT branchcode FROM branches ORDER BY branchcode LIMIT 1');
    return Koha::Patron->new(
        { surname => 'Ficticia', firstname => $name, categorycode => $category, branchcode => $branch } )
        ->store->borrowernumber;
}

# A list of Koha's own making.
sub list {
    my ( $owner, $name, %fields ) = @_;
    return Koha::Virtualshelf->new( { owner => $owner, shelfname => $name, public => 0, %fields } )->store;
}

# A share `sharee` accepted, as `opac-shareshelf.pl` makes and takes it.
sub shared {
    my ( $list, $sharee ) = @_;
    my $key   = "fictional-key-" . $list->shelfnumber . "-$sharee";
    my $share = $list->share($key);
    $share->accept( $key, $sharee );
    return $share;
}

sub rules {
    my $owner    = patron('Lia');
    my $sharee   = patron('Rui');
    my $stranger = patron('Ana');
    my %who      = ( owner => $owner, sharee => $sharee, stranger => $stranger, visitor => undef );
    for my $others ( 0, 1 ) {
        my $list = list( $owner, "Regras $others", allow_change_from_others => $others );
        shared( $list, $sharee );
        for my $standing (qw(owner sharee stranger visitor)) {
            my $patron = $who{$standing};
            for my $method (qw(can_be_viewed can_be_managed can_be_deleted can_biblios_be_added can_biblios_be_removed)) {
                say join "\t", 'may', "others=$others", $standing, $method, $list->$method($patron) ? 1 : 0;
            }
        }
    }

    my $alone = list( $owner, 'Sem pessoas' );
    my $kept  = list( $owner, 'Passada' );
    shared( $kept, $sharee );
    my @transfers = (
        [ 'to sharee by owner',   $kept,  $sharee,   $owner ],
        [ 'to stranger by owner', $kept,  $stranger, $owner ],
        [ 'to sharee by sharee',  $kept,  $sharee,   $sharee ],
        [ 'unshared list',        $alone, $sharee,   $owner ],
    );
    for my $case (@transfers) {
        my ( $label, $list, $to, $by ) = @$case;
        my $answer = $list->cannot_be_transferred( { to => $to, by => $by, interface => 'opac' } ) || 'ok';
        say join "\t", 'transfer', $label, $answer;
    }

    my $poems = list( $owner, 'Poesia' );
    my $tales = list( $sharee, 'Contos' );
    shared( $tales, $owner );
    my @names = (
        [ 'same account, other case',   $owner,    0, 'POESIA' ],
        [ 'same account, other accent', $owner,    0, 'Poésia' ],
        [ 'same account, other name',   $owner,    0, 'Poemas' ],
        [ 'another account',            $stranger, 0, 'Poesia' ],
        [ 'list shared with the patron', $owner,   0, 'Contos' ],
        [ 'public list',                $owner,    1, 'Poesia' ],
    );
    for my $case (@names) {
        my ( $label, $patron, $public, $name ) = @$case;
        my $new = Koha::Virtualshelf->new( { owner => $patron, public => $public, shelfname => $name } );
        say join "\t", 'name', $label, $new->is_shelfname_valid ? 1 : 0;
    }

    my $invited = list( $owner, 'Convite' );
    for my $case ( [ 'a minute before 14 days', -60 ], [ 'a minute after 14 days', 60 ] ) {
        my ( $label, $seconds ) = @$case;
        my $made  = dt_from_string->subtract( days => 14 )->add( seconds => $seconds * -1 );
        my $share = $invited->share("fictional-invite-$seconds");
        $share->sharedate($made)->store;
        say join "\t", 'expired', $label, $share->has_expired ? 1 : 0;
    }
    return;
}

sub switch {
    my $lia = patron('Lia');
    my $rui = patron('Rui');
    my $gone = patron('Ana');
    my @records = @{ $dbh->selectcol_arrayref('SELECT biblionumber FROM biblio ORDER BY biblionumber LIMIT 3') };

    my $club = list( $lia, 'Clube de leitura', sortfield => 'author', allow_change_from_others => 1 );
    shared( $club, $rui );
    $club->add_biblio( $records[0], $lia );
    $club->add_biblio( $records[1], $rui );
    $club->share('fictional-waiting-invitation');

    my $news = list( $lia, 'Novidades', public => 1, sortfield => 'dateadded' );
    $news->add_biblio( $_, $lia ) for @records;
    $news->share('fictional-public-share');

    # Rui's older list, shared with Lia once she had made her own of the same name.
    my $rhymes = list( $rui, 'POESIA', sortfield => 'itemcallnumber' );
    my $own    = list( $lia, 'Poesia', sortfield => 'copyrightdate' );
    $own->add_biblio( $records[2], $lia );
    shared( $rhymes, $lia );

    list( $rui, 'Muito longo ' . ( 'x' x 108 ), sortfield => 'title' );

    # A list whose owner is gone, as Koha's `ON DELETE SET NULL` leaves it.
    my $orphan = list( $gone, 'Sem dono' );
    $dbh->do( 'UPDATE virtualshelves SET owner = NULL WHERE shelfnumber = ?', undef, $orphan->shelfnumber );

    my $ids = join ',', map { $_->shelfnumber } ( $club, $news, $own, $rhymes, $orphan ),
        Koha::Virtualshelves->search( { owner => $rui, shelfname => { -like => 'Muito longo%' } } )->as_list;
    # As `mysqldump` writes them: `TIMESTAMP` columns in UTC, `DATETIME` as stored.
    $dbh->do(q{SET time_zone = '+00:00'});
    dump_table( 'virtualshelves',       "shelfnumber IN ($ids)" );
    dump_table( 'virtualshelfcontents', "shelfnumber IN ($ids)" );
    dump_table( 'virtualshelfshares',   "shelfnumber IN ($ids)" );
    return;
}

# Every table's next id.
sub next_ids {
    my $rows = $dbh->selectall_arrayref(
        'SELECT table_name, auto_increment FROM information_schema.tables
         WHERE table_schema = DATABASE() AND auto_increment IS NOT NULL'
    );
    return map { $_->[0] => $_->[1] } @$rows;
}

# Puts back the next ids the run moved.
sub restore_ids {
    my ($before) = @_;
    my %after = next_ids();
    for my $table ( sort keys %after ) {
        next unless defined $before->{$table} && $after{$table} != $before->{$table};
        $dbh->do("ALTER TABLE `$table` AUTO_INCREMENT = $before->{$table}");
    }
    return;
}

# Prints a table as a dump does: its definition, then the chosen rows, numbers bare.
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
    return;
}
