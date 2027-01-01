// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::label_design::{Design, LabelValues, Part, Plan, PlanWarning};
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{SheetDraft, SheetKind};
use elzevir_domain::symbology::SymbolRefusal;

use super::*;
use crate::print_settings::{AdjustmentFields, DesignFields, SheetFields};

fn design(id: i64, state: RowState, sheet: Option<i64>) -> StoredDesign {
    StoredDesign {
        id: DesignId(id),
        row_version: 1,
        factory: None,
        state,
        fields: DesignFields {
            name: Some(format!("Design {id}")),
            description: None,
            sheet: sheet.map(SheetId),
            design: Design::factory_spine(),
        },
        uses: 0,
    }
}

fn sheet(id: i64, kind: SheetKind, state: RowState, adjustment: Option<i64>) -> StoredSheet {
    let mm = Length::from_millimetres;
    StoredSheet {
        id: SheetId(id),
        row_version: 1,
        kind,
        factory: None,
        state,
        fields: SheetFields {
            name: Some(format!("Sheet {id}")),
            description: None,
            unit: LengthUnit::Millimetre,
            geometry: SheetDraft {
                page_width: mm(210),
                page_height: mm(297),
                label_width: mm(38),
                label_height: mm(21),
                top_margin: mm(10),
                left_margin: mm(5),
                top_padding: mm(1),
                left_padding: mm(1),
                columns: 5,
                rows: 13,
                column_gap: Length::ZERO,
                row_gap: Length::ZERO,
            },
            adjustment: adjustment.map(AdjustmentId),
        },
        uses: 0,
    }
}

fn adjustment(id: i64, state: RowState) -> StoredAdjustment {
    StoredAdjustment {
        id: AdjustmentId(id),
        row_version: 1,
        state,
        fields: AdjustmentFields {
            name: format!("Adjustment {id}"),
            tray: None,
            unit: LengthUnit::Millimetre,
            offset_across: Length::ZERO,
            offset_down: Length::ZERO,
            creep_across: Length::ZERO,
            creep_down: Length::ZERO,
        },
        sheets: 0,
    }
}

const IN_USE: RowState = RowState::InUse;
const RETIRED: RowState = RowState::Retired;

fn rows() -> (Vec<StoredDesign>, Vec<StoredSheet>, Vec<StoredAdjustment>) {
    (
        vec![
            design(1, IN_USE, None),
            design(2, IN_USE, Some(4)),
            design(3, RETIRED, None),
        ],
        vec![
            sheet(1, SheetKind::Labels, IN_USE, None),
            sheet(2, SheetKind::Cards, IN_USE, None),
            sheet(3, SheetKind::Labels, IN_USE, Some(2)),
            sheet(4, SheetKind::Labels, IN_USE, Some(1)),
            sheet(5, SheetKind::Labels, RETIRED, None),
        ],
        vec![
            adjustment(1, IN_USE),
            adjustment(2, IN_USE),
            adjustment(3, RETIRED),
        ],
    )
}

fn ids<T>(rows: &[T], id: impl Fn(&T) -> i64) -> Vec<i64> {
    rows.iter().map(id).collect()
}

#[test]
fn the_form_offers_the_defaults_first_and_chooses_them() {
    let (designs, sheets, adjustments) = rows();
    let defaults = PrintDefaults {
        design: Some(DesignId(1)),
        sheet: Some(SheetId(3)),
    };
    let offers = print_offers(
        designs,
        sheets,
        adjustments,
        defaults,
        PrintAsked::default(),
    );
    // Retired rows and cards sheets are not offered.
    assert_eq!(ids(&offers.designs, |row| row.id.0), [1, 2]);
    assert_eq!(ids(&offers.sheets, |row| row.id.0), [3, 1, 4]);
    // The default sheet's default adjustment comes first and is chosen.
    assert_eq!(ids(&offers.adjustments, |row| row.id.0), [2, 1]);
    assert_eq!(offers.design, Some(DesignId(1)));
    assert_eq!(offers.sheet, Some(SheetId(3)));
    assert_eq!(offers.adjustment, Some(AdjustmentId(2)));
}

