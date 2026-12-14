// SPDX-License-Identifier: GPL-3.0-or-later
//! QR codes printed on cards (docs/specs/circulation/patron-cards.md, items 50, 51 and 55):
//! designs with QR codes of every content and of the smallest and largest size print to PDF,
//! each code where the plan puts it. With `ELZEVIR_CARD_QR_DIR` set, the test also writes
//! each PDF and the texts its codes hold, which `tools/print-scan/card_qr_scan.sh` renders
//! with `pdftoppm` and reads back with `zbarimg`.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::printing::{CardArt, LabelPrinter};
use elzevir_domain::card_design::{
    CardDesign, CardElement, CardPart, CardValues, CardWarning, Drawn, ImageSize, Position,
    QrElement, card_plan,
};
use elzevir_domain::length::Length;
use elzevir_domain::print_sheet::{Adjustment, Sheet, SheetDraft};
use elzevir_print::TypstPrinter;

fn mm(millimetres: i64) -> Length {
    Length::from_millimetres(millimetres)
}

/// A4 with one card of 190 × 270 mm, so the largest QR code fits beside another.
fn sheet() -> Sheet {
    Sheet::new(SheetDraft {
        page_width: mm(210),
        page_height: mm(297),
        label_width: mm(190),
        label_height: mm(270),
        top_margin: mm(13),
        left_margin: mm(10),
        top_padding: Length::ZERO,
        left_padding: Length::ZERO,
        columns: 1,
        rows: 1,
        column_gap: Length::ZERO,
        row_gap: Length::ZERO,
    })
    .unwrap()
}

fn qr(parts: Vec<CardPart>, size: i64, across: i64, down: i64) -> CardElement {
    CardElement::Qr(QrElement {
        position: Position::micrometres(across * 1_000, down * 1_000),
        parts,
        size: mm(size),
    })
}

fn fixed(text: &str) -> CardPart {
    CardPart::FixedText(text.to_owned())
}

/// Each design: a name and its two QR codes, which print one card number each.
fn designs() -> Vec<(&'static str, Vec<CardElement>)> {
    let address = "https://biblioteca.exemplo.org/entrar?cartao=";
    vec![
        (
            "smallest",
            vec![
                // The card number alone at the smallest size, and the address alone.
                qr(vec![CardPart::CardNumber], 10, 10, 10),
                qr(vec![fixed(address)], 10, 60, 10),
            ],
        ),
        (
            "joined",
            vec![
                // The address followed by the card number; a fixed text with accents.
                qr(vec![fixed(address), CardPart::CardNumber], 40, 10, 10),
                qr(
                    vec![fixed("Biblioteca Fictícia nº"), CardPart::CardNumber],
                    40,
                    80,
                    10,
                ),
            ],
        ),
        (
            "largest",
            vec![
                // 200 characters of fixed text and the card number at the largest size.
                qr(
                    vec![
                        fixed(&"0123456789".repeat(10)),
                        fixed(&"abcdefghij".repeat(10)),
                        CardPart::CardNumber,
                    ],
                    100,
                    10,
                    10,
                ),
                qr(vec![CardPart::CardNumber, fixed(" ok")], 50, 10, 150),
            ],
        ),
    ]
}

#[test]
fn qr_codes_of_every_content_and_size_print() {
    let printer = TypstPrinter::default();
    let card = CardValues(vec![(CardPart::CardNumber, "FICT-0042".to_owned())]);
    let no_image = |_: i64| None::<ImageSize>;
    for (name, elements) in designs() {
        let design = CardDesign {
            elements,
            ..CardDesign::new_default()
        };
        assert!(
            design.refusals().is_empty(),
            "{name}: {:?}",
            design.refusals()
        );
        let plan = card_plan(
            &sheet(),
            &Adjustment::NONE,
            &design,
            1,
            std::slice::from_ref(&card),
            &no_image,
            printer.measure(),
        )
        .unwrap();
        // Only the smallest size of a long text comes under 0.25 mm a module.
        let expected: &[CardWarning] = if name == "smallest" {
            &[CardWarning::NarrowModules]
        } else {
            &[]
        };
        assert_eq!(plan.warnings, expected, "{name}");
        let texts: Vec<String> = plan.cards[0]
            .drawn
            .iter()
            .filter_map(|drawn| match drawn {
                Drawn::Qr(qr) => Some(qr.text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 2, "{name}");
        let pdf = printer
            .card_pdf(
                &plan,
                &CardArt {
                    images: &[],
                    separator: ',',
                },
            )
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"), "{name}");
        let svg = printer.card_svg(&plan, &[], ',').unwrap();
        assert!(svg.contains("<svg"), "{name}");
        if let Some(dir) = std::env::var_os("ELZEVIR_CARD_QR_DIR") {
            let dir = std::path::Path::new(&dir);
            std::fs::write(dir.join(format!("{name}.pdf")), pdf).unwrap();
            let mut sorted = texts.clone();
            sorted.sort();
            std::fs::write(dir.join(format!("{name}.txt")), sorted.join("\n") + "\n").unwrap();
        }
    }
}
