// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's label layouts written by the switch as label designs
//! (docs/specs/catalog/labels.md, items 50 and 51), with fictional rows.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::print_settings::{
    DesignFields, PrintSettings, PrintSettingsCommand, PrintSettingsOutput, PrintSwitched,
    StoredDesign, SwitchCounts, SwitchRenamed, SwitchedRow,
};
use elzevir_domain::label_design::{Arrangement, Design, Part, Style};
use elzevir_domain::print_sheet::SheetKind;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

const TABLE: &str = "
CREATE TABLE `creator_layouts` (`layout_id` int(4), `barcode_type` char(100),
  `start_label` int(2), `printing_type` char(32), `layout_name` char(25), `guidebox` int(1),
  `oblique_title` int(1), `font` char(10), `font_size` int(4), `scale_width` decimal(28,6),
  `scale_height` decimal(28,6), `units` char(20), `callnum_split` int(1),
  `text_justify` char(1), `format_string` varchar(210), `layout_xml` mediumtext,
  `creator` char(15));
";

/// Layout 6 prints `format`; layout 2 prints the barcode alone.
fn the_plan(format: &str) -> KohaPlan {
    let rows = format!(
        "INSERT INTO `creator_layouts` VALUES
  (6,'CODE39',1,'BIBBAR','Lombada fictícia',0,1,'TR',7,0.800000,0.010000,'POINT',1,'L',
   '{format}','','Labels'),
  (2,'CODE128',1,'BAR','Só código',1,1,'HB',10,0.900000,0.020000,'POINT',0,'C','barcode','',
   'Labels');"
    );
    let dump = format!("{PATRONS}\n{TABLE}{rows}");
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

fn submit(store: &ElzevirStore, command: PrintSettingsCommand) -> PrintSettingsOutput {
    match store
        .submit(WriteCommand::PrintSettings(command))
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::PrintSettings(output) => output,
        other => panic!("expected a print settings answer, got {other:?}"),
    }
}

fn switch(store: &ElzevirStore, plan: &KohaPlan) -> PrintSwitched {
    let (mut batch, _) = plan.print_batch();
    batch.designs = plan.label_designs().0;
    match submit(store, PrintSettingsCommand::MigrateKoha(Box::new(batch))) {
        PrintSettingsOutput::Switched(done) => done,
        other => panic!("expected a switch, got {other:?}"),
    }
}

/// The designs the switch brought, without the factory one, by name.
fn brought(store: &ElzevirStore) -> Vec<StoredDesign> {
    let mut designs: Vec<StoredDesign> = store
        .designs()
        .unwrap()
        .into_iter()
        .filter(|design| design.factory.is_none())
        .collect();
    designs.sort_by(|a, b| a.fields.name.cmp(&b.fields.name));
    designs
}

fn named(store: &ElzevirStore, name: &str) -> StoredDesign {
    brought(store)
        .into_iter()
        .find(|design| design.fields.name.as_deref() == Some(name))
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
fn layouts_arrive_as_designs_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let done = switch(&store, &the_plan("title, itemcallnumber"));
    assert_eq!(done.designs, counts(2, 0, 0));
    assert!(done.renamed.is_empty());

    let spine = named(&store, "Lombada fictícia");
    let design = &spine.fields.design;
    assert_eq!(design.arrangement, Arrangement::TextThenBarcode);
    assert_eq!(
        (design.barcode_width, design.bar_height, design.size),
        (800, 200, 7)
    );
    let parts: Vec<(&[Part], Style, u8, bool)> = design
        .elements
        .iter()
        .map(|element| {
            (
                element.parts.as_slice(),
                element.style,
                element.most_lines,
                element.split.is_some(),
            )
        })
        .collect();
    assert_eq!(
        parts,
        [
            (&[Part::Title][..], Style::Italic, 2, false),
            (&[Part::CallNumber][..], Style::Regular, 1, true),
        ]
    );
    assert_eq!(spine.fields.sheet, None, "Koha's layouts name no template");
    let barcode = named(&store, "Só código");
    assert_eq!(barcode.fields.design.arrangement, Arrangement::BarcodeOnly);
    assert_eq!(barcode.fields.design.bar_height, 400);
    assert!(barcode.fields.design.outlines);

    let before = brought(&store);
    let again = switch(&store, &the_plan("title, itemcallnumber"));
    assert_eq!(again.designs, counts(0, 0, 2));
    assert_eq!(brought(&store), before, "versions stay");
}

#[test]
fn a_changed_layout_is_updated_in_place_and_keeps_the_library_s_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    switch(&store, &the_plan("title, itemcallnumber"));
    let spine = named(&store, "Lombada fictícia");
    // The library gives the design a preferred sheet and a description.
    let sheet = store
        .sheets()
        .unwrap()
        .into_iter()
        .find(|sheet| sheet.factory.is_some() && sheet.kind == SheetKind::Labels)
        .unwrap()
        .id;
    let fields = DesignFields {
        sheet: Some(sheet),
        description: Some("Para a estante".to_owned()),
        ..spine.fields.clone()
    };
    submit(
        &store,
        PrintSettingsCommand::EditDesign {
            id: spine.id,
            row_version: spine.row_version,
            fields: Box::new(fields),
        },
    );

    let changed = switch(&store, &the_plan("itemcallnumber"));
    assert_eq!(changed.designs, counts(0, 1, 1));
    let updated = named(&store, "Lombada fictícia");
    assert_eq!(updated.id, spine.id, "updated in place");
    assert_eq!(updated.row_version, 3);
    assert_eq!(updated.fields.design.elements.len(), 1);
    assert_eq!(updated.fields.sheet, Some(sheet));
    assert_eq!(
        updated.fields.description.as_deref(),
        Some("Para a estante")
    );
}

#[test]
fn a_deleted_design_comes_again_and_a_taken_name_gets_a_number() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    switch(&store, &the_plan("title"));
    let spine = named(&store, "Lombada fictícia");
    submit(
        &store,
        PrintSettingsCommand::DeleteDesign {
            id: spine.id,
            row_version: spine.row_version,
        },
    );
    // The library names another design like Koha's before switching again.
    submit(
        &store,
        PrintSettingsCommand::AddDesign(Box::new(DesignFields {
            name: Some("lombada fictícia".to_owned()),
            description: None,
            sheet: None,
            design: Design::new_default(),
        })),
    );

    let again = switch(&store, &the_plan("title"));
    assert_eq!(again.designs, counts(1, 0, 1));
    assert_eq!(
        again.renamed,
        [SwitchRenamed {
            row: SwitchedRow::Design,
            koha_id: 6,
            name: "Lombada fictícia (2)".to_owned(),
        }]
    );
    // Run once more: the renamed design keeps its name and is left untouched.
    let third = switch(&store, &the_plan("title"));
    assert_eq!(third.designs, counts(0, 0, 2));
    assert!(third.renamed.is_empty());
}
