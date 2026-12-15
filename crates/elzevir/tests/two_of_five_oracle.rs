// SPDX-License-Identifier: GPL-3.0-or-later
//! Industrial 2 of 5 and COOP 2 of 5 against Koha (docs/specs/catalog/labels.md, items 73,
//! 74 and 78, part f2): every pattern and refusal of `GD::Barcode`, and the barcode block
//! Koha places for a fictional label range and fictional cards in layouts of each
//! symbology, switched into designs here and planned again. The recording comes from
//! `tools/koha-parity/two_of_five.pl`. `zbarimg` reads neither symbology, so the bars are held
//! to Koha's patterns instead of a scan.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::card_batches::PatronCardData;
use elzevir_app::koha_migration::plan;
use elzevir_app::label_printing::range::range_values;
use elzevir_app::printing::LabelPrinter;
use elzevir_domain::card_design::{
    CardElement, CardLanguage, CardPrint, Drawn, ImageSize, card_print_plan,
};
use elzevir_domain::label_design::{Arrangement, PlanWarning, plan as label_plan};
use elzevir_domain::print_sheet::{Adjustment, SheetKind};
use elzevir_domain::symbology::{Symbol, SymbolRefusal, Symbology};
use elzevir_print::TypstPrinter;
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
const ORACLE: &str = include_str!("data/koha-two-of-five-oracle.sql");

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
/// millionths of a point, so both sides are multiplied out and nothing rounds.
const MICROMETRE: i128 = 72_000_000;

/// A length of the recording at that scale.
fn scaled(points: &str) -> i128 {
    millionths(points) * 25_400
}

/// A length of Elzevir's plan at that scale.
fn ours(micrometres: i64) -> i128 {
    i128::from(micrometres) * MICROMETRE
}

/// The page's height, 297 mm (both templates'), scaled.
const PAGE_HEIGHT: i128 = 297_000 * MICROMETRE;

/// A barcode block as Koha asked for it, scaled, measured from the page's bottom left
/// corner, and what `PDF::Reuse::Barcode` drew it with.
#[derive(Debug, Default)]
struct KohaBlock {
    x: i128,
    y: i128,
    width: i128,
    /// `y_scale_factor`: Koha's bars are 20 of its units tall, `s` a unit.
    unit: i128,
    data: String,
    /// The `GD::Barcode` pattern `PDF::Reuse::Barcode` drew, and its `xSize` in
    /// millionths, one unit across.
    pattern: String,
    x_size: i128,
}

/// What the recording holds besides the dump.
#[derive(Default)]
struct Recording {
    /// Type, data and pattern.
    patterns: Vec<(Symbology, String, String)>,
    /// Type and the data `GD::Barcode` refused.
    refused: Vec<(Symbology, String)>,
    /// The label blocks of each label layout, in print order.
    labels: BTreeMap<u64, Vec<KohaBlock>>,
    /// The card blocks of each card layout, in print order.
    cards: BTreeMap<u64, Vec<KohaBlock>>,
}

/// The symbology of `GD::Barcode`'s module name.
fn symbology(gd: &str) -> Symbology {
    match gd {
        "Industrial2of5" => Symbology::Industrial2Of5,
        "COOP2of5" => Symbology::Coop2Of5,
        other => panic!("unexpected type {other}"),
    }
}

fn recording() -> Recording {
    let mut read = Recording::default();
    let mut last: Option<(bool, u64)> = None;
    for line in ORACLE.lines() {
        let Some(comment) = line.strip_prefix("-- ") else {
            continue;
        };
        let cells: Vec<&str> = comment.split('\t').collect();
        match cells.as_slice() {
            ["pattern", gd, data, pattern] => {
                read.patterns
                    .push((symbology(gd), (*data).to_owned(), (*pattern).to_owned()));
            }
            ["refused", gd, data, error] => {
                assert_eq!(*error, "Invalid Characters", "{data}");
                read.refused.push((symbology(gd), (*data).to_owned()));
            }
            ["label" | "card", ..] => {}
            [
                kind @ ("barcode" | "cardbar"),
                layout,
                _,
                x,
                y,
                width,
                unit,
                data,
            ] => {
                let layout: u64 = layout.parse().unwrap();
                let label = *kind == "barcode";
                let blocks = if label {
                    &mut read.labels
                } else {
                    &mut read.cards
                };
                blocks.entry(layout).or_default().push(KohaBlock {
                    x: scaled(x),
                    y: scaled(y),
                    width: scaled(width),
                    unit: scaled(unit),
                    data: (*data).to_owned(),
                    ..KohaBlock::default()
                });
                last = Some((label, layout));
            }
            ["reuse", layout, _, _, x, y, x_size, _, pattern] => {
                let (label, at) = last.unwrap();
                assert_eq!(at, layout.parse::<u64>().unwrap());
                let blocks = if label {
                    &mut read.labels
                } else {
                    &mut read.cards
                };
                let block = blocks.get_mut(&at).and_then(|all| all.last_mut()).unwrap();
                // `PDF::Reuse::Barcode` starts where Koha asked.
                assert_eq!((block.x, block.y), (scaled(x), scaled(y)));
                (*pattern).clone_into(&mut block.pattern);
                block.x_size = millionths(x_size);
            }
            _ => panic!("unexpected comment {line}"),
        }
    }
    read
}

