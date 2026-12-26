#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha writes in an Item and in `course_items` while the Item is set aside for a
# course (`C4::CourseReserves`), for the evolution roadmap item W6-01
# (docs/specs/circulation/course-reserves.md), in
# `crates/elzevir-domain/tests/data/koha-course-reserves-oracle.tsv`: a course switched on and
# off, one Item in two courses that ask for different values, an Item edited in the middle,
# what the course changes about it edited in the middle, and a course on the record alone.
# The migration from Koha reads these same rows.
#
# Fictional branches, Item types, records, Items and courses are inserted inside one
# transaction that is undone at the end, and the next ids are put back. Nothing is sent:
# jobs and the index are cut off. It prints one tab-separated line per step:
#   case, step, then of the Item: item type, collection, location, home branch, holding
#   branch; then of the course: whether it is in force, the values it asks for and the
#   values it stored, each as `type/collection/location/home/holding`, `~` where the field
#   is not changed and `-` where there is no value
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use C4::Context;
use C4::Biblio qw( AddBiblio );
use C4::CourseReserves
    qw( DelCourseReserve GetCourseItem ModCourse ModCourseItem ModCourseReserve );
use Koha::Database;
use Koha::Item;
use Koha::Items;
use MARC::Record;

my @FIELDS = qw( itype ccode location homebranch holdingbranch );
my %SHORT  = ( type => 'itype', collection => 'ccode', location => 'location', home => 'homebranch', holding => 'holdingbranch' );
my ( $own, $course ) = qw( FICTRA FICTRB );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
{
    no warnings qw( redefine once );
    require Koha::BackgroundJob;
    require Koha::SearchEngine::Indexer;
    *Koha::BackgroundJob::enqueue = sub { return };
    *C4::Biblio::ModZebra         = sub { return };
}

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/course_reserves.pl';
say join "\t", '# case', 'step', 'item', 'in force', 'asked', 'stored';

