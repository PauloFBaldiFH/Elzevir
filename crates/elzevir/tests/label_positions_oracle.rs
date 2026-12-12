// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a label's lines and barcode land against where Koha puts them
//! (docs/specs/catalog/labels.md, item 70, part c9b): Koha's fictional template and layouts
//! of every printing type, switched into a sheet and designs, print Koha's fictional records,
//! imported here, and every label box, line and barcode block of the plan must be Koha's.
//! The recording comes from `tools/koha-parity/label_positions.pl`; it also holds Koha's
//! PDFs, which `tools/koha-parity/label_scan.sh` scans against Elzevir's.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, import_marcxml};
use elzevir_app::koha_migration::plan;
use elzevir_app::label_reading::{LabelReader, label_values};
use elzevir_app::printing::LabelPrinter;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::label_design::{
    Face, FontFamily, LabelValues, Measure, PlannedLabel, Style, plan as label_plan,
};
use elzevir_domain::print_sheet::Adjustment;
use elzevir_print::TypstPrinter;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
const ORACLE: &str = include_str!("data/koha-label-positions-oracle.sql");

/// A length of the recording, in millionths of a point (it writes six decimals).
fn millionths(points: &str) -> i128 {
    let (whole, fraction) = points.split_once('.').unwrap_or((points, ""));
    let fraction = format!("{fraction:0<6}");
    assert_eq!(fraction.len(), 6, "{points}");
    let sign = if whole.starts_with('-') { -1 } else { 1 };
    let whole: i128 = whole.trim_start_matches('-').parse().unwrap();
    sign * (whole * 1_000_000 + fraction.parse::<i128>().unwrap())
}

/// One micrometre in the scale lengths are compared at: a micrometre is 72,000,000 / 25,400
/// millionths of a point, so both sides are multiplied out (72,000,000 µm-units against
/// 25,400 per millionth of a point) and nothing rounds.
const MICROMETRE: i128 = 72_000_000;

/// A length of the recording at that scale.
fn scaled(points: &str) -> i128 {
    millionths(points) * 25_400
}

/// A length of Elzevir's plan at that scale.
fn ours(micrometres: i64) -> i128 {
    i128::from(micrometres) * MICROMETRE
}

/// One label as Koha placed it, lengths scaled (see [`MICROMETRE`]) from the page's top
/// left corner.
#[derive(Debug, Default)]
struct KohaLabel {
    layout: u64,
    printing: String,
    page: usize,
    x: i128,
    y: i128,
    width: i128,
    height: i128,
    /// Font code, size, start across, baseline down, width, text.
    lines: Vec<(String, u8, i128, i128, i128, String)>,
    /// The block's left edge, bottom edge down the page, width, and the data.
    barcode: Option<(i128, i128, i128, String)>,
}

/// What the recording holds besides the dump.
#[derive(Default)]
struct Recording {
    records: String,
    names: Vec<(CodeTable, String, String)>,
    labels: Vec<KohaLabel>,
}

/// The page's height, 297 mm (the template's), scaled.
const PAGE_HEIGHT: i128 = 297_000 * MICROMETRE;

