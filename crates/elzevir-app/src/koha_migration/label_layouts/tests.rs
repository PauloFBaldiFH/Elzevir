// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's label layouts read from a dump and fitted to label designs (labels.md, items 50
//! and 51), with fictional rows.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const TABLES: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
CREATE TABLE `creator_layouts` (`layout_id` int(4), `barcode_type` char(100),
  `start_label` int(2), `printing_type` char(32), `layout_name` char(25), `guidebox` int(1),
  `oblique_title` int(1), `font` char(10), `font_size` int(4), `scale_width` decimal(28,6),
  `scale_height` decimal(28,6), `units` char(20), `callnum_split` int(1),
  `text_justify` char(1), `format_string` varchar(210), `layout_xml` mediumtext,
  `creator` char(15));
";

const ROWS: &str = "
INSERT INTO `creator_layouts` VALUES
  (6,'CODE39',1,'BIBBAR','Lombada fictícia',0,1,'TR',7,0.800000,0.010000,'POINT',1,'L',
   'title, itemcallnumber, \\'Biblioteca Fictícia\\', booksellerid','','Labels'),
  (2,'CODE39',1,'BAR','Só código',1,1,'TR',10,0.800000,0.010000,'POINT',0,'C','barcode','',
   'Labels'),
  (3,'COOP2OF5',1,'BIB','',0,0,'HBO',9,0.500000,0.020000,'POINT',0,'R',
   '\"author title\", callnumber, 245a 100a','','Labels'),
  (4,'CODE39',1,'BIB','Tamanho fora',0,1,'TR',80,0.800000,0.010000,'POINT',0,'L','title','',
   'Labels'),
  (5,'CODE39',1,'BIB','Nada para ler',0,1,'TR',10,0.800000,0.010000,'POINT',0,'L',
   'booksellerid','','Labels'),
  (7,'UPCE',1,'BIB','Código estranho',0,1,'TR',10,0.800000,0.010000,'POINT',0,'L','title','',
   'Labels'),
  (8,'CODE39',1,'BIB','Aspas abertas',0,1,'TR',10,0.800000,0.010000,'POINT',0,'L',
   '\"title, author','','Labels'),
  (9,'CODE39',1,'BAR','Cartão',0,1,'TR',10,0.800000,0.010000,'POINT',0,'L','barcode',
   '<opt></opt>','Patroncards');
";