my @counted = qw(
    biblio biblioitems biblio_metadata items courses course_items course_reserves
    zebraqueue action_logs
);
my %next = map {
    $_ => $dbh->selectrow_array(
        'SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?', {}, $_
    )
} @counted;

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ ) for $own, $course;
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description) VALUES (?, 'Ficticio')}, {}, $_ ) for qw( FICTLONG FICTCURT FICTHORA );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $own, 'Ficticia', 0, '', '', '' );
    my $case = '';
    my $made = 0;
    my $item = sub {
        ($case) = @_;
        my ($biblionumber) = AddBiblio( MARC::Record->new, '' );
        return Koha::Item->new(
            {
                biblionumber => $biblionumber, homebranch => $own, holdingbranch => $own, itype => 'FICTLONG',
                ccode        => 'GERAL', location => 'ESTANTE', barcode => 'FICT' . ++$made,
            }
        )->store;
    };
    my $new_course = sub {
        my ($enabled) = @_;
        return ModCourse( course_name => 'Curso Ficticio', enabled => $enabled );
    };
    my $ask = sub {
        my ( $of, %change ) = @_;
        my %params = map { $SHORT{$_} => $change{$_}, $SHORT{$_} . '_enabled' => 1 } keys %change;
        $params{ $_ . '_enabled' } //= 0 for @FIELDS;
        return ModCourseItem( %$of, %params );
    };
    my $show = sub {
        my ( $step, $what ) = @_;
        my $now = Koha::Items->find( $what->itemnumber );
        my $ci  = GetCourseItem( itemnumber => $what->itemnumber );
        my $say = sub { my ($value) = @_; return defined $value ? $value eq '' ? "''" : $value : '-' };
        say join "\t", $case, $step, join( '/', map { $say->( $now->$_ ) } @FIELDS ),
            $ci
            ? (
            $ci->{enabled},
            map {
                my $kind = $_;
                join '/', map { $ci->{"${_}_enabled"} ? $say->( $ci->{ $_ . $kind } ) : '~' } @FIELDS
            } '', '_storage'
            )
            : ( '-', '-', '-' );
    };
    my $edit = sub {
        my ( $what, %fields ) = @_;
        Koha::Items->find( $what->itemnumber )->set( \%fields )->store;
    };

    # A course switched on, off, and on again.
    my $it  = $item->('one course');
    my $one = $new_course->('yes');
    $show->( 'before', $it );
    my $ci = $ask->( { itemnumber => $it->itemnumber }, type => 'FICTCURT', location => 'RESERVA' );
    $show->( 'what to change is said', $it );
    my $cr = ModCourseReserve( course_id => $one, ci_id => $ci );
    $show->( 'the Item enters the course', $it );
    ModCourse( course_id => $one, enabled => 'no' );
    $show->( 'the course is switched off', $it );
    ModCourse( course_id => $one, enabled => 'yes' );
    $show->( 'the course is switched on again', $it );
    DelCourseReserve( cr_id => $cr );
    $show->( 'the Item leaves the course', $it );

    # Every field, and what is empty.
    $it = $item->('every field');
    $edit->( $it, ccode => undef, location => undef );
    $one = $new_course->('yes');
    $ci  = $ask->(
        { itemnumber => $it->itemnumber },
        type => 'FICTCURT', collection => 'CURSO', location => 'RESERVA', home => $course, holding => $course
    );
    ModCourseReserve( course_id => $one, ci_id => $ci );
    $show->( 'the Item enters the course', $it );
    ModCourse( course_id => $one, enabled => 'no' );
    $show->( 'the course is switched off', $it );

    # One Item in two courses: the second asks for other values.
    $it  = $item->('two courses');
    $one = $new_course->('yes');
    my $two = $new_course->('yes');
    $ci = $ask->( { itemnumber => $it->itemnumber }, type => 'FICTCURT' );
    ModCourseReserve( course_id => $one, ci_id => $ci );
    $show->( 'the Item enters the first', $it );
    $ci = $ask->( { itemnumber => $it->itemnumber }, type => 'FICTHORA', location => 'RESERVA' );
    ModCourseReserve( course_id => $two, ci_id => $ci );
    $show->( 'the Item enters the second, with other values', $it );
    ModCourse( course_id => $two, enabled => 'no' );
    $show->( 'the second is switched off', $it );
    ModCourse( course_id => $one, enabled => 'no' );
    $show->( 'the first is switched off', $it );

    # The Item edited while the course is on.
    $it  = $item->('edited meanwhile');
    $one = $new_course->('yes');
    $ci  = $ask->( { itemnumber => $it->itemnumber }, type => 'FICTCURT', location => 'RESERVA' );
    ModCourseReserve( course_id => $one, ci_id => $ci );
    $edit->( $it, itype => 'FICTHORA', ccode => 'NOVA', location => 'OUTRA' );
    $show->( 'the Item is edited', $it );
    ModCourse( course_id => $one, enabled => 'no' );
    $show->( 'the course is switched off', $it );

    # What the course changes, edited while it is on.
    $it  = $item->('change edited');
    $one = $new_course->('yes');
    $ci  = $ask->( { itemnumber => $it->itemnumber }, type => 'FICTCURT' );
    ModCourseReserve( course_id => $one, ci_id => $ci );
    $ask->( { itemnumber => $it->itemnumber }, type => 'FICTHORA', location => 'RESERVA' );
    $show->( 'another type, and the location too', $it );
    $ask->( { itemnumber => $it->itemnumber }, location => 'RESERVA' );
    $show->( 'the type no longer', $it );
    ModCourse( course_id => $one, enabled => 'no' );
    $show->( 'the course is switched off', $it );

    # A course that is off when the Item enters it.
    $it  = $item->('course off');
    $one = $new_course->('no');
    $ci  = $ask->( { itemnumber => $it->itemnumber }, type => 'FICTCURT' );
    ModCourseReserve( course_id => $one, ci_id => $ci );
    $show->( 'the Item enters the course', $it );

    # The record alone, which names no Item.
    $it  = $item->('record alone');
    $one = $new_course->('yes');
    $ci  = $ask->( { biblionumber => $it->biblionumber } );
    my $entered = eval { ModCourseReserve( course_id => $one, ci_id => $ci ); 1 };
    my ( $kept, $on ) = $dbh->selectrow_array( 'SELECT itemnumber, enabled FROM course_items WHERE ci_id = ?', {}, $ci );
    say join "\t", $case, 'the record enters the course', $entered ? 'entered' : 'refused', $on, $kept // 'no Item', '-';
    1;
} or warn $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for grep { $next{$_} } @counted;
