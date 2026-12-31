#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha does with the value of a patron attribute that is for another category
# than the patron's (docs/specs/circulation/patron-attributes.md, items 11 and 11a), in
# `crates/elzevir-store/tests/data/koha-other-category-fields-oracle.tsv`: an edit that
# changes only the phone, a change of category and back, a mandatory attribute of the other
# category, a value left out of the form, a patron who had none, and a spreadsheet.
#
# An edit goes the way of `members/memberentry.pl`: `patron_attributes_form` builds the
# inputs, every one with a value is posted, since `update_category_code` in `members.js`
# only hides those of another category, and `Koha::Patron->extended_attributes` stores them.
#
# The preferences are given to this process only, through Koha's `OVERRIDE_SYSPREF_`
# variable, so none is written. A fictional branch, categories, attribute types and patrons
# are inserted inside one transaction that is undone at the end, so the copy keeps none of
# them; only the next ids move on. No other patron is read. Run it on the disposable oracle
# only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use Koha::Database;
use Koha::Patron;
use Koha::Patron::Attribute::Types;
use Koha::Patrons;
use Koha::Patrons::Import;

my ( $branch, $pupil, $visitor ) = ( 'FICTOCF', 'FICTOCFA', 'FICTOCFB' );
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my %preference = (
    BorrowersLog                 => 0,
    CardnumberLog                => 0,
    EnhancedMessagingPreferences => 0,
    ExtendedPatronAttributes     => 1,
    TrackLastPatronActivityTriggers => '',
    autoMemberNum                => 0,
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %preference } = values %preference;

# Takes what the page gives its template.
package Kept {
    sub new   { return bless {}, shift }
    sub param { my ( $self, %given ) = @_; @{$self}{ keys %given } = values %given; return }
}

package main;

say "# Koha " . C4::Context->preference('Version')
    . " on the oracle: tools/koha-parity/other_category_fields.pl";
say "# case\tvalues held after";

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $branch );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod)
          VALUES (?, 'Ficticia', 'A', 12)}, {}, $_
    ) for $pupil, $visitor;
    $dbh->do(
        q{INSERT INTO borrower_attribute_types (code, description, category_code, class)
          VALUES ('FICTCOURSE', 'Curso ficticio', ?, ''), ('FICTLOCKER', 'Armario ficticio', NULL, '')},
        {}, $pupil
    );
    C4::Context->set_userenv( 1, 'oracle', 0, 'Oracle', 'Oracle', $branch, 'Ficticia', 0, '', '', '' );

    my $number = 0;
    my $patron = sub {
        my ( $category, @values ) = @_;
        $number++;
        my $new = Koha::Patron->new(
            {
                categorycode => $category, branchcode => $branch, surname => 'Ficticio',
                cardnumber   => "$branch$number", dateexpiry => '2099-12-31',
            }
        )->store;
        $new->extended_attributes( \@values ) if @values;
        return $new->get_from_storage;
    };
    my $course = { code => 'FICTCOURSE', attribute => 'Letras' };
    my $locker = { code => 'FICTLOCKER', attribute => '7' };
    # The inputs of the form that have a value, as the page posts them.
    my $posted = sub {
        my ($edited) = @_;
        my $page = Kept->new;
        Koha::Patron::Attribute::Types::patron_attributes_form( $page,
            $edited->extended_attributes->unblessed, 'edit_form' );
        my @inputs = map { @{ $_->{items} } } @{ $page->{patron_attributes} };
        return [
            map  { { code => $_->{code}, attribute => $_->{value} } }
            grep { defined $_->{value} && $_->{value} ne '' } @inputs
        ];
    };
    my $edit = sub {
        my ( $edited, $attributes, %changed ) = @_;
        my $answer = eval {
            $edited->set( \%changed )->store;
            $edited->extended_attributes($attributes);
            1;
        };
        return $answer ? '' : ( ref $@ || 'died' );
    };
    my $tell = sub {
        my ( $case, $told, $refused ) = @_;
        my @held = map { $_->code . '=' . $_->attribute } $told->get_from_storage->extended_attributes->as_list;
        say join "\t", $case, join( ', ', sort @held ) || 'none', $refused || ();
    };

    my $moved = $patron->( $pupil, $course, $locker );
    $tell->( 'enrolled in the category', $moved );
    my $said = $edit->( $moved, $posted->($moved), categorycode => $visitor );
    $tell->( 'moved to another category', $moved, $said );
    $said = $edit->( $moved, $posted->($moved), phone => '4433221100' );
    $tell->( 'then only the phone changed', $moved, $said );
    $said = $edit->( $moved, $posted->($moved), categorycode => $pupil );
    $tell->( 'then back to the category', $moved, $said );

    my $emptied = $patron->( $visitor, $course, $locker );
    $said = $edit->( $emptied, [$locker] );
    $tell->( 'the value left out of what is posted', $emptied, $said );

    my $without = $patron->($visitor);
    $said = $edit->( $without, [$course] );
    $tell->( 'a patron of another category who had none', $without, $said );

    $dbh->do(q{UPDATE borrower_attribute_types SET mandatory = 1 WHERE code = 'FICTCOURSE'});
    my $free = $patron->( $visitor, $locker );
    $said = $edit->( $free, $posted->($free), phone => '4433221100' );
    $tell->( 'mandatory in the other category only', $free, $said );
    $dbh->do(q{UPDATE borrower_attribute_types SET mandatory = 0 WHERE code = 'FICTCOURSE'});

    for my $preserve ( 0, 1 ) {
        my $listed = $patron->( $visitor, $course, $locker );
        my $sheet  = "cardnumber,surname,branchcode,categorycode,patron_attributes\n"
            . $listed->cardnumber . ",Ficticio,$branch,$visitor,FICTLOCKER:8\n";
        open my $handle, '<', \$sheet or die "$!\n";
        my $done = Koha::Patrons::Import->new->import_patrons(
            {
                file                         => $handle, defaults => {}, matchpoint => 'cardnumber',
                overwrite_cardnumber         => 1, overwrite_passwords => 0, preserve_fields => [],
                preserve_extended_attributes => $preserve, send_welcome => 0, dry_run => 0,
            }
        );
        $tell->(
            $preserve ? 'a spreadsheet that preserves the others' : 'a spreadsheet that names one', $listed,
            $done->{overwritten} ? '' : 'not overwritten'
        );
    }
    1;
} or print "# failed: $@";
$schema->storage->txn_rollback;
say '# undone';