#[test]
fn a_designs_preferred_sheet_comes_before_the_default_sheet() {
    let (designs, sheets, adjustments) = rows();
    let defaults = PrintDefaults {
        design: Some(DesignId(1)),
        sheet: Some(SheetId(3)),
    };
    let asked = PrintAsked {
        design: Some(DesignId(2)),
        ..PrintAsked::default()
    };
    let offers = print_offers(designs, sheets, adjustments, defaults, asked);
    assert_eq!(ids(&offers.designs, |row| row.id.0), [1, 2]);
    assert_eq!(ids(&offers.sheets, |row| row.id.0), [4, 1, 3]);
    assert_eq!(offers.sheet, Some(SheetId(4)));
    assert_eq!(offers.adjustment, Some(AdjustmentId(1)));
}

#[test]
fn retired_rows_asked_for_keep_working_and_none_is_a_choice() {
    let (designs, sheets, adjustments) = rows();
    let asked = PrintAsked {
        design: Some(DesignId(3)),
        sheet: Some(SheetId(5)),
        adjustment: AdjustmentChoice::Chosen(AdjustmentId(3)),
    };
    let offers = print_offers(
        designs.clone(),
        sheets.clone(),
        adjustments.clone(),
        PrintDefaults::default(),
        asked,
    );
    assert_eq!(ids(&offers.designs, |row| row.id.0), [1, 2, 3]);
    assert_eq!(offers.design, Some(DesignId(3)));
    assert_eq!(offers.sheet, Some(SheetId(5)));
    assert_eq!(offers.adjustment, Some(AdjustmentId(3)));
    let asked = PrintAsked {
        sheet: Some(SheetId(3)),
        adjustment: AdjustmentChoice::None,
        ..PrintAsked::default()
    };
    let offers = print_offers(
        designs,
        sheets,
        adjustments,
        PrintDefaults::default(),
        asked,
    );
    assert_eq!(offers.sheet, Some(SheetId(3)));
    assert_eq!(offers.adjustment, None);
}

#[test]
fn a_choice_that_is_not_offered_falls_back_to_the_first_offer() {
    let (designs, sheets, adjustments) = rows();
    let asked = PrintAsked {
        design: Some(DesignId(99)),
        // A cards sheet is never a labels print's sheet.
        sheet: Some(SheetId(2)),
        adjustment: AdjustmentChoice::Chosen(AdjustmentId(99)),
    };
    let offers = print_offers(
        designs,
        sheets,
        adjustments,
        PrintDefaults::default(),
        asked,
    );
    assert_eq!(offers.design, Some(DesignId(1)));
    assert_eq!(offers.sheet, Some(SheetId(1)));
    assert_eq!(offers.adjustment, None);
    let empty = print_offers(
        Vec::new(),
        Vec::new(),
        Vec::new(),
        PrintDefaults::default(),
        PrintAsked::default(),
    );
    assert_eq!(
        (empty.design, empty.sheet, empty.adjustment),
        (None, None, None)
    );
}

fn barcode(text: &str) -> LabelValues {
    LabelValues(vec![(Part::Barcode, text.to_owned())])
}

#[test]
fn the_report_places_each_problem_on_its_page_and_position() {
    let values = vec![
        barcode("ok"),
        LabelValues(Vec::new()),
        barcode("abc"),
        barcode("x"),
    ];
    let plan = Plan {
        pages: 2,
        warnings: vec![
            PlanWarning::Barcode {
                label: 1,
                refusal: SymbolRefusal::Empty,
            },
            PlanWarning::Barcode {
                label: 2,
                refusal: SymbolRefusal::Code39Character { character: 'a' },
            },
            PlanWarning::NarrowBars,
            PlanWarning::Cut { label: 3 },
        ],
        ..Plan::default()
    };
    // Four positions a page, from position 3: Items fall on 1·3, 1·4, 2·1 and 2·2.
    let report = PrintReport::of(&plan, &values, Arrangement::TextThenBarcode, 3, 4);
    let at = |page, position| Spot { page, position };
    assert_eq!(report.without_barcode, [at(1, 4)]);
    assert_eq!(
        report.barcodes,
        [BarcodeProblem {
            spot: at(2, 1),
            barcode: Some("abc".to_owned()),
            refusal: SymbolRefusal::Code39Character { character: 'a' },
        }]
    );
    assert_eq!(report.cut, [at(2, 2)]);
    assert_eq!(report.sheet_wide, [PlanWarning::NarrowBars]);
    assert_eq!((report.pages, report.count()), (2, 4));
}

