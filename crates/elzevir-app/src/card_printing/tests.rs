// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::card_design::{CardDesign, CardPart};
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{SheetDraft, SheetKind};
use jiff::civil::date;

use super::*;
use crate::print_settings::{AdjustmentFields, CardDesignFields, SheetFields};

const IN_USE: RowState = RowState::InUse;
const RETIRED: RowState = RowState::Retired;

fn design(id: i64, state: RowState, side: Side, sheet: Option<i64>) -> StoredCardDesign {
    let mut design = CardDesign::factory_card();
    design.side = side;
    StoredCardDesign {
        id: CardDesignId(id),
        row_version: 1,
        factory: None,
        state,
        fields: CardDesignFields {
            name: Some(format!("Design {id}")),
            description: None,
            sheet: sheet.map(SheetId),
            design,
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
                label_width: mm(86),
                label_height: mm(54),
                top_margin: mm(10),
                left_margin: mm(10),
                top_padding: Length::ZERO,
                left_padding: Length::ZERO,
                columns: 2,
                rows: 5,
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

fn rows() -> (
    Vec<StoredCardDesign>,
    Vec<StoredSheet>,
    Vec<StoredAdjustment>,
) {
    (
        vec![
            design(1, IN_USE, Side::Front, None),
            design(2, IN_USE, Side::Front, Some(3)),
            design(3, IN_USE, Side::Back, None),
            design(4, RETIRED, Side::Back, None),
        ],
        vec![
            sheet(1, SheetKind::Labels, IN_USE, None),
            sheet(2, SheetKind::Cards, IN_USE, Some(1)),
            sheet(3, SheetKind::Cards, IN_USE, None),
            sheet(4, SheetKind::Cards, RETIRED, None),
        ],
        vec![adjustment(1, IN_USE), adjustment(2, RETIRED)],
    )
}

fn ids<T>(rows: &[T], id: impl Fn(&T) -> i64) -> Vec<i64> {
    rows.iter().map(id).collect()
}

#[test]
fn the_default_design_and_sheet_come_first_and_backs_are_back_designs() {
    let (designs, sheets, adjustments) = rows();
    let defaults = CardPrintDefaults {
        design: Some(CardDesignId(3)),
        sheet: Some(SheetId(2)),
    };
    let offers = card_print_offers(
        designs,
        sheets,
        adjustments,
        defaults,
        CardPrintAsked::default(),
    );
    assert_eq!(ids(&offers.designs, |row| row.id.0), [3, 1, 2]);
    assert_eq!(
        ids(&offers.backs, |row| row.id.0),
        [3],
        "in use and back only"
    );
    assert_eq!(
        ids(&offers.sheets, |row| row.id.0),
        [2, 3],
        "cards sheets in use"
    );
    assert_eq!(offers.design, Some(CardDesignId(3)));
    assert_eq!(offers.back, None, "fronts only unless asked");
    assert_eq!(offers.sheet, Some(SheetId(2)));
    assert_eq!(
        offers.adjustment,
        Some(AdjustmentId(1)),
        "the sheet's default"
    );
    assert_eq!(ids(&offers.adjustments, |row| row.id.0), [1]);
}

#[test]
fn a_design_brings_its_sheet_and_retired_rows_asked_for_stay() {
    let (designs, sheets, adjustments) = rows();
    let asked = CardPrintAsked {
        design: Some(CardDesignId(2)),
        back: Some(CardDesignId(4)),
        sheet: None,
        adjustment: AdjustmentChoice::Chosen(AdjustmentId(2)),
        order: CardOrder::Surname,
    };
    let defaults = CardPrintDefaults {
        design: Some(CardDesignId(1)),
        sheet: Some(SheetId(2)),
    };
    let offers = card_print_offers(designs, sheets, adjustments, defaults, asked);
    assert_eq!(
        offers.sheet,
        Some(SheetId(3)),
        "the design's preferred sheet"
    );
    assert_eq!(offers.back, Some(CardDesignId(4)));
    assert_eq!(offers.chosen_back().unwrap().id, CardDesignId(4));
    assert_eq!(offers.adjustment, Some(AdjustmentId(2)));
    let (designs, sheets, adjustments) = rows();
    let unknown = CardPrintAsked {
        design: Some(CardDesignId(9)),
        back: Some(CardDesignId(1)),
        sheet: Some(SheetId(1)),
        adjustment: AdjustmentChoice::None,
        order: CardOrder::AsListed,
    };
    let offers = card_print_offers(designs, sheets, adjustments, defaults, unknown);
    assert_eq!(
        offers.design,
        Some(CardDesignId(1)),
        "falls back to the first"
    );
    assert_eq!(offers.back, None, "a front design is no back");
    assert_eq!(
        offers.sheet,
        Some(SheetId(2)),
        "a labels sheet is not offered"
    );
    assert_eq!(offers.adjustment, None);
}

fn patron(card: &str, given: Option<&str>, surname: &str) -> PatronCardData {
    PatronCardData {
        given_name: given.map(str::to_owned),
        surname: surname.to_owned(),
        card_number: card.to_owned(),
        category: "Readers".to_owned(),
        home_branch: "Central".to_owned(),
        enrolled: date(2026, 1, 1),
        expires: Some(date(2027, 3, 12)),
        fields: Vec::new(),
    }
}

#[test]
fn cards_come_in_the_chosen_order_and_gone_patrons_are_named_by_place() {
    let read = vec![
        Some(patron("C-3", Some("Rui"), "Inventada")),
        None,
        Some(patron("C-1", Some("Ána"), "Ébano")),
        Some(patron("C-2", None, "abreu")),
        None,
    ];
    let listed = cards_to_print(&read, CardOrder::AsListed, CardLanguage::English);
    assert_eq!(listed.card_numbers, ["C-3", "C-1", "C-2"]);
    assert_eq!(listed.gone, [2, 5]);
    let by_surname = cards_to_print(&read, CardOrder::Surname, CardLanguage::English);
    assert_eq!(
        by_surname.card_numbers,
        ["C-2", "C-1", "C-3"],
        "accents and case ignored"
    );
    let by_given = cards_to_print(&read, CardOrder::GivenName, CardLanguage::PortugueseBrazil);
    assert_eq!(
        by_given.card_numbers,
        ["C-2", "C-1", "C-3"],
        "no given name first"
    );
    assert_eq!(
        by_given.values[0].value(&CardPart::ExpiresOn).as_deref(),
        Some("12/03/2027")
    );
}

#[test]
fn the_report_places_each_problem_on_its_page_and_side() {
    let cards = CardsToPrint {
        values: vec![CardValues::default(); 3],
        card_numbers: vec!["a-1".to_owned(), "B-2".to_owned(), "C-3".to_owned()],
        gone: vec![4],
    };
    let refusal = SymbolRefusal::Code39Character { character: 'a' };
    let plan = CardPlan {
        pages: 4,
        warnings: vec![
            CardWarning::Barcode {
                card: 0,
                back: false,
                refusal,
            },
            CardWarning::Cut {
                card: 2,
                back: true,
                element: 0,
            },
            CardWarning::Cut {
                card: 2,
                back: true,
                element: 1,
            },
            CardWarning::Outside {
                back: true,
                element: 2,
            },
            CardWarning::NarrowBars,
            CardWarning::Qr {
                card: 1,
                back: false,
                refusal: QrRefusal::Empty,
            },
            CardWarning::NarrowModules,
        ],
        ..CardPlan::default()
    };
    // A sheet of 2 cards from position 2, with backs: card 0 is page 1 position 2, card 2
    // is on the second sheet (pages 3 and 4), position 2.
    let report = CardPrintReport::of(&plan, &cards, 2, 2, 2);
    assert_eq!(report.cards, 3);
    assert_eq!(
        report.barcodes,
        [CardBarcodeProblem {
            spot: CardSpot {
                page: 1,
                position: 2,
                back: false
            },
            card_number: "a-1".to_owned(),
            refusal,
        }]
    );
    assert_eq!(
        report.cut,
        [CardSpot {
            page: 4,
            position: 2,
            back: true
        }],
        "one line per card side"
    );
    assert_eq!(
        report.outside,
        [DesignElement {
            element: 3,
            back: true
        }]
    );
    assert!(report.narrow_bars);
    assert_eq!(
        report.qr_codes,
        [CardQrProblem {
            spot: CardSpot {
                page: 3,
                position: 1,
                back: false
            },
            card_number: "B-2".to_owned(),
            refusal: QrRefusal::Empty,
        }]
    );
    assert!(report.narrow_modules);
    assert_eq!(report.count(), 7);
}
