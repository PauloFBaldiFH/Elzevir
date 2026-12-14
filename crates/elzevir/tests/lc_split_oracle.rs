// SPDX-License-Identifier: GPL-3.0-or-later
//! The Library of Congress call number split against Koha (docs/specs/catalog/labels.md,
//! items 76 to 78, part f5): the lines Koha's labels print for fictional call numbers that
//! try every branch of `Library::CallNumber::LC`, and the split the switch takes from the
//! oracle's classification settings. The recording comes from
//! `tools/koha-parity/lc_split.pl`.
use std::collections::BTreeMap;

use elzevir_app::koha_migration::plan;
use elzevir_domain::label_design::{CallNumberSplit, Part};
use elzevir_domain::labels::split_lc_call_number;
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
const ORACLE: &str = include_str!("data/koha-lc-split-oracle.sql");

/// A fictional spine layout that splits the call number.
const LAYOUT: &str = "
CREATE TABLE `creator_layouts` (`layout_id` int(4), `barcode_type` char(100),
  `printing_type` char(32), `layout_name` char(25), `guidebox` int(1), `oblique_title` int(1),
  `font` char(10), `font_size` int(4), `scale_width` decimal(28,6),
  `scale_height` decimal(28,6), `callnum_split` int(1), `text_justify` char(1),
  `format_string` varchar(210), `creator` char(15));
INSERT INTO `creator_layouts` VALUES (1,'CODE39','BIB','Lombada fictícia',0,0,'TR',9,
  0.800000,0.010000,1,'L','itemcallnumber','Labels');
";

/// The recorded comment lines of `kind`, each as its tab-separated fields.
fn recorded(kind: &str) -> impl Iterator<Item = Vec<&'static str>> + '_ {
    ORACLE.lines().filter_map(move |line| {
        let fields: Vec<&str> = line.split('\t').collect();
        (fields.first() == Some(&kind)).then(|| fields.into_iter().skip(1).collect())
    })
}

#[test]
fn every_call_number_prints_the_lines_koha_prints() {
    let mut checked = 0;
    for fields in recorded("-- label") {
        let (call_number, koha) = fields.split_first().unwrap();
        assert_eq!(split_lc_call_number(call_number), koha, "{call_number}");
        checked += 1;
    }
    assert_eq!(checked, 47);
    // Where Koha's LC split gives lines, they are the label's.
    for fields in recorded("-- lcc") {
        let (call_number, koha) = fields.split_first().unwrap();
        if !koha.is_empty() {
            assert_eq!(split_lc_call_number(call_number), koha, "{call_number}");
        }
    }
}

#[test]
fn the_switch_splits_as_the_oracle_s_default_source() {
    let mut dump = plan(
        format!("{PATRONS}\n{ORACLE}\n{LAYOUT}").as_bytes(),
        date(2026, 12, 14),
        &TimeZone::UTC,
    )
    .unwrap();
    // The Items' sources come as the recording counts them.
    dump.split_sources.item_sources = recorded("-- items")
        .filter(|fields| !fields[0].is_empty())
        .map(|fields| (fields[0].to_owned(), fields[1].parse().unwrap()))
        .collect::<BTreeMap<_, _>>();
    let (designs, read) = dump.label_designs();
    let split = read.split.unwrap();
    let koha = recorded("-- routine").next().unwrap();
    assert_eq!(split.source.as_deref(), Some(koha[0]));
    assert_eq!(split.routine, koha[1]);
    assert_eq!(split.split, Some(CallNumberSplit::Dewey));
    assert_eq!(split.other_items, 0, "every Item names ddc or none");
    let spine = designs.first().unwrap();
    let element = spine.design.elements.first().unwrap();
    assert_eq!(element.parts, [Part::CallNumber]);
    assert_eq!(element.split, Some(CallNumberSplit::Dewey));
}