fn recording() -> Recording {
    let mut read = Recording {
        records: String::from(r#"<collection xmlns="http://www.loc.gov/MARC21/slim">"#),
        ..Recording::default()
    };
    for line in ORACLE.lines() {
        let Some(comment) = line.strip_prefix("-- ") else {
            continue;
        };
        let cells: Vec<&str> = comment.split('\t').collect();
        match cells.as_slice() {
            ["marcxml", record] => read.records.push_str(record.trim()),
            ["name", table, code, name] => read.names.push((
                match *table {
                    "branch" => CodeTable::Branch,
                    "itemtype" => CodeTable::ItemType,
                    other => panic!("unexpected table {other}"),
                },
                (*code).to_owned(),
                (*name).to_owned(),
            )),
            ["item" | "pdf", ..] => {}
            ["label", layout, _, printing, page, x, y, width, height] => {
                let height = scaled(height);
                read.labels.push(KohaLabel {
                    layout: layout.parse().unwrap(),
                    printing: (*printing).to_owned(),
                    page: page.parse().unwrap(),
                    x: scaled(x),
                    y: PAGE_HEIGHT - scaled(y) - height,
                    width: scaled(width),
                    height,
                    ..KohaLabel::default()
                });
            }
            ["line", _, _, font, size, x, baseline, width, text] => {
                read.labels.last_mut().unwrap().lines.push((
                    (*font).to_owned(),
                    size.parse().unwrap(),
                    scaled(x),
                    PAGE_HEIGHT - scaled(baseline),
                    scaled(width),
                    (*text).to_owned(),
                ));
            }
            ["barcode", _, _, x, y, width, _, data] => {
                read.labels.last_mut().unwrap().barcode = Some((
                    scaled(x),
                    PAGE_HEIGHT - scaled(y),
                    scaled(width),
                    (*data).to_owned(),
                ));
            }
            _ => panic!("unexpected comment {line}"),
        }
    }
    read.records.push_str("</collection>");
    read
}

/// The face of a Koha font code (labels.md, item 50).
fn face(code: &str) -> Face {
    let family = match code.chars().next() {
        Some('T') => FontFamily::Serif,
        Some('H') => FontFamily::Sans,
        Some('C') => FontFamily::Mono,
        _ => panic!("unexpected font {code}"),
    };
    let rest = code.get(1..).unwrap_or_default();
    let bold = rest.contains('B');
    let italic = rest.contains('I') || rest.contains('O');
    let style = match (bold, italic) {
        (false, false) => Style::Regular,
        (true, false) => Style::Bold,
        (false, true) => Style::Italic,
        (true, true) => Style::BoldItalic,
    };
    Face { family, style }
}

/// Koha's records imported, their codes named as Koha names them; each Item's values in
/// print order (by barcode).
fn values(read: &Recording) -> Vec<LabelValues> {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(
            read.names
                .iter()
                .map(|(table, code, name)| NamedCode {
                    table: *table,
                    name: name.clone(),
                    code: code.clone(),
                })
                .collect(),
        )))
        .unwrap()
        .wait()
        .unwrap();
    let report =
        import_marcxml(read.records.as_bytes(), &store, &ImportOptions::default()).unwrap();
    assert!(
        report.failures.is_empty() && report.item_failures.is_empty(),
        "{report:?}"
    );
    let items: Vec<ItemId> = store
        .readers()
        .read(|c| {
            c.prepare("SELECT id FROM items ORDER BY barcode")?
                .query_map([], |row| Ok(ItemId(row.get(0)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap();
    assert_eq!(items.len(), 3);
    store
        .label_sources(&items)
        .unwrap()
        .iter()
        .map(label_values)
        .collect()
}

/// Koha's text without the punctuation the cataloguer ended the subfield with (section 8).
fn without_ending_punctuation(text: &str) -> &str {
    let text = text.trim_end();
    text.strip_suffix([':', ';', '/', '=', ',', '.'])
        .unwrap_or(text)
        .trim_end()
}

/// How far Elzevir's `planned` micrometres are from Koha's scaled length; fails past one
/// micrometre.
fn near(what: &str, planned: i64, koha: i128) -> i128 {
    let gap = (ours(planned) - koha).abs();
    assert!(
        gap <= MICROMETRE,
        "{what}: Elzevir {planned} µm, Koha {} µm",
        koha / MICROMETRE
    );
    gap
}

/// Compares one planned label with Koha's; returns the largest gap, scaled.
fn compared(
    planned: &PlannedLabel,
    koha: &KohaLabel,
    alignment: char,
    measure: &dyn Measure,
) -> i128 {
    let at = format!("layout {} {} label", koha.layout, koha.printing);
    let mut worst = 0;
    assert_eq!(planned.page, koha.page, "{at}: page");
    let frame = &planned.frame;
    for (what, length, theirs) in [
        ("x", frame.x, koha.x),
        ("y", frame.y, koha.y),
        ("width", frame.width, koha.width),
        ("height", frame.height, koha.height),
    ] {
        worst = worst.max(near(&format!("{at} {what}"), length.micrometres(), theirs));
    }
    assert_eq!(
        planned.lines.len(),
        koha.lines.len(),
        "{at}: lines {planned:?}"
    );
    for (line, (font, size, x, baseline, width, text)) in planned.lines.iter().zip(&koha.lines) {
        let at = format!("{at} line {text:?}");
        assert!(
            line.text == *text || line.text == without_ending_punctuation(text),
            "{at}: Elzevir prints {:?}",
            line.text
        );
        assert_eq!((line.face, line.size), (face(font), *size), "{at}: face");
        worst = worst.max(near(
            &format!("{at} baseline"),
            line.baseline.micrometres(),
            *baseline,
        ));
        // Each side measures its own text with its own font, so a centred or right line
        // is held to its centre or right edge, which is the label's either way.
        let start = ours(line.x.micrometres());
        let ours_width = ours(
            measure
                .width(line.face, line.size, &line.text)
                .micrometres(),
        );
        // A centre is compared doubled, so both sides stay whole.
        let (ours_at, koha_at, doubled) = match alignment {
            'L' => (start, *x, 1),
            'C' => (start * 2 + ours_width, x * 2 + width, 2),
            'R' => (start + ours_width, x + width, 1),
            other => panic!("unexpected alignment {other}"),
        };
        let gap = (ours_at - koha_at).abs() / doubled;
        assert!(
            gap <= MICROMETRE,
            "{at} across: off by {gap} of {MICROMETRE}"
        );
        worst = worst.max(gap);
    }
    match (&planned.barcode, &koha.barcode) {
        (None, None) => {}
        (Some(barcode), Some((x, bottom, width, data))) => {
            // The data, then the check character a modulo 43 layout appends; the scan of
            // both PDFs shows it is Koha's.
            let check = barcode.text.strip_prefix(data.as_str());
            assert!(
                check.is_some_and(|check| check.chars().count() <= 1),
                "{at}: barcode text {:?} for {data:?}",
                barcode.text
            );
            worst = worst.max(near(
                &format!("{at} barcode x"),
                barcode.x.micrometres(),
                *x,
            ));
            worst = worst.max(near(
                &format!("{at} barcode width"),
                barcode.width.micrometres(),
                *width,
            ));
            // The block is one and a half bar heights tall (item 44).
            let height = barcode.height.micrometres();
            let block_bottom = barcode.top.micrometres() + height + height / 2;
            worst = worst.max(near(&format!("{at} barcode bottom"), block_bottom, *bottom));
        }
        _ => panic!(
            "{at}: barcode {:?} against Koha's {:?}",
            planned.barcode, koha.barcode
        ),
    }
    worst
}

#[test]
fn every_line_and_barcode_lands_where_koha_puts_it() {
    let read = recording();
    let dump = plan(
        format!("{PATRONS}\n{ORACLE}").as_bytes(),
        date(2026, 12, 12),
        &TimeZone::UTC,
    )
    .unwrap();
    let (batch, settings) = dump.print_batch();
    assert!(settings.templates_left.is_empty());
    let sheet = &batch.sheets.first().unwrap().sheet;
    let (designs, layouts) = dump.label_designs();
    assert!(layouts.left.is_empty(), "{layouts:?}");
    assert_eq!(designs.len(), 7);
    let values = values(&read);
    let printer = TypstPrinter::default();
    let mut by_layout: BTreeMap<u64, Vec<&KohaLabel>> = BTreeMap::new();
    for label in &read.labels {
        by_layout.entry(label.layout).or_default().push(label);
    }
    let alignments: BTreeMap<u64, char> = dump
        .label_layouts
        .iter()
        .map(|row| {
            let justify = row.text_justify.as_deref().unwrap_or("L");
            (row.id, justify.chars().next().unwrap())
        })
        .collect();
    let mut worst = 0;
    let mut compared_labels = 0;
    for design in &designs {
        let koha = &by_layout[&design.koha_id];
        // Koha's `BIB direita` layout starts at position 5, the others at 1.
        let start = if design.name == "Ficticio BIB direita" {
            5
        } else {
            1
        };
        let planned = label_plan(
            sheet,
            &Adjustment::NONE,
            &design.design,
            start,
            &values,
            printer.measure(),
        )
        .unwrap();
        assert!(
            planned.warnings.is_empty(),
            "{}: {:?}",
            design.name,
            planned.warnings
        );
        assert_eq!(planned.labels.len(), koha.len(), "{}", design.name);
        let pdf = printer.label_pdf(&planned).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        if let Some(dir) = std::env::var_os("ELZEVIR_LABEL_PDF_DIR") {
            let path = std::path::Path::new(&dir).join(format!("elzevir-{}.pdf", design.koha_id));
            std::fs::write(path, pdf).unwrap();
        }
        for (ours, theirs) in planned.labels.iter().zip(koha) {
            // Koha draws the barcode of *barcode, then text* upward from the label's top
            // text margin, past its top edge; Elzevir keeps it inside (section 8).
            if theirs.printing == "BARBIB" {
                continue;
            }
            worst = worst.max(compared(
                ours,
                theirs,
                alignments[&design.koha_id],
                printer.measure(),
            ));
            compared_labels += 1;
        }
    }
    // Every label but the three of *barcode, then text*.
    assert_eq!(compared_labels, 21);
    // Elzevir's whole micrometres against Koha's float points: at most 0.51 µm apart
    // (labels.md, item 70).
    assert!(worst * 100 <= MICROMETRE * 51, "{worst} of {MICROMETRE}");
}
