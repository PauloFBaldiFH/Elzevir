// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's label templates and printer profiles written by the switch
//! (docs/specs/catalog/labels.md, items 27 to 30), with fictional rows.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::print_settings::{
    PrintSettings, PrintSettingsCommand, PrintSettingsOutput, PrintSwitched, SheetFields,
    StoredSheet, SwitchCounts, SwitchRenamed, SwitchedRow,
};
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::SheetKind;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

const TABLES: &str = "
CREATE TABLE `creator_templates` (`template_id` int(4), `profile_id` int(4),
  `template_code` char(100), `template_desc` char(100), `page_width` float,
  `page_height` float, `label_width` float, `label_height` float, `top_text_margin` float,
  `left_text_margin` float, `top_margin` float, `left_margin` float, `cols` int(2),
  `rows` int(2), `col_gap` float, `row_gap` float, `units` char(20), `creator` char(15));
CREATE TABLE `printers_profile` (`profile_id` int(4), `printer_name` varchar(40),
  `template_id` int(4), `paper_bin` varchar(20), `offset_horz` float, `offset_vert` float,
  `creep_horz` float, `creep_vert` float, `units` char(20), `creator` char(15));
INSERT INTO `printers_profile` VALUES
  (3,'Laser fictícia',4,'Bandeja 2',1.5,-0.75,0,0.1,'MM','Labels');
";

/// Template 4 takes profile 3 through Koha's `printers_profile.template_id`; the card
/// template has the same name in the other kind.
fn templates(label_height: &str) -> String {
    format!(
        "INSERT INTO `creator_templates` VALUES
  (4,0,'Lombada fictícia','5 colunas',21.1,29.8,3.8,{label_height},0.2,1.4,2.03,0.4,5,13,0.3,0,'CM','Labels'),
  (2,0,'Lombada fictícia','Default description',612,792,243,153,9,9,36,54,2,4,18,18,'POINT','Patroncards');"
    )
}

fn the_plan(label_height: &str) -> KohaPlan {
    let dump = format!("{PATRONS}\n{TABLES}{}", templates(label_height));
    plan(dump.as_bytes(), date(2026, 12, 11), &TimeZone::UTC).unwrap()
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn switch(store: &ElzevirStore, plan: &KohaPlan) -> PrintSwitched {
    let (batch, _) = plan.print_batch();
    let answer = store
        .submit(WriteCommand::PrintSettings(
            PrintSettingsCommand::MigrateKoha(Box::new(batch)),
        ))
        .unwrap()
        .wait()
        .unwrap();
    match answer {
        WriteOutput::PrintSettings(PrintSettingsOutput::Switched(done)) => done,
        other => panic!("expected a switch, got {other:?}"),
    }
}

/// The sheets the switch brought, without the factory ones, by name and kind.
fn brought(store: &ElzevirStore) -> Vec<StoredSheet> {
    store
        .sheets()
        .unwrap()
        .into_iter()
        .filter(|sheet| sheet.factory.is_none())
        .collect()
}

fn find(store: &ElzevirStore, kind: SheetKind) -> StoredSheet {
    brought(store)
        .into_iter()
        .find(|sheet| sheet.kind == kind)
        .unwrap()
}

const fn counts(added: usize, updated: usize, unchanged: usize) -> SwitchCounts {
    SwitchCounts {
        added,
        updated,
        unchanged,
    }
}

#[test]
fn templates_and_profiles_arrive_once_and_link() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let done = switch(&store, &the_plan("2.12"));
    assert_eq!(done.adjustments, counts(1, 0, 0));
    assert_eq!(done.sheets, counts(2, 0, 0));
    assert!(done.renamed.is_empty(), "names are per kind");

    let adjustments = store.adjustments().unwrap();
    assert_eq!(adjustments.len(), 1);
    let laser = &adjustments[0];
    assert_eq!(laser.fields.name, "Laser fictícia");
    assert_eq!(laser.fields.tray.as_deref(), Some("Bandeja 2"));
    assert_eq!(laser.fields.offset_down, Length::from_micrometres(-750));

    let labels = find(&store, SheetKind::Labels);
    assert_eq!(labels.fields.name.as_deref(), Some("Lombada fictícia"));
    assert_eq!(labels.fields.unit, LengthUnit::Centimetre);
    assert_eq!(labels.fields.adjustment, Some(laser.id));
    assert_eq!(
        labels.fields.geometry.label_height,
        Length::from_micrometres(21_200)
    );
    let cards = find(&store, SheetKind::Cards);
    assert_eq!(cards.fields.unit, LengthUnit::Point);
    assert_eq!(cards.fields.adjustment, None);
}

#[test]
fn switching_again_leaves_rows_as_they_are_and_updates_what_koha_changed() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    switch(&store, &the_plan("2.12"));
    let before = brought(&store);

    let again = switch(&store, &the_plan("2.12"));
    assert_eq!(again.adjustments, counts(0, 0, 1));
    assert_eq!(again.sheets, counts(0, 0, 2));
    assert_eq!(brought(&store), before, "versions stay");

    let changed = switch(&store, &the_plan("2.1"));
    assert_eq!(changed.sheets, counts(0, 1, 1));
    let labels = find(&store, SheetKind::Labels);
    assert_eq!(
        labels.fields.geometry.label_height,
        Length::from_micrometres(21_000)
    );
    assert_eq!(labels.row_version, 2);
    let first = before.iter().find(|sheet| sheet.kind == SheetKind::Labels);
    assert_eq!(
        first.map(|sheet| sheet.id),
        Some(labels.id),
        "updated in place"
    );
}

#[test]
fn a_deleted_row_comes_again_and_a_taken_name_gets_a_number() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    switch(&store, &the_plan("2.12"));
    let labels = find(&store, SheetKind::Labels);
    store
        .submit(WriteCommand::PrintSettings(
            PrintSettingsCommand::DeleteSheet {
                id: labels.id,
                row_version: labels.row_version,
            },
        ))
        .unwrap()
        .wait()
        .unwrap();
    // The library names another labels sheet like Koha's before switching again.
    let cards = find(&store, SheetKind::Cards);
    store
        .submit(WriteCommand::PrintSettings(
            PrintSettingsCommand::AddSheet {
                kind: SheetKind::Labels,
                fields: SheetFields {
                    name: Some("lombada fictícia".to_owned()),
                    description: None,
                    adjustment: None,
                    ..cards.fields.clone()
                },
            },
        ))
        .unwrap()
        .wait()
        .unwrap();

    let again = switch(&store, &the_plan("2.12"));
    assert_eq!(again.sheets, counts(1, 0, 1));
    assert_eq!(
        again.renamed,
        [SwitchRenamed {
            row: SwitchedRow::Sheet,
            koha_id: 4,
            name: "Lombada fictícia (2)".to_owned(),
        }]
    );
    let mut names: Vec<Option<String>> = brought(&store)
        .into_iter()
        .filter(|sheet| sheet.kind == SheetKind::Labels)
        .map(|sheet| sheet.fields.name)
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            Some("Lombada fictícia (2)".to_owned()),
            Some("lombada fictícia".to_owned())
        ]
    );
    // Run once more: the renamed row keeps its name and is left untouched.
    let third = switch(&store, &the_plan("2.12"));
    assert_eq!(third.sheets, counts(0, 0, 2));
    assert!(third.renamed.is_empty());
}