fn read() -> (Vec<KohaDesign>, LayoutsRead) {
    plan(
        format!("{TABLES}{ROWS}").as_bytes(),
        date(2026, 12, 11),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .label_designs()
}

fn design(designs: &[KohaDesign], koha_id: u64) -> &KohaDesign {
    designs
        .iter()
        .find(|design| design.koha_id == koha_id)
        .unwrap()
}

#[test]
fn a_spine_layout_keeps_its_elements_and_reports_its_unknown_token() {
    let (designs, read) = read();
    let spine = design(&designs, 6);
    assert_eq!(spine.name, "Lombada fictícia");
    let expected = Design {
        arrangement: Arrangement::TextThenBarcode,
        symbology: Symbology::Code39,
        barcode_width: 800,
        bar_height: 200,
        font: FontFamily::Serif,
        size: 7,
        line_spacing: 100,
        across: Across::Left,
        down: Down::Top,
        outlines: false,
        elements: vec![
            // Koha gives the title two lines and the oblique title makes it italic.
            Element {
                style: Style::Italic,
                most_lines: 2,
                ..Element::of(Part::Title)
            },
            Element {
                split: Some(CallNumberSplit::Dewey),
                ..Element::of(Part::CallNumber)
            },
            Element::of(Part::FixedText("Biblioteca Fictícia".to_owned())),
        ],
    };
    assert_eq!(spine.design, expected);
    assert_eq!(
        read.tokens,
        [
            (
                5,
                Some("Nada para ler".to_owned()),
                "booksellerid".to_owned()
            ),
            (
                6,
                Some("Lombada fictícia".to_owned()),
                "booksellerid".to_owned()
            ),
        ]
    );
}

#[test]
fn every_column_is_fitted() {
    let (designs, read) = read();
    let barcode = design(&designs, 2);
    assert_eq!(barcode.design.arrangement, Arrangement::BarcodeOnly);
    assert_eq!(barcode.design.across, Across::Centre);
    assert!(barcode.design.outlines);
    assert_eq!(barcode.design.elements, [Element::of(Part::Barcode)]);
    // A nameless layout, Sans bold oblique, COOP 2 of 5 as itself, right aligned.
    let nameless = design(&designs, 3);
    assert_eq!(nameless.name, "Koha layout 3");
    assert_eq!(read.named, [3]);
    let fitted = &nameless.design;
    assert_eq!(fitted.symbology, Symbology::Coop2Of5);
    assert_eq!(
        (fitted.barcode_width, fitted.bar_height),
        (500, 400),
        "0.5 × 1,000 and 0.02 × 20,000"
    );
    assert_eq!(
        (fitted.font, fitted.across),
        (FontFamily::Sans, Across::Right)
    );
    let bold_italic = |parts: Vec<Part>| Element {
        parts,
        style: Style::BoldItalic,
        most_lines: 1,
        ellipsis: false,
        split: None,
    };
    assert_eq!(
        fitted.elements,
        [
            // A quoted field is one element with several parts.
            bold_italic(vec![Part::MainContributor, Part::Title]),
            // `callnumber` reads as `itemcallnumber`; the split is off.
            bold_italic(vec![Part::CallNumber]),
            bold_italic(vec![Part::Title, Part::MainContributor]),
        ]
    );
    assert_eq!(read.left.iter().filter(|row| row.koha_id == 9).count(), 0);
}

#[test]
fn layouts_the_rules_refuse_are_left_out_with_their_reason() {
    let (designs, read) = read();
    let ids: Vec<u64> = designs.iter().map(|design| design.koha_id).collect();
    assert_eq!(ids, [2, 3, 6]);
    let left: Vec<(u64, LayoutLeftOut)> = read
        .left
        .iter()
        .map(|row| (row.koha_id, row.reason.clone()))
        .collect();
    assert_eq!(
        left,
        [
            (
                4,
                LayoutLeftOut::Design(vec![DesignRefusal::OutOfRange {
                    number: elzevir_domain::label_design::DesignNumber::Size
                }])
            ),
            (5, LayoutLeftOut::Design(vec![DesignRefusal::NoElements])),
            (7, LayoutLeftOut::Symbology(Some("UPCE".to_owned()))),
            (8, LayoutLeftOut::Design(vec![DesignRefusal::NoElements])),
        ]
    );
    assert_eq!(
        read.unparsed,
        [(
            8,
            Some("Aspas abertas".to_owned()),
            "\"title, author".to_owned()
        )]
    );
}

#[test]
fn format_strings_follow_koha_s_grammar() {
    assert_eq!(
        csv_fields(" title , \"author, title\" ,barcode"),
        Some(vec![
            "title".to_owned(),
            "author, title".to_owned(),
            "barcode".to_owned()
        ])
    );
    assert_eq!(
        csv_fields("\"a \"\"b\"\"\""),
        Some(vec!["a \"b\"".to_owned()])
    );
    assert_eq!(csv_fields("\"open"), None);
    assert_eq!(csv_fields("\"closed\" after"), None);
    // A fixed text runs to the last quote and what follows it is dropped.
    assert_eq!(
        field_parts("'Sala 2' isbn").parts,
        [Part::FixedText("Sala 2".to_owned())]
    );
    assert_eq!(
        field_parts("'a' 'b'").parts,
        [Part::FixedText("a' 'b".to_owned())]
    );
    // MARC tokens are read one by one, so a fixed text may follow them.
    assert_eq!(
        field_parts("245a 'x'").parts,
        [Part::Title, Part::FixedText("x".to_owned())]
    );
    // After a column name, every word is a column name, quoted or not.
    let column_first = field_parts("title 'x'");
    assert_eq!(column_first.parts, [Part::Title]);
    assert_eq!(column_first.unknown, ["'x'"]);
    assert!(field_parts("title").title);
    assert!(!field_parts("title author").title);
}

#[test]
fn numbers_scale_and_round_half_away_from_zero() {
    assert_eq!(scaled("0.800000", 1_000), Some(800));
    assert_eq!(scaled("0.010000", 20_000), Some(200));
    assert_eq!(scaled("0.000025", 20_000), Some(1));
    assert_eq!(scaled("0.000024", 20_000), Some(0));
    assert_eq!(scaled("1e3", 1), Some(1_000));
    assert_eq!(scaled("100000", 1), Some(u16::MAX));
    assert_eq!(scaled("-1", 1), Some(0));
    assert_eq!(scaled("dez", 1), None);
}

#[test]
fn koha_font_codes_name_a_family_and_a_style() {
    assert_eq!(font("TR"), Some((FontFamily::Serif, Style::Regular)));
    assert_eq!(font("TB"), Some((FontFamily::Serif, Style::Bold)));
    assert_eq!(font("TI"), Some((FontFamily::Serif, Style::Italic)));
    assert_eq!(font("TBI"), Some((FontFamily::Serif, Style::BoldItalic)));
    assert_eq!(font("H"), Some((FontFamily::Sans, Style::Regular)));
    assert_eq!(font("HO"), Some((FontFamily::Sans, Style::Italic)));
    assert_eq!(font("C"), Some((FontFamily::Mono, Style::Regular)));
    assert_eq!(font("CBO"), Some((FontFamily::Mono, Style::BoldItalic)));
    assert_eq!(font("ZZ"), None);
}

/// The recording of `tools/koha-parity/label_symbols.pl` (labels.md, item 53).
const ORACLE: &str =
    include_str!("../../../../elzevir-domain/tests/data/koha-label-symbols-oracle.tsv");

fn oracle_lines(kind: &str) -> impl Iterator<Item = Vec<&'static str>> + '_ {
    ORACLE
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(move |fields| fields.first() == Some(&kind))
}

#[test]
fn format_strings_split_into_koha_s_fields() {
    let mut cases = 0;
    for fields in oracle_lines("fields") {
        let [_, format, koha] = fields[..] else {
            panic!("bad line {fields:?}");
        };
        // Koha names `callnumber` alone `itemcallnumber`; Elzevir reads both as the call
        // number, and an unread format string as no field.
        let ours: Vec<String> = csv_fields(format)
            .unwrap_or_default()
            .into_iter()
            .map(|field| match field.as_str() {
                "callnumber" => "itemcallnumber".to_owned(),
                _ => field,
            })
            .collect();
        let koha: Vec<&str> = if koha.is_empty() {
            Vec::new()
        } else {
            koha.split('|').collect()
        };
        assert_eq!(ours, koha, "{format:?}");
        cases += 1;
    }
    assert_eq!(cases, 10);
}

#[test]
fn fixed_texts_are_koha_s() {
    let mut cases = 0;
    for fields in oracle_lines("static") {
        let [_, field, koha] = fields[..] else {
            panic!("bad line {fields:?}");
        };
        // The Item and the record are empty, so only fixed texts print.
        let ours: String = field_parts(field)
            .parts
            .into_iter()
            .filter_map(|part| match part {
                Part::FixedText(text) => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(ours, koha, "{field:?}");
        cases += 1;
    }
    assert_eq!(cases, 6);
}

/// The split of a fictional spine layout with `extra` dumped: preferences, classification
/// sources, split rules and Items.
fn split_with(extra: &str) -> (Option<CallNumberSplit>, LayoutsRead) {
    let tables = format!(
        "{TABLES}
CREATE TABLE `systempreferences` (`variable` varchar(50), `value` mediumtext);
CREATE TABLE `class_sources` (`cn_source` varchar(10), `description` longtext,
  `used` tinyint(4), `class_sort_rule` varchar(10), `class_split_rule` varchar(10));
CREATE TABLE `class_split_rules` (`class_split_rule` varchar(10), `description` longtext,
  `split_routine` varchar(30), `split_regex` varchar(255));
CREATE TABLE `items` (`itemnumber` int(11), `barcode` varchar(20), `cn_source` varchar(10));
{ROWS}{extra}"
    );
    let (designs, read) = plan(
        tables.as_bytes(),
        date(2026, 12, 14),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .label_designs();
    let spine = design(&designs, 6);
    (spine.design.elements[1].split, read)
}

const SOURCES: &str = "
INSERT INTO `class_sources` VALUES ('ddc','',1,'dewey','dewey'),('lcc','',1,'lcc','lcc'),
  ('nlm','',1,'lcc','nlm'),('udc','',1,'generic','generic'),('loc','',1,'generic','re');
INSERT INTO `class_split_rules` VALUES ('dewey','','Dewey',''),('lcc','','LCC',''),
  ('nlm','','nlm',''),('generic','','Generic',''),('re','','RegEx','s/x/y/');
";

#[test]
fn layouts_split_by_the_default_classification_source() {
    // Without the preference and the tables, Koha's installed defaults: ddc, Dewey.
    let (split, read) = split_with("");
    assert_eq!(split, Some(CallNumberSplit::Dewey));
    let report = read.split.unwrap();
    assert_eq!((report.source, report.routine), (None, "Dewey".to_owned()));
    // LCC and NLM split by Library of Congress; Items of other sources are counted.
    let lcc = format!(
        "{SOURCES}INSERT INTO `systempreferences` VALUES ('DefaultClassificationSource','lcc');
INSERT INTO `items` VALUES (1,'b1','ddc'),(2,'b2',''),(3,'b3',NULL),(4,'b4','lcc'),
  (5,'b5','nlm'),(6,'b6','ddc'),(7,'b7','udc');"
    );
    let (split, read) = split_with(&lcc);
    assert_eq!(split, Some(CallNumberSplit::LibraryOfCongress));
    let report = read.split.unwrap();
    assert_eq!(report.source.as_deref(), Some("lcc"));
    assert_eq!(report.other_items, 3, "two ddc and one udc");
    let nlm = format!(
        "{SOURCES}INSERT INTO `systempreferences` VALUES ('DefaultClassificationSource','nlm');"
    );
    assert_eq!(split_with(&nlm).0, Some(CallNumberSplit::LibraryOfCongress));
    // A regular expression rule splits by Dewey; a generic one, as Koha, not at all.
    let regex = format!(
        "{SOURCES}INSERT INTO `systempreferences` VALUES ('DefaultClassificationSource','loc');"
    );
    let (split, read) = split_with(&regex);
    assert_eq!(split, Some(CallNumberSplit::Dewey));
    assert_eq!(read.split.unwrap().routine, "RegEx");
    let generic = format!(
        "{SOURCES}INSERT INTO `systempreferences` VALUES ('DefaultClassificationSource','udc');"
    );
    assert_eq!(split_with(&generic).0, None);
    // A source no class_sources row has is its own routine, as in Koha.
    let unknown = format!(
        "{SOURCES}INSERT INTO `systempreferences` VALUES ('DefaultClassificationSource','LCC');"
    );
    assert_eq!(
        split_with(&unknown).0,
        Some(CallNumberSplit::LibraryOfCongress)
    );
}
