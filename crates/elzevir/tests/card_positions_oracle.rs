// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a card's texts, barcode and image land against where Koha puts them
//! (docs/specs/circulation/patron-cards.md, item 49, part e8): Koha's fictional card
//! templates, layouts and image, switched into sheets, designs and an image, print Koha's
//! fictional patrons, and every card box, text line, barcode block and image box of the plan
//! must be Koha's, the patrons in Koha's order. The recording comes from
//! `tools/koha-parity/card_positions.pl`; it also holds Koha's PDFs, which
//! `tools/koha-parity/card_scan.sh` scans against Elzevir's.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::card_batches::PatronCardData;
use elzevir_app::koha_migration::{KohaImage, plan};
use elzevir_app::print_settings::{LibraryImageId, ServedImage};
use elzevir_app::printing::{CardArt, LabelPrinter};
use elzevir_domain::card_design::{
    CardLanguage, CardOrder, CardPrint, CardValues, Drawn, ImageSize, OrderKey, PlannedCard,
    card_print_plan, ordered,
};
use elzevir_domain::label_design::{Face, FontFamily, Style};
use elzevir_domain::print_sheet::{Adjustment, SheetKind};
use elzevir_print::TypstPrinter;
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
const ORACLE: &str = include_str!("data/koha-card-positions-oracle.sql");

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

/// One card as Koha drew it, lengths scaled (see [`MICROMETRE`]) and measured from the
/// page's bottom left corner, as Koha measures them.
#[derive(Debug, Default)]
struct KohaCard {
    side: String,
    patron: u64,
    page: usize,
    x: i128,
    y: i128,
    width: i128,
    height: i128,
    /// Font code, size, start across, baseline up, text.
    lines: Vec<(String, u8, i128, i128, String)>,
    /// The block's left edge, its bottom up, width, the unit `s` and the data.
    barcode: Option<(i128, i128, i128, i128, String)>,
    /// The image's left edge, bottom up, width and height.
    images: Vec<(i128, i128, i128, i128)>,
}

/// One run of the recording: a template, a front layout, perhaps a back, a start.
#[derive(Debug, Default)]
struct KohaRun {
    template: u64,
    front: u64,
    back: Option<u64>,
    start: u16,
    cards: Vec<KohaCard>,
}

/// What the recording holds besides the dump.
#[derive(Default)]
struct Recording {
    /// Borrower number, card number, given name, surname, in the order created.
    patrons: Vec<(u64, String, String, String)>,
    runs: BTreeMap<String, KohaRun>,
}

/// The card of `run` drawn last.
fn card<'a>(read: &'a mut Recording, run: &str) -> &'a mut KohaCard {
    read.runs
        .get_mut(run)
        .and_then(|run| run.cards.last_mut())
        .unwrap()
}

