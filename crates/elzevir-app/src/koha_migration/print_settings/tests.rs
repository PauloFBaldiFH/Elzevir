// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's templates and printer profiles read from a dump (labels.md, items 27 to 29), with
//! fictional rows.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const TABLES: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
CREATE TABLE `creator_templates` (`template_id` int(4), `profile_id` int(4),
  `template_code` char(100), `template_desc` char(100), `page_width` float,
  `page_height` float, `label_width` float, `label_height` float, `top_text_margin` float,
  `left_text_margin` float, `top_margin` float, `left_margin` float, `cols` int(2),
  `rows` int(2), `col_gap` float, `row_gap` float, `units` char(20), `creator` char(15));
CREATE TABLE `printers_profile` (`profile_id` int(4), `printer_name` varchar(40),
  `template_id` int(4), `paper_bin` varchar(20), `offset_horz` float, `offset_vert` float,
  `creep_horz` float, `creep_vert` float, `units` char(20), `creator` char(15));
";

const ROWS: &str = "
INSERT INTO `creator_templates` VALUES
  (4,0,'Lombada fictícia','5 colunas',21.1,29.8,3.8,2.12,0.2,1.4,2.03,0.4,5,13,0.3,0,'CM','Labels'),
  (2,3,'Cartão fictício','Default description',612,792,243,153,9,9,36,54,2,4,18,18,'POINT','Patroncards'),
  (7,0,'','',8.5,11,2.625,1,0,0.1,0.5,0.1875,3,10,0.125,0,'INCH','Labels'),
  (8,0,'Folha em furlongs','',1,1,1,1,0,0,0,0,1,1,0,0,'FURLONG','Labels'),
  (9,0,'Começa fora','',210,297,38,21,0,0,10,180,2,13,2.5,0,'MM','Labels'),
  (10,0,'Passa da borda','',21.1,29.8,3.8,2.1,0.15,0.35,2.5,0.96,5,13,0.3,0.01,'CM','Labels'),
  (11,0,'Criador estranho','',210,297,38,21,0,0,10,10,1,1,0,0,'MM','Cardcreator'),
  (12,5,'Perfil recusado','',210,297,38,21,0,0,10,10,1,1,0,0,'MM','Labels');
INSERT INTO `printers_profile` VALUES
  (3,'Laser fictícia',2,'Bandeja 2',1.5,-0.75,0,0.1,'MM','Patroncards'),
  (6,'Jato fictício',7,'Bypass',0,0,0,0,'AGATE','Labels'),
  (5,'Desalinhada',12,'Bypass',51,0,0,0,'MM','Labels'),
  (1,'',4,'',0,0,0,0,'POINT','Labels');
";