/// The symbol as `GD::Barcode` writes its pattern: one character a module, `1` a bar.
fn gd_pattern(symbol: &Symbol) -> String {
    symbol
        .widths
        .iter()
        .enumerate()
        .map(|(index, width)| {
            let module = if index % 2 == 0 { "1" } else { "0" };
            module.repeat(usize::from(*width))
        })
        .collect()
}

fn near(what: &str, planned: i64, koha: i128) -> i128 {
    let gap = (ours(planned) - koha).abs();
    assert!(
        gap <= MICROMETRE,
        "{what}: Elzevir {planned} µm, Koha {} µm",
        koha / MICROMETRE
    );
    gap
}

/// How wide Koha's drawn block is, against the width it was asked for, in thousandths:
/// `PDF::Reuse::Barcode` draws 20 units of quiet zone and 0.9 of a unit a module, `xSize`
/// wide each, where Koha's `xSize` guesses 13.13 (Industrial) or 9.43 (COOP) units a digit
/// (section 9).
fn kohas_drawn_share(block: &KohaBlock) -> i128 {
    let modules = i128::try_from(block.pattern.len()).unwrap();
    // (20 + 0.9 × modules) × xSize, in millionths of a point, scaled.
    let drawn = (200 + 9 * modules) * block.x_size / 10 * 25_400;
    drawn * 1_000 / block.width
}

#[test]
fn every_pattern_and_refusal_is_kohas() {
    let read = recording();
    assert_eq!(read.patterns.len(), 2 * 23);
    for (symbology, data, pattern) in &read.patterns {
        let symbol = symbology.encode(data).unwrap();
        assert_eq!(&gd_pattern(&symbol), pattern, "{symbology:?} {data}");
        assert_eq!(&symbol.text, data);
    }
    assert_eq!(read.refused.len(), 2 * 5);
    for (symbology, data) in &read.refused {
        let first = data.chars().find(|c| !c.is_ascii_digit()).unwrap();
        assert_eq!(
            symbology.encode(data),
            Err(SymbolRefusal::TwoOfFiveCharacter { character: first }),
            "{data}"
        );
    }
}

#[test]
fn a_label_range_in_2_of_5_lands_where_koha_puts_it() {
    let read = recording();
    let dump = plan(
        format!("{PATRONS}\n{ORACLE}").as_bytes(),
        date(2026, 12, 14),
        &TimeZone::UTC,
    )
    .unwrap();
    let (batch, settings) = dump.print_batch();
    assert!(settings.templates_left.is_empty());
    let sheet = &batch
        .sheets
        .iter()
        .find(|sheet| sheet.kind == SheetKind::Labels)
        .unwrap()
        .sheet;
    let (designs, layouts) = dump.label_designs();
    assert!(layouts.left.is_empty(), "{layouts:?}");
    assert_eq!(designs.len(), 2);
    let printer = TypstPrinter::default();
    let mut worst = 0;
    let mut shares = Vec::new();
    for design in &designs {
        // Item 74: the switch brings each layout's symbology as itself.
        let koha = &read.labels[&design.koha_id];
        let expected = if design.name == "Ficticio COOP" {
            Symbology::Coop2Of5
        } else {
            Symbology::Industrial2Of5
        };
        assert_eq!(design.design.symbology, expected, "{}", design.name);
        assert_eq!(design.design.arrangement, Arrangement::BarcodeOnly);
        let numbers: Vec<String> = koha.iter().map(|block| block.data.clone()).collect();
        let planned = label_plan(
            sheet,
            &Adjustment::NONE,
            &design.design,
            1,
            &range_values(&numbers),
            printer.measure(),
        )
        .unwrap();
        // The 20-digit number's bars come under 0.19 mm in both layouts, as Koha's do.
        assert_eq!(
            planned.warnings,
            [PlanWarning::NarrowBars],
            "{}",
            design.name
        );
        assert_eq!(planned.labels.len(), koha.len());
        assert!(printer.label_pdf(&planned).unwrap().starts_with(b"%PDF"));
        for (label, block) in planned.labels.iter().zip(koha) {
            let at = format!("{} {}", design.name, block.data);
            let barcode = label.barcode.as_ref().unwrap();
            assert_eq!(barcode.text, block.data, "{at}");
            let symbol = expected.encode(&block.data).unwrap();
            assert_eq!(gd_pattern(&symbol), block.pattern, "{at}");
            // A bar for every run of ones in Koha's pattern.
            assert_eq!(barcode.bars.len(), symbol.widths.len().div_ceil(2), "{at}");
            worst = worst.max(near(&format!("{at} x"), barcode.x.micrometres(), block.x));
            worst = worst.max(near(
                &format!("{at} width"),
                barcode.width.micrometres(),
                block.width,
            ));
            // The block is one and a half bar heights tall (item 44), its bottom down the
            // page where Koha's starts up from.
            let height = barcode.height.micrometres();
            let bottom = barcode.top.micrometres() + height + height / 2;
            worst = worst.max(near(&format!("{at} bottom"), bottom, PAGE_HEIGHT - block.y));
            shares.push(kohas_drawn_share(block));
        }
    }
    // Elzevir's whole micrometres against Koha's float points (labels.md, item 70).
    assert!(worst * 100 <= MICROMETRE * 51, "{worst} of {MICROMETRE}");
    // Koha draws its 2 of 5 wider than asked for short numbers and narrower for long
    // ones; Elzevir keeps the width setting (section 9).
    assert_eq!(
        shares,
        [1349, 1085, 992, 961, 920, 1299, 1083, 994, 963, 920]
    );
}