fn recording() -> Recording {
    let mut read = Recording::default();
    for line in ORACLE.lines() {
        let Some(comment) = line.strip_prefix("-- ") else {
            continue;
        };
        let cells: Vec<&str> = comment.split('\t').collect();
        match cells.as_slice() {
            ["patron", number, card, given, surname] => read.patrons.push((
                number.parse().unwrap(),
                (*card).to_owned(),
                (*given).to_owned(),
                (*surname).to_owned(),
            )),
            ["run", name, template, front, back, start, "surname"] => {
                read.runs.insert(
                    (*name).to_owned(),
                    KohaRun {
                        template: template.parse().unwrap(),
                        front: front.parse().unwrap(),
                        back: back.parse().ok(),
                        start: start.parse().unwrap(),
                        cards: Vec::new(),
                    },
                );
            }
            ["card", run, _, side, patron, page, x, y, width, height] => {
                read.runs.get_mut(*run).unwrap().cards.push(KohaCard {
                    side: (*side).to_owned(),
                    patron: patron.parse().unwrap(),
                    page: page.parse().unwrap(),
                    x: scaled(x),
                    y: scaled(y),
                    width: scaled(width),
                    height: scaled(height),
                    ..KohaCard::default()
                });
            }
            ["line", run, _, font, size, x, baseline, text] => {
                card(&mut read, run).lines.push((
                    (*font).to_owned(),
                    size.parse().unwrap(),
                    scaled(x),
                    scaled(baseline),
                    (*text).to_owned(),
                ));
            }
            ["barcode", run, _, x, y, width, unit, data] => {
                card(&mut read, run).barcode = Some((
                    scaled(x),
                    scaled(y),
                    scaled(width),
                    scaled(unit),
                    (*data).to_owned(),
                ));
            }
            ["image", run, _, x, y, width, height, _] => {
                card(&mut read, run).images.push((
                    scaled(x),
                    scaled(y),
                    scaled(width),
                    scaled(height),
                ));
            }
            ["pdf", ..] => {}
            _ => panic!("unexpected comment {line}"),
        }
    }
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

/// A fictional patron's card values as the patron record gives them; only the name and
/// card number are printed.
fn patron(card_number: &str, given: &str, surname: &str) -> PatronCardData {
    PatronCardData {
        given_name: Some(given.to_owned()),
        surname: surname.to_owned(),
        card_number: card_number.to_owned(),
        category: "Leitor fictício".to_owned(),
        home_branch: "Biblioteca Fictícia A".to_owned(),
        enrolled: date(2026, 2, 1),
        expires: Some(date(2027, 2, 1)),
        fields: Vec::new(),
    }
}

/// Compares one planned card with Koha's; returns the largest gap, scaled.
fn compared(planned: &PlannedCard, index: usize, koha: &KohaCard, page_height: i128) -> i128 {
    let at = format!("card {index} ({} of {})", koha.side, koha.patron);
    let mut worst = 0;
    assert_eq!(planned.page, koha.page, "{at}: page");
    // Koha measures up from the page's bottom, Elzevir down from its top.
    let up = |down: i64, height: i64| page_height - ours(down) - ours(height);
    let frame = &planned.frame;
    for (what, length, theirs) in [
        ("x", ours(frame.x.micrometres()), koha.x),
        (
            "y",
            up(frame.y.micrometres(), frame.height.micrometres()),
            koha.y,
        ),
        ("width", ours(frame.width.micrometres()), koha.width),
        ("height", ours(frame.height.micrometres()), koha.height),
    ] {
        let gap = (length - theirs).abs();
        assert!(
            gap <= MICROMETRE,
            "{at} {what}: off by {gap} of {MICROMETRE}"
        );
        worst = worst.max(gap);
    }
    let lines: Vec<_> = planned
        .drawn
        .iter()
        .filter_map(|drawn| match drawn {
            Drawn::Line(line) => Some(line),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), koha.lines.len(), "{at}: lines {lines:?}");
    for (line, (font, size, x, baseline, text)) in lines.into_iter().zip(&koha.lines) {
        let at = format!("{at} line {text:?}");
        assert_eq!(line.text, *text, "{at}: text");
        assert_eq!((line.face, line.size), (face(font), *size), "{at}: face");
        worst = worst.max(near(&format!("{at} x"), line.x.micrometres(), *x));
        let gap = (page_height - ours(line.baseline.micrometres()) - baseline).abs();
        assert!(gap <= MICROMETRE, "{at} baseline: off by {gap}");
        worst = worst.max(gap);
    }
    worst = worst.max(barcode_gap(&at, planned, koha, page_height));
    worst.max(images_gap(&at, planned, koha, page_height))
}

/// Compares the planned card's barcode with Koha's; returns the largest gap, scaled.
fn barcode_gap(at: &str, planned: &PlannedCard, koha: &KohaCard, page_height: i128) -> i128 {
    let mut worst = 0;
    let barcodes: Vec<_> = planned
        .drawn
        .iter()
        .filter_map(|drawn| match drawn {
            Drawn::Barcode(barcode) => Some(barcode),
            _ => None,
        })
        .collect();
    match (barcodes.as_slice(), &koha.barcode) {
        ([barcode], Some((x, bottom, width, unit, _))) => {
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
            // Koha's block starts at its bottom; its bars stand from 9 to 29 units of `s`
            // (item 29.2).
            let bars_top = page_height - bottom - unit * 29;
            worst = worst.max(near(
                &format!("{at} bars top"),
                barcode.top.micrometres(),
                bars_top,
            ));
            worst = worst.max(near(
                &format!("{at} bar height"),
                barcode.height.micrometres(),
                unit * 20,
            ));
        }
        ([], None) => {}
        _ => panic!(
            "{at}: barcodes {barcodes:?} against Koha's {:?}",
            koha.barcode
        ),
    }
    worst
}

/// Compares the planned card's images with Koha's; returns the largest gap, scaled.
fn images_gap(at: &str, planned: &PlannedCard, koha: &KohaCard, page_height: i128) -> i128 {
    let up = |down: i64, height: i64| page_height - ours(down) - ours(height);
    let mut worst = 0;
    let images: Vec<_> = planned
        .drawn
        .iter()
        .filter_map(|drawn| match drawn {
            Drawn::Image(image) => Some(image),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), koha.images.len(), "{at}: images");
    for (image, (x, bottom, width, height)) in images.into_iter().zip(&koha.images) {
        worst = worst.max(near(&format!("{at} image x"), image.x.micrometres(), *x));
        let gap = (up(image.y.micrometres(), image.height.micrometres()) - bottom).abs();
        assert!(gap <= MICROMETRE, "{at} image bottom: off by {gap}");
        worst = worst.max(gap);
        // The width comes from the height already rounded to a micrometre, times the
        // image's proportions (here 2), so it may stand twice as far: still within one.
        near(
            &format!("{at} image width"),
            image.width.micrometres(),
            *width,
        );
        worst = worst.max(near(
            &format!("{at} image height"),
            image.height.micrometres(),
            *height,
        ));
    }
    worst
}

/// The values of `listed` in Elzevir's surname order, which must be the order of Koha's
/// fronts in `run`.
fn in_kohas_order(
    name: &str,
    listed: &[PatronCardData],
    run: &KohaRun,
    read: &Recording,
) -> Vec<CardValues> {
    let keys: Vec<OrderKey<'_>> = listed.iter().map(PatronCardData::order_key).collect();
    let order: Vec<&PatronCardData> = ordered(&keys, CardOrder::Surname)
        .into_iter()
        .filter_map(|index| listed.get(index))
        .collect();
    let numbers: Vec<&str> = order.iter().map(|card| card.card_number.as_str()).collect();
    let koha_numbers: Vec<&str> = run
        .cards
        .iter()
        .filter(|card| card.side == "F")
        .map(|card| {
            let patron = read.patrons.iter().find(|p| p.0 == card.patron).unwrap();
            patron.1.as_str()
        })
        .collect();
    assert_eq!(numbers, koha_numbers, "{name}: order");
    order
        .iter()
        .map(|card| card.values(CardLanguage::PortugueseBrazil))
        .collect()
}

/// The switched images' files, as the PDF takes them, by Koha number.
fn served(images: &[KohaImage]) -> Vec<(LibraryImageId, ServedImage)> {
    images
        .iter()
        .map(|image| {
            (
                LibraryImageId(i64::try_from(image.koha_id).unwrap()),
                ServedImage {
                    kind: image.file.kind(),
                    bytes: image.file.bytes().to_vec(),
                },
            )
        })
        .collect()
}

#[test]
fn every_card_text_barcode_and_image_lands_where_koha_puts_it() {
    let read = recording();
    let dump = plan(
        format!("{PATRONS}\n{ORACLE}").as_bytes(),
        date(2026, 12, 14),
        &TimeZone::UTC,
    )
    .unwrap();
    let (batch, settings) = dump.print_batch();
    assert!(settings.templates_left.is_empty());
    let (images, images_read) = dump.library_images();
    assert!(images_read.left.is_empty(), "{images_read:?}");
    let (designs, layouts) = dump.card_designs(&batch.sheets, &images);
    assert!(layouts.left.is_empty(), "{layouts:?}");
    assert_eq!(designs.len(), 2);
    let sizes = |id: i64| {
        images
            .iter()
            .find(|image| i64::try_from(image.koha_id).ok() == Some(id))
            .map(|image| ImageSize {
                width: image.file.width(),
                height: image.file.height(),
            })
    };
    let files = served(&images);
    let patrons: Vec<PatronCardData> = read
        .patrons
        .iter()
        .map(|(_, card, given, surname)| patron(card, given, surname))
        .collect();
    let printer = TypstPrinter::default();
    let mut worst = 0;
    let mut compared_cards = 0;
    for (name, run) in &read.runs {
        let sheet = batch
            .sheets
            .iter()
            .find(|sheet| sheet.koha_id == run.template && sheet.kind == SheetKind::Cards)
            .unwrap();
        let design = |koha: u64| {
            &designs
                .iter()
                .find(|design| design.koha_id == koha)
                .unwrap()
                .design
        };
        // The run's patrons, as each run printed them all but the card printer's first
        // three, in Koha's surname order.
        let listed = if run.back.is_some() {
            &patrons[..3]
        } else {
            &patrons[..]
        };
        let values = in_kohas_order(name, listed, run, &read);
        let print = CardPrint {
            sheet: &sheet.sheet,
            adjustment: &Adjustment::NONE,
            front: design(run.front),
            back: run.back.map(design),
            start: run.start,
        };
        let planned = card_print_plan(&print, &values, &sizes, printer.measure()).unwrap();
        assert!(
            planned.warnings.is_empty(),
            "{name}: {:?}",
            planned.warnings
        );
        assert_eq!(planned.cards.len(), run.cards.len(), "{name}");
        let page_height = ours(planned.page_height.micrometres());
        for (index, (ours, koha)) in planned.cards.iter().zip(&run.cards).enumerate() {
            worst = worst.max(compared(ours, index, koha, page_height));
            compared_cards += 1;
        }
        let pdf = printer
            .card_pdf(
                &planned,
                &CardArt {
                    images: &files,
                    separator: ',',
                },
            )
            .unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        if let Some(dir) = std::env::var_os("ELZEVIR_CARD_PDF_DIR") {
            std::fs::write(
                std::path::Path::new(&dir).join(format!("elzevir-{name}.pdf")),
                pdf,
            )
            .unwrap();
        }
    }
    // Seven fronts on the sheet; three fronts and their backs on the card printer.
    assert_eq!(compared_cards, 13);
    // Elzevir's whole micrometres against Koha's float points: at most 0.51 µm apart,
    // but for the image width above.
    assert!(worst * 100 <= MICROMETRE * 51, "{worst} of {MICROMETRE}");
}