fn read() -> (KohaPrintBatch, PrintSettingsRead) {
    plan(
        format!("{TABLES}{ROWS}").as_bytes(),
        date(2026, 12, 11),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .print_batch()
}

fn micrometres(unit: KohaUnit, text: &str) -> Option<i64> {
    unit.length(text).map(Length::micrometres)
}

#[test]
fn lengths_convert_exactly_from_every_koha_unit() {
    assert_eq!(micrometres(KohaUnit::Centimetre, "3.8"), Some(38_000));
    // A single-precision float read back with more digits rounds to the same micrometre.
    assert_eq!(
        micrometres(KohaUnit::Centimetre, "3.7999999523"),
        Some(38_000)
    );
    assert_eq!(micrometres(KohaUnit::Millimetre, "-0.25"), Some(-250));
    assert_eq!(micrometres(KohaUnit::Inch, "1.5"), Some(38_100));
    assert_eq!(micrometres(KohaUnit::Point, "72"), Some(25_400));
    assert_eq!(micrometres(KohaUnit::Agate, "14"), Some(25_400));
    // 1 point is 352.7 µm, rounded half away from zero both ways.
    assert_eq!(micrometres(KohaUnit::Point, "1"), Some(353));
    assert_eq!(micrometres(KohaUnit::Point, "-1"), Some(-353));
    assert_eq!(micrometres(KohaUnit::Millimetre, "0.0005"), Some(1));
    assert_eq!(micrometres(KohaUnit::Millimetre, "-0.0005"), Some(-1));
    assert_eq!(micrometres(KohaUnit::Millimetre, "2.5e1"), Some(25_000));
    assert_eq!(micrometres(KohaUnit::Centimetre, "1e-05"), Some(0));
    assert_eq!(micrometres(KohaUnit::Millimetre, "+.5"), Some(500));
    assert_eq!(micrometres(KohaUnit::Millimetre, "0"), Some(0));
}

#[test]
fn what_is_not_a_number_is_refused() {
    for text in [
        "", " ", "abc", "1.2.3", "--1", "1e", ".", "e5", "1,5", "1e99",
    ] {
        assert_eq!(micrometres(KohaUnit::Millimetre, text), None, "{text:?}");
    }
    assert_eq!(micrometres(KohaUnit::Millimetre, &"9".repeat(41)), None);
    assert_eq!(micrometres(KohaUnit::Millimetre, "9999999999999999"), None);
}

#[test]
fn units_are_koha_codes_and_agates_show_as_points() {
    assert_eq!(KohaUnit::from_code("CM"), Some(KohaUnit::Centimetre));
    assert_eq!(KohaUnit::from_code("cm"), None);
    assert_eq!(KohaUnit::Agate.shown(), LengthUnit::Point);
    assert_eq!(KohaUnit::Millimetre.shown(), LengthUnit::Millimetre);
}

#[test]
fn templates_become_sheets_of_their_creator() {
    let (batch, _) = read();
    let numbers: Vec<u64> = batch.sheets.iter().map(|sheet| sheet.koha_id).collect();
    assert_eq!(numbers, [2, 4, 7, 10, 12]);
    let labels = &batch.sheets[1];
    assert_eq!(labels.kind, SheetKind::Labels);
    assert_eq!(labels.name, "Lombada fictícia");
    assert_eq!(labels.description.as_deref(), Some("5 colunas"));
    assert_eq!(labels.unit, LengthUnit::Centimetre);
    let geometry = labels.sheet.geometry();
    assert_eq!(geometry.page_width, Length::from_micrometres(211_000));
    assert_eq!(geometry.label_height, Length::from_micrometres(21_200));
    assert_eq!(geometry.top_padding, Length::from_micrometres(2_000));
    assert_eq!(geometry.left_padding, Length::from_micrometres(14_000));
    assert_eq!(geometry.top_margin, Length::from_micrometres(20_300));
    assert_eq!(geometry.column_gap, Length::from_micrometres(3_000));
    assert_eq!((geometry.columns, geometry.rows), (5, 13));
    let card = &batch.sheets[0];
    assert_eq!(card.kind, SheetKind::Cards);
    assert_eq!(card.description.as_deref(), Some("Default description"));
    assert_eq!(card.unit, LengthUnit::Point);
    assert_eq!(
        card.sheet.geometry().page_width,
        Length::from_micrometres(215_900)
    );
}

#[test]
fn a_sheet_takes_its_own_profile_or_the_profile_naming_it() {
    let (batch, _) = read();
    let profiles: Vec<(u64, Option<u64>)> = batch
        .sheets
        .iter()
        .map(|sheet| (sheet.koha_id, sheet.profile))
        .collect();
    // 2 names profile 3; 4 and 7 name none, and profiles 1 and 6 name them; 10 has none;
    // 12 names profile 5, which is refused, so it comes without an adjustment.
    assert_eq!(
        profiles,
        [
            (2, Some(3)),
            (4, Some(1)),
            (7, Some(6)),
            (10, None),
            (12, None)
        ]
    );
}

#[test]
fn profiles_become_adjustments() {
    let (batch, read) = read();
    let numbers: Vec<u64> = batch.adjustments.iter().map(|a| a.koha_id).collect();
    assert_eq!(numbers, [1, 3, 6]);
    let laser = &batch.adjustments[1];
    assert_eq!(laser.name, "Laser fictícia");
    assert_eq!(laser.tray.as_deref(), Some("Bandeja 2"));
    assert_eq!(laser.unit, LengthUnit::Millimetre);
    assert_eq!(
        [
            AdjustmentLength::OffsetAcross,
            AdjustmentLength::OffsetDown,
            AdjustmentLength::CreepAcross,
            AdjustmentLength::CreepDown,
        ]
        .map(|which| laser.adjustment.length(which).micrometres()),
        [1_500, -750, 0, 100]
    );
    assert_eq!(batch.adjustments[0].name, "Koha profile 1");
    assert_eq!(batch.adjustments[0].tray, None);
    assert_eq!(batch.adjustments[2].unit, LengthUnit::Point);
    assert_eq!(read.profiles_named, [1]);
}

#[test]
fn what_the_rules_refuse_is_left_out_by_number_name_and_reason() {
    let (batch, read) = read();
    let left: Vec<(u64, &LeftOut)> = read
        .templates_left
        .iter()
        .map(|row| (row.koha_id, &row.reason))
        .collect();
    assert_eq!(
        left,
        [
            (8, &LeftOut::Unit(Some("FURLONG".to_owned()))),
            (
                9,
                &LeftOut::Sheet(vec![SheetRefusal::StartsOffPage {
                    axis: Axis::Across,
                    overflow: Length::from_micrometres(10_500),
                }])
            ),
            (11, &LeftOut::Creator(Some("Cardcreator".to_owned()))),
        ]
    );
    assert_eq!(
        read.templates_left[0].name.as_deref(),
        Some("Folha em furlongs")
    );
    assert_eq!(read.profiles_left.len(), 1);
    assert_eq!(read.profiles_left[0].koha_id, 5);
    assert_eq!(
        read.profiles_left[0].reason,
        LeftOut::Adjustment(vec![AdjustmentRefusal(AdjustmentLength::OffsetAcross)])
    );
    assert_eq!(batch.adjustments.len(), 3);
}

#[test]
fn nameless_templates_are_named_and_overflows_are_reported() {
    let (batch, read) = read();
    let inches = batch.sheets.iter().find(|s| s.koha_id == 7).unwrap();
    assert_eq!(inches.name, "Koha template 7");
    assert_eq!(inches.description, None);
    assert_eq!(read.templates_named, [7]);
    // Template 10 ends 0.6 mm past the page's right edge and 1.2 mm past its bottom: it
    // comes, with the warnings staff see.
    assert_eq!(
        read.overflows,
        [
            (10, Axis::Across, Length::from_micrometres(600)),
            (10, Axis::Down, Length::from_micrometres(1_200)),
        ]
    );
}

#[test]
fn long_names_and_trays_are_cut() {
    let long = "N".repeat(MAX_NAME + 5);
    let dump = format!(
        "{TABLES}INSERT INTO `printers_profile` VALUES (1,'{long}',0,'{tray}',0,0,0,0,'MM','Labels');",
        tray = "T".repeat(MAX_TRAY + 1)
    );
    let (batch, read) = plan(
        dump.as_bytes(),
        date(2026, 12, 11),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .print_batch();
    assert_eq!(batch.adjustments[0].name.chars().count(), MAX_NAME);
    assert_eq!(
        batch.adjustments[0].tray.as_deref().map(str::len),
        Some(MAX_TRAY)
    );
    assert_eq!(read.texts_cut, 2);
}
