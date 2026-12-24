// SPDX-License-Identifier: GPL-3.0-or-later
//! Label plans measured with the bundled fonts and drawn by Typst
//! (docs/specs/catalog/labels.md, items 32.4, 36 and 47).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::printing::LabelPrinter;
use elzevir_domain::label_design::{
    Arrangement, Design, Face, FontFamily, LabelValues, Part, Style, plan,
};
use elzevir_domain::length::Length;
use elzevir_domain::print_sheet::{Adjustment, Sheet, SheetDraft};
use elzevir_print::TypstPrinter;

fn um(value: i64) -> Length {
    Length::from_micrometres(value)
}

/// The factory sheet "A4, 65 labels" (item 13).
fn a4_65() -> Sheet {
    Sheet::new(SheetDraft {
        page_width: um(210_000),
        page_height: um(297_000),
        label_width: um(38_100),
        label_height: um(21_200),
        top_margin: um(10_700),
        left_margin: um(4_700),
        top_padding: Length::ZERO,
        left_padding: Length::ZERO,
        columns: 5,
        rows: 13,
        column_gap: um(2_500),
        row_gap: Length::ZERO,
    })
    .unwrap()
}

fn face(family: FontFamily, style: Style) -> Face {
    Face { family, style }
}

fn book(call_number: &str, barcode: &str) -> LabelValues {
    LabelValues(vec![
        (Part::Title, "Memórias de um livro fictício".to_owned()),
        (Part::CallNumber, call_number.to_owned()),
        (Part::Barcode, barcode.to_owned()),
    ])
}

#[test]
fn the_bundled_fonts_measure_with_their_advance_widths() {
    let printer = TypstPrinter::default();
    let measure = printer.measure();
    // Liberation Mono: every character is 1,229 of 2,048 units, 2,117 µm at 10 points.
    let mono = face(FontFamily::Mono, Style::Regular);
    assert_eq!(measure.width(mono, 10, "8"), um(2_117));
    assert_eq!(measure.width(mono, 10, "8888888888"), um(21_170));
    // Proportional faces: "W" is wider than "i", and bold is wider than regular.
    let serif = face(FontFamily::Serif, Style::Regular);
    assert!(measure.width(serif, 10, "W") > measure.width(serif, 10, "i"));
    let sans = face(FontFamily::Sans, Style::Regular);
    let bold = face(FontFamily::Sans, Style::Bold);
    assert!(measure.width(bold, 10, "Elzevir") > measure.width(sans, 10, "Elzevir"));
    // Typst's own DejaVu Sans Mono is found too, and accents are measured.
    let dejavu = face(FontFamily::DejaVuSansMono, Style::Bold);
    assert_eq!(
        measure.width(dejavu, 9, "ÁÇ"),
        measure.width(dejavu, 9, "AC")
    );
    // Ascender and descender of Liberation Serif: 1,825 and 443 of 2,048 units.
    assert_eq!(measure.ascent(serif, 10), um(3_144));
    assert_eq!(measure.descent(serif, 10), um(763));
}

#[test]
fn the_factory_spine_design_centres_each_split_line_on_its_label() {
    let printer = TypstPrinter::default();
    let measure = printer.measure();
    let design = Design::factory_spine();
    let plan = plan(
        &a4_65(),
        &Adjustment::NONE,
        &design,
        1,
        &[book("869.3 A474d v.2 ex.3", "0001")],
        measure,
    )
    .unwrap();
    let label = &plan.labels[0];
    let texts: Vec<_> = label.lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(texts, ["869.3", "A474d", "v.2", "ex.3"]);
    let centre = label.frame.x.micrometres() + label.frame.width.micrometres() / 2;
    let bold = face(FontFamily::DejaVuSansMono, Style::Bold);
    for line in &label.lines {
        let width = measure.width(bold, 9, &line.text).micrometres();
        assert!(
            (line.x.micrometres() + width / 2 - centre).abs() <= 1,
            "{}",
            line.text
        );
    }
    // The block of lines is centred down the label, as today's template does.
    let regular = face(FontFamily::DejaVuSansMono, Style::Regular);
    let top = label.lines[0].baseline.micrometres() - measure.ascent(regular, 9).micrometres();
    let bottom = label.lines[3].baseline.micrometres() + measure.descent(regular, 9).micrometres();
    let middle = label.frame.y.micrometres() + label.frame.height.micrometres() / 2;
    assert!((top.midpoint(bottom) - middle).abs() <= 1);
    assert!(label.barcode.is_none());
}

#[test]
fn a_plan_is_drawn_as_pdf_and_its_first_page_as_svg() {
    let printer = TypstPrinter::default();
    let design = Design {
        arrangement: Arrangement::TextThenBarcode,
        symbology: elzevir_domain::symbology::Symbology::Code128,
        outlines: true,
        ..Design::new_default()
    };
    // 66 labels: a full sheet and one on a second page.
    let labels = vec![book("869.3 A474d", "Lv-0901"); 66];
    let plan = plan(
        &a4_65(),
        &Adjustment::NONE,
        &design,
        1,
        &labels,
        printer.measure(),
    )
    .unwrap();
    assert_eq!(plan.pages, 2);
    let pdf = printer.label_pdf(&plan).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    let svg = printer.label_svg(&plan).unwrap();
    assert!(svg.starts_with("<svg"));
    // The page is A4: 595.28 × 841.89 points.
    assert!(svg.contains("595.27"), "{svg:.200}");
    // Each label has its edge drawn; a label that is the whole drawing has the page's.
    assert!(svg.contains("stroke="), "{svg:.2000}");
    let alone = printer.label_svg(&plan.first_alone().unwrap()).unwrap();
    assert!(alone.starts_with("<svg"));
    assert!(!alone.contains("stroke="), "{alone:.2000}");
}

#[test]
fn an_empty_plan_still_draws_one_blank_page() {
    let printer = TypstPrinter::default();
    let plan = plan(
        &a4_65(),
        &Adjustment::NONE,
        &Design::factory_spine(),
        1,
        &[],
        printer.measure(),
    )
    .unwrap();
    assert!(printer.label_svg(&plan).unwrap().starts_with("<svg"));
}