#[test]
fn a_card_in_2_of_5_lands_where_koha_puts_it() {
    let read = recording();
    let dump = plan(
        format!("{PATRONS}\n{ORACLE}").as_bytes(),
        date(2026, 12, 14),
        &TimeZone::UTC,
    )
    .unwrap();
    let (batch, settings) = dump.print_batch();
    assert!(settings.templates_left.is_empty());
    let (images, _) = dump.library_images();
    let (designs, layouts) = dump.card_designs(&batch.sheets, &images);
    assert!(layouts.left.is_empty(), "{layouts:?}");
    assert_eq!(designs.len(), 2);
    let sheet = &batch
        .sheets
        .iter()
        .find(|sheet| sheet.kind == SheetKind::Cards)
        .unwrap()
        .sheet;
    let printer = TypstPrinter::default();
    let no_image = |_: i64| None::<ImageSize>;
    let mut worst = 0;
    for design in &designs {
        let koha = &read.cards[&design.koha_id];
        let expected = if design.name == "Carteirinha COOP" {
            Symbology::Coop2Of5
        } else {
            Symbology::Industrial2Of5
        };
        let symbologies: Vec<_> = design
            .design
            .elements
            .iter()
            .filter_map(|element| match element {
                CardElement::Barcode(barcode) => Some(barcode.symbology),
                _ => None,
            })
            .collect();
        assert_eq!(symbologies, [expected], "{}", design.name);
        let values: Vec<_> = koha
            .iter()
            .map(|block| {
                PatronCardData {
                    given_name: Some("Ana".to_owned()),
                    surname: "Fictícia".to_owned(),
                    card_number: block.data.clone(),
                    category: "Leitor fictício".to_owned(),
                    home_branch: "Biblioteca Fictícia A".to_owned(),
                    enrolled: date(2026, 2, 1),
                    expires: None,
                    fields: Vec::new(),
                }
                .values(CardLanguage::English)
            })
            .collect();
        let print = CardPrint {
            sheet,
            adjustment: &Adjustment::NONE,
            front: &design.design,
            back: None,
            start: 1,
        };
        let planned = card_print_plan(&print, &values, &no_image, printer.measure()).unwrap();
        assert!(planned.warnings.is_empty(), "{:?}", planned.warnings);
        assert_eq!(planned.cards.len(), koha.len());
        let page_height = ours(planned.page_height.micrometres());
        for (card, block) in planned.cards.iter().zip(koha) {
            let at = format!("{} {}", design.name, block.data);
            let barcode = card
                .drawn
                .iter()
                .find_map(|drawn| match drawn {
                    Drawn::Barcode(barcode) => Some(barcode),
                    _ => None,
                })
                .unwrap();
            assert_eq!(barcode.text, block.data, "{at}");
            let symbol = expected.encode(&block.data).unwrap();
            assert_eq!(gd_pattern(&symbol), block.pattern, "{at}");
            worst = worst.max(near(&format!("{at} x"), barcode.x.micrometres(), block.x));
            worst = worst.max(near(
                &format!("{at} width"),
                barcode.width.micrometres(),
                block.width,
            ));
            // Koha's block starts at its bottom; its bars stand from 9 to 29 units
            // (patron-cards.md, item 29.2).
            worst = worst.max(near(
                &format!("{at} bars top"),
                barcode.top.micrometres(),
                page_height - block.y - block.unit * 29,
            ));
            worst = worst.max(near(
                &format!("{at} bar height"),
                barcode.height.micrometres(),
                block.unit * 20,
            ));
        }
    }
    assert!(worst * 100 <= MICROMETRE * 51, "{worst} of {MICROMETRE}");
}