#[test]
fn an_alternating_print_reports_the_barcode_on_the_second_label_of_its_pair() {
    let values = vec![barcode("ok"), barcode("abc")];
    let plan = Plan {
        warnings: vec![
            PlanWarning::Cut { label: 1 },
            PlanWarning::Barcode {
                label: 1,
                refusal: SymbolRefusal::Code39Character { character: 'a' },
            },
        ],
        ..Plan::default()
    };
    let report = PrintReport::of(&plan, &values, Arrangement::Alternating, 1, 65);
    let at = |position| Spot { page: 1, position };
    assert_eq!(report.cut, [at(3)]);
    assert_eq!(report.barcodes.first().map(|each| each.spot), Some(at(4)));
}

#[test]
fn a_csv_row_holds_each_elements_text_then_the_encoded_barcode() {
    use elzevir_domain::label_design::Element;
    use elzevir_domain::symbology::Symbology;
    let design = Design {
        arrangement: Arrangement::TextThenBarcode,
        symbology: Symbology::Code39Mod43,
        elements: vec![
            Element {
                parts: vec![Part::Title, Part::Subtitle],
                most_lines: 2,
                ..Element::of(Part::Title)
            },
            Element::of(Part::FixedText("Biblioteca".to_owned())),
            Element::of(Part::CallNumber),
        ],
        ..Design::new_default()
    };
    let values = LabelValues(vec![
        (Part::Title, "Dom Casmurro /".to_owned()),
        (Part::Subtitle, "romance".to_owned()),
        (Part::CallNumber, "869.3 A345d /".to_owned()),
        (Part::Barcode, "ABC".to_owned()),
    ]);
    let row = csv_row(&design, &values);
    // The trailing slash goes, except from the call number; Code 39 mod 43 adds its check.
    assert_eq!(
        row,
        [
            "Dom Casmurro romance",
            "Biblioteca",
            "869.3 A345d /",
            "ABCX"
        ]
    );
    let text_only = Design {
        arrangement: Arrangement::TextOnly,
        ..design.clone()
    };
    assert_eq!(csv_row(&text_only, &values).len(), 3, "no barcode column");
    let unreadable = LabelValues(vec![(Part::Barcode, "abc".to_owned())]);
    assert_eq!(csv_row(&design, &unreadable)[3], "", "the report says why");
}

#[test]
fn the_csv_quotes_what_needs_it_and_guards_formulas() {
    let header = vec!["Title".to_owned(), "Barcode".to_owned()];
    let rows = vec![
        vec!["=SUM(A1)".to_owned(), "-12".to_owned()],
        vec!["Pão, \"Doce\"".to_owned(), "@x".to_owned()],
        vec!["+1".to_owned(), String::new()],
    ];
    assert_eq!(
        csv(&header, &rows),
        "\u{feff}Title,Barcode\r\n'=SUM(A1),'-12\r\n\"Pão, \"\"Doce\"\"\",'@x\r\n'+1,\r\n"
    );
    // Nor does a space or a tab before the sign make it one.
    assert_eq!(
        csv(
            &["Title".to_owned()],
            &[vec![" =1+1".to_owned()], vec!["\t@x".to_owned()]]
        ),
        "\u{feff}Title\r\n' =1+1\r\n'\t@x\r\n"
    );
}
