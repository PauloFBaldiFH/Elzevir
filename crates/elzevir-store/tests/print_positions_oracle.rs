// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's label positions against the sheets and adjustments the switch brings
//! (docs/specs/catalog/labels.md, items 27 to 31 and section 5). The recording holds
//! fictional templates and printer profiles stored by Koha's own code on the oracle, in
//! every unit, and where Koha puts each label (`tools/koha-parity/print_positions.pl`).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaUnit, plan};
use elzevir_app::print_settings::{PrintSettings, PrintSettingsCommand, PrintSettingsOutput};
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{Adjustment, LabelBox, Sheet};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
const ORACLE: &str = include_str!("data/koha-print-positions-oracle.sql");

/// One label as Koha placed it, in micrometres.
struct KohaLabel {
    template: u64,
    position: u16,
    row: u8,
    column: u8,
    x: Length,
    y: Length,
    width: Length,
    height: Length,
}

fn points(text: &str) -> Length {
    KohaUnit::Point.length(text).unwrap()
}

fn recorded() -> Vec<KohaLabel> {
    ORACLE
        .lines()
        .filter_map(|line| line.strip_prefix("-- position\t"))
        .map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            let [template, position, row, column, x, y, width, height] = cells[..] else {
                panic!("a position line has 8 cells: {line}");
            };
            KohaLabel {
                template: template.parse().unwrap(),
                position: position.parse().unwrap(),
                row: row.parse().unwrap(),
                column: column.parse().unwrap(),
                x: points(x),
                y: points(y),
                width: points(width),
                height: points(height),
            }
        })
        .collect()
}

/// The sheets and adjustments the switch brought, as Elzevir prints them, by Koha number,
/// with whether every length is metric.
fn switched() -> Vec<(u64, Sheet, Adjustment, bool)> {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let plan = plan(
        format!("{PATRONS}\n{ORACLE}").as_bytes(),
        date(2026, 12, 11),
        &TimeZone::UTC,
    )
    .unwrap();
    let (batch, read) = plan.print_batch();
    assert!(read.templates_left.is_empty() && read.profiles_left.is_empty());
    let answer = store
        .submit(WriteCommand::PrintSettings(
            PrintSettingsCommand::MigrateKoha(Box::new(batch.clone())),
        ))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::PrintSettings(PrintSettingsOutput::Switched(done)) = answer else {
        panic!("expected a switch, got {answer:?}");
    };
    assert_eq!((done.sheets.added, done.adjustments.added), (6, 5));
    let sheets = store.sheets().unwrap();
    let adjustments = store.adjustments().unwrap();
    batch
        .sheets
        .iter()
        .map(|koha| {
            let stored = sheets
                .iter()
                .find(|sheet| sheet.fields.name.as_deref() == Some(koha.name.as_str()))
                .unwrap();
            let adjustment = stored.fields.adjustment.map_or(Adjustment::NONE, |id| {
                let fields = &adjustments.iter().find(|a| a.id == id).unwrap().fields;
                Adjustment::new(
                    fields.offset_across,
                    fields.offset_down,
                    fields.creep_across,
                    fields.creep_down,
                )
                .unwrap()
            });
            let sheet = Sheet::new(stored.fields.geometry).unwrap();
            let metric = matches!(
                stored.fields.unit,
                LengthUnit::Millimetre | LengthUnit::Centimetre
            ) && stored.fields.adjustment.is_none_or(|id| {
                matches!(
                    adjustments.iter().find(|a| a.id == id).unwrap().fields.unit,
                    LengthUnit::Millimetre | LengthUnit::Centimetre
                )
            });
            (koha.koha_id, sheet, adjustment, metric)
        })
        .collect()
}

/// How far a box may be from Koha's, in micrometres (section 4). Koha's positions, read
/// back from points, round once. A metric length is a whole number of micrometres, so a
/// metric sheet has nothing more. A length in points, agates or inches may not be: it is
/// rounded to the micrometre when switched, and each rounded length summed into the box
/// (margin, offset, and per column or row the size, creep and gap) adds half a micrometre.
fn allowed(metric: bool, steps: u8) -> i64 {
    if metric {
        1
    } else {
        let halves = 2 + 3 * i64::from(steps);
        1 + halves / 2 + halves % 2
    }
}

#[test]
fn every_label_lands_where_koha_puts_it() {
    let labels = recorded();
    assert_eq!(labels.len(), 240);
    let sheets = switched();
    let mut worst = 0;
    for koha in &labels {
        let (_, sheet, adjustment, metric) = sheets
            .iter()
            .find(|(template, ..)| *template == koha.template)
            .unwrap();
        let LabelBox {
            row,
            column,
            x,
            y,
            width,
            height,
            ..
        } = sheet.label_box(adjustment, koha.position).unwrap();
        assert_eq!(
            (row, column),
            (koha.row, koha.column),
            "template {} position {}",
            koha.template,
            koha.position
        );
        for (ours, theirs, what, steps) in [
            (x, koha.x, "x", column - 1),
            (y, koha.y, "y", row - 1),
            (width, koha.width, "width", 0),
            (height, koha.height, "height", 0),
        ] {
            let off = (ours.micrometres() - theirs.micrometres()).abs();
            if *metric {
                worst = worst.max(off);
            }
            assert!(
                off <= allowed(*metric, steps),
                "template {} position {} {what}: Elzevir {ours:?}, Koha {theirs:?}",
                koha.template,
                koha.position
            );
        }
    }
    // Each template's last position is its last box.
    for (template, sheet, ..) in &sheets {
        let last = labels
            .iter()
            .filter(|label| label.template == *template)
            .map(|label| label.position)
            .max();
        assert_eq!(last, Some(sheet.positions()));
    }
    assert!(worst <= 1, "metric sheets match within a micrometre");
}
