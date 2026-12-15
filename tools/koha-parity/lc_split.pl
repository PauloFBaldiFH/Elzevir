#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records Koha's Library of Congress call number split (docs/specs/catalog/labels.md, items
# 76 to 78, part f5): for fictional call numbers that try every branch of
# `Library::CallNumber::LC` and the cases of Koha's `t/Labels_split_lccn.t`, the lines
# `C4::ClassSplitRoutine::LCC::split_callnumber` gives, and the lines a label prints, which
# `C4::Labels::Label::draw_label_text` takes from the generic split when the LC split gives
# none, and from the whole call number when that gives none either. It also records how
# Koha chooses the split for labels on this instance: the `DefaultClassificationSource`
# preference, the `class_sources` and `class_split_rules` rows (settings, no personal data),
# the routine `draw_label_text` reads for the default source, and how many Items name each
# classification source (counts only). The output reads as a dump: the settings as
# `systempreferences`, `class_sources` and `class_split_rules` rows, then comment lines,
# tab-separated:
#   -- lcc      call number  line  line ...   (split_callnumber)
#   -- label    call number  line  line ...   (what the label prints)
#   -- routine  source  routine                (the default source's split routine)
#   -- items    source  count                  (Items by cn_source, the empty one as "")
# It only reads. Run it on the disposable oracle only, with
# `printf 'perl lc_split.pl\n' | koha-shell library > koha-lc-split-oracle.sql`.
use Modern::Perl;
use utf8;
use C4::ClassSplitRoutine::Generic;
use C4::ClassSplitRoutine::LCC;
use C4::Context;
use Koha::ClassSources;
use Koha::ClassSplitRules;

binmode STDOUT, ':encoding(UTF-8)';

# Fictional call numbers: Koha's tests, then every branch of the pattern.
my @call_numbers = (
    'HE8700.7 .P6T44 1983',
    'BS2545.E8 H39 1996',
    'NX512.S85 A4 2006',
    'QH541.15.C6 C25 2012',
    '123 ABC FOO BAR',
    'DVD-ROM PN1997 .C37',
    'VIDEO-D PN1997.2 .S7',
    'CD-ROM QA76.9 .D3',
    'TAPE-C ML410 .B4',
    'VIDEO-DDVD-ROM PN1997',
    'KF 4558 15th .A2',
    'KF4558 2nd .A2 1999',
    'E185.61 3rd .K5',
    'QA76.73 .J38 .S3 .B4 2004 v. 2',
    'QA76.73 .J38 S3 B4 C5 2004',
    'PS3545 .I345 Z',
    'PS3545.I345Z5',
    'PS3545 .I',
    'KF',
    'Q',
    'QA76',
    'QA76.0',
    'QA76.0 .B4',
    'QA 76 . 5 .B4',
    'QA76.5.B4',
    'ABCD123 .X4',
    'he8700.7 p6',
    'Qa76 .b4',
    'QA76.73.25 X1',
    'QA76.73.25',
    'Q 1.2.3',
    '0',
    '100',
    '12ab3c d',
    '1-2a',
    '869.3 A474d v.2 ex.3',
    'HE8700.7 .P6T44 1983 c.2 v.3',
    'BS2545.E8 H39 1996 copy 1',
    'NX512.S85 A4 2006 0',
    'R 0',
    'QA76.9 .D3 ç 2001',
    'Q1 é',
    'G 1234.5 .A1 B2 C3 D4 extra words here',
    'M 1.20 .A12 1990',
    'PN 1997 .A1 .B2 .C3 .D4',
    'Z 699.5',
    'N 7 .A1 2001-2002',
);

for my $call_number (@call_numbers) {
    my @lines = C4::ClassSplitRoutine::LCC::split_callnumber($call_number);
    say join "\t", '-- lcc', $call_number, @lines;

    # C4::Labels::Label::draw_label_text for the routines LCC and nlm.
    my @label = @lines;
    @label = C4::ClassSplitRoutine::Generic::split_callnumber($call_number) unless @label;
    push @label, $call_number unless @label;
    say join "\t", '-- label', $call_number, @label;
}

my $dbh = C4::Context->dbh;
my $quote = sub { my ($value) = @_; defined $value ? $dbh->quote($value) : 'NULL' };
my $default = C4::Context->preference('DefaultClassificationSource');
say 'CREATE TABLE `systempreferences` (`variable` varchar(50), `value` mediumtext);';
say 'INSERT INTO `systempreferences` VALUES (\'DefaultClassificationSource\','
    . $quote->($default) . ');'
    if defined $default;
say 'CREATE TABLE `class_sources` (`cn_source` varchar(10), `class_split_rule` varchar(10));';
for my $source ( Koha::ClassSources->search( {}, { order_by => 'cn_source' } )->as_list ) {
    say 'INSERT INTO `class_sources` VALUES (' . join( ',', map { $quote->($_) } $source->cn_source,
        $source->class_split_rule ) . ');';
}
say 'CREATE TABLE `class_split_rules` (`class_split_rule` varchar(10), `split_routine` varchar(30));';
for my $rule ( Koha::ClassSplitRules->search( {}, { order_by => 'class_split_rule' } )->as_list ) {
    say 'INSERT INTO `class_split_rules` VALUES ('
        . join( ',', map { $quote->($_) } $rule->class_split_rule, $rule->split_routine ) . ');';
}

# The routine C4::Labels::Label::draw_label_text reads for an Item without its own source.
my $class_source = Koha::ClassSources->find($default);
my $routine;
if ($class_source) {
    $routine = Koha::ClassSplitRules->find( $class_source->class_split_rule )->split_routine;
} else {
    $routine = $default;
}
say join "\t", '-- routine', $default // '', $routine // '';

my $counts = $dbh->selectall_arrayref(
    'SELECT COALESCE(cn_source, \'\'), COUNT(*) FROM items GROUP BY COALESCE(cn_source, \'\') ORDER BY 1');
say join "\t", '-- items', @$_ for @$counts;
