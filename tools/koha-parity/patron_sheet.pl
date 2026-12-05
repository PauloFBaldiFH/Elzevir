#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs Koha's patron import (`Koha::Patrons::Import::import_patrons`, as
# `misc/import_patrons.pl --confirm` calls it) one line of the sheet at a time, in order,
# and prints the report in the shape of `elzevir import-patron-sheet`: the totals, then
# each refused line by its number with Koha's key and column, the guarantors left out and
# the restrictions added (docs/specs/circulation/patron-sheet.md, item 16). One line at a
# time is the only way to know the line of each error, since Koha gives most errors
# without one; Koha reads one line at a time too, so the outcome is the same. Run it on
# the disposable oracle only, with `koha-shell library -c`, after a backup.
use Modern::Perl;
use Getopt::Long;
use Text::CSV;
use Koha::Patrons;
use Koha::Patrons::Import;
use Koha::Patron::Relationships;
use Koha::Patron::Restrictions;

my ( %defaults, $matchpoint, $overwrite, @preserve, $update, $from_today, $from_existing,
    $ext_preserve );
GetOptions(
    'matchpoint=s'                 => \$matchpoint,
    'default=s'                    => \%defaults,
    'overwrite'                    => \$overwrite,
    'preserve-field=s'             => \@preserve,
    'preserve-extended-attributes' => \$ext_preserve,
    'update-expiration'            => \$update,
    'expiration-from-today'        => \$from_today,
    'expiration-from-existing'     => \$from_existing,
) or die "bad options\n";
my $file = shift or die "the sheet is required\n";
open my $in, '<', $file or die "$file: $!\n";
my @lines = <$in>;
close $in;
my $header = shift @lines;
my $csv    = Text::CSV->new( { binary => 1 } );
$csv->parse($header) or die "the header does not parse\n";
my @columns = map { s/\s//gr } $csv->fields;
my %at      = map { $columns[$_] => $_ } 0 .. $#columns;

my %totals = map { $_ => 0 } qw(imported overwritten already_in_db invalid);
my ( @report, $restrictions );
my $number = 1;
for my $line (@lines) {
    $number++;
    my $one = $header . $line;
    open my $handle, '<', \$one or die "$!\n";
    my $before = Koha::Patron::Restrictions->search->count;
    my $done   = eval {
        Koha::Patrons::Import->new->import_patrons(
            {
                file                            => $handle,
                defaults                        => \%defaults,
                matchpoint                      => $matchpoint,
                overwrite_cardnumber            => $overwrite,
                overwrite_passwords             => 0,
                preserve_extended_attributes    => $ext_preserve,
                preserve_fields                 => \@preserve,
                update_dateexpiry               => $update,
                update_dateexpiry_from_today    => $from_today,
                update_dateexpiry_from_existing => $from_existing,
                send_welcome                    => 0,
                dry_run                         => 0,
            }
        );
    };
    $restrictions += Koha::Patron::Restrictions->search->count - $before;
    unless ($done) {
        push @report, "  line $number: died";
        next;
    }
    $totals{$_} += $done->{$_} for keys %totals;
    for my $error ( @{ $done->{errors} } ) {
        next if $error->{name};    # `lastinvalid`, a repeat of the error before it
        if ( my $criticals = $error->{missing_criticals} ) {
            for my $critical (@$criticals) {
                my $key =
                      $critical->{badparse} ? 'badparse'
                    : $critical->{bad_date} ? "bad_date $critical->{key}"
                    :                         "missing_criticals $critical->{key}";
                push @report, "  line $number: $key";
            }
            next;
        }
        my ($key) = grep { $error->{$_} && $error->{$_} eq '1' } sort keys %$error;
        my $column =
              $key =~ /^patron_attribute/ ? ' patron_attributes'
            : $key eq 'invalid_cardnumber' ? ' cardnumber'
            :                                '';
        push @report, "  line $number: " . ( $key // 'unknown' ) . $column;
    }
    next unless exists $at{guarantor_id} && $csv->parse($line);
    my @cells     = $csv->fields;
    my $guarantor = $cells[ $at{guarantor_id} ];
    next unless $guarantor && $done->{imported} + $done->{overwritten};
    my $patron = Koha::Patrons->find( { cardnumber => $cells[ $at{cardnumber} ] } );
    my $linked = $patron
        && Koha::Patron::Relationships->search(
        { guarantee_id => $patron->id, guarantor_id => $guarantor } )->count;
    push @report, "  line $number: guarantor left out" unless $linked;
}
my $total = 0;
$total += $_ for values %totals;
say "imported $totals{imported}, overwritten $totals{overwritten}, "
    . "already in the library $totals{already_in_db}, invalid $totals{invalid}, total $total";
say for @report;
say "restrictions added: $restrictions" if $restrictions;
