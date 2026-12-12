// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use elzevir_domain::print_sheet::{AdjustmentLength, Axis, SheetLength};

const fn um(micrometres: i64) -> Length {
    Length::from_micrometres(micrometres)
}

fn geometry() -> SheetDraft {
    SheetDraft {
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
    }
}

fn fields(name: Option<&str>) -> SheetFields {
    SheetFields {
        name: name.map(str::to_owned),
        description: Some("  ".to_owned()),
        unit: LengthUnit::Millimetre,
        geometry: geometry(),
        adjustment: None,
    }
}

fn adjustment(name: &str) -> AdjustmentFields {
    AdjustmentFields {
        name: name.to_owned(),
        tray: None,
        unit: LengthUnit::Millimetre,
        offset_across: Length::ZERO,
        offset_down: um(-500),
        creep_across: Length::ZERO,
        creep_down: Length::ZERO,
    }
}

fn problems(refusal: PrintSettingsRefusal) -> Vec<FieldProblem> {
    match refusal {
        PrintSettingsRefusal::Invalid(problems) => problems,
        other => panic!("not a form refusal: {other:?}"),
    }
}

#[test]
fn a_sheet_keeps_trimmed_text_and_drops_empty_text() {
    let (checked, sheet) = fields(Some("  Labels 5 × 13 ")).checked(false).unwrap();
    assert_eq!(checked.name.as_deref(), Some("Labels 5 × 13"));
    assert_eq!(checked.description, None);
    assert_eq!(sheet.positions(), 65);
}

#[test]
fn only_a_factory_sheet_may_go_without_a_name() {
    assert!(fields(None).checked(true).is_ok());
    assert!(fields(Some(" ")).checked(true).is_ok());
    assert_eq!(
        problems(fields(None).checked(false).unwrap_err()),
        [FieldProblem::NameMissing]
    );
}

#[test]
fn every_problem_of_a_sheet_form_is_listed() {
    let mut form = fields(Some(&"n".repeat(MAX_NAME + 1)));
    form.description = Some("d".repeat(MAX_DESCRIPTION + 1));
    form.geometry.page_width = Length::ZERO;
    form.geometry.rows = 0;
    assert_eq!(
        problems(form.checked(false).unwrap_err()),
        [
            FieldProblem::NameTooLong,
            FieldProblem::DescriptionTooLong,
            FieldProblem::Geometry(SheetRefusal::Zero(SheetLength::PageWidth)),
            FieldProblem::Geometry(SheetRefusal::BadCount(Axis::Down)),
        ]
    );
    // A name of exactly the longest, in characters rather than bytes, is accepted.
    assert!(fields(Some(&"ç".repeat(MAX_NAME))).checked(false).is_ok());
}

#[test]
fn an_adjustment_form_is_checked() {
    let checked = adjustment("  Laser do balcão ").checked().unwrap();
    assert_eq!(checked.name, "Laser do balcão");
    assert_eq!(
        checked
            .adjustment()
            .unwrap()
            .length(AdjustmentLength::OffsetDown),
        um(-500)
    );
    let mut form = adjustment("");
    form.tray = Some("t".repeat(MAX_TRAY + 1));
    form.creep_across = um(50_001);
    assert_eq!(
        problems(form.checked().unwrap_err()),
        [
            FieldProblem::NameMissing,
            FieldProblem::TrayTooLong,
            FieldProblem::Adjustment(AdjustmentRefusal(AdjustmentLength::CreepAcross)),
        ]
    );
}

#[test]
fn codes_round_trip() {
    for sheet in FactorySheet::ALL {
        assert_eq!(FactorySheet::from_code(sheet.code()), Some(sheet));
    }
    for state in [RowState::InUse, RowState::Retired] {
        assert_eq!(RowState::from_code(state.code()), Some(state));
    }
    assert_eq!(FactorySheet::from_code("letter"), None);
    assert_eq!(RowState::from_code(""), None);
}

#[test]
fn each_problem_has_its_own_message() {
    let all = [
        FieldProblem::NameMissing,
        FieldProblem::NameTooLong,
        FieldProblem::DescriptionTooLong,
        FieldProblem::TrayTooLong,
        FieldProblem::Geometry(SheetRefusal::Zero(SheetLength::PageWidth)),
        FieldProblem::Geometry(SheetRefusal::TooLong(SheetLength::PageWidth)),
        FieldProblem::Geometry(SheetRefusal::Negative(SheetLength::RowGap)),
        FieldProblem::Geometry(SheetRefusal::BadCount(Axis::Across)),
        FieldProblem::Geometry(SheetRefusal::StartsOffPage {
            axis: Axis::Across,
            overflow: Length::ZERO,
        }),
        FieldProblem::Geometry(SheetRefusal::PaddingTooLarge(Axis::Down)),
        FieldProblem::Adjustment(AdjustmentRefusal(AdjustmentLength::OffsetAcross)),
    ];
    let keys: std::collections::BTreeSet<_> = all.iter().map(|p| p.message_key()).collect();
    assert_eq!(keys.len(), all.len());
}

#[test]
fn a_card_design_form_is_checked() {
    use elzevir_domain::card_design::{CardDesign, CardRefusal};
    let fields = CardDesignFields {
        name: Some("  Infantil ".to_owned()),
        description: Some(" ".to_owned()),
        sheet: None,
        design: CardDesign::new_default(),
    };
    let checked = fields.checked(false).unwrap();
    assert_eq!(checked.name.as_deref(), Some("Infantil"));
    assert_eq!(checked.description, None);
    let factory = CardDesignFields {
        name: None,
        ..fields.clone()
    };
    assert!(factory.checked(true).is_ok());
    let empty = CardDesignFields {
        design: CardDesign {
            elements: Vec::new(),
            ..CardDesign::new_default()
        },
        ..factory
    };
    assert_eq!(
        problems(empty.checked(false).unwrap_err()),
        [
            FieldProblem::NameMissing,
            FieldProblem::Card(CardRefusal::NoElements)
        ]
    );
    for design in FactoryCardDesign::ALL {
        assert_eq!(FactoryCardDesign::from_code(design.code()), Some(design));
        assert!(design.design().refusals().is_empty());
    }
}
