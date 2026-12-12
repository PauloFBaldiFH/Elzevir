// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use proptest::prelude::*;

/// A length in micrometres.
const fn um(micrometres: i64) -> Length {
    Length::from_micrometres(micrometres)
}

/// The A4 sheet of 65 spine labels that Elzevir prints today (item 13).
fn a4_65() -> SheetDraft {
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

/// The A4 sheet of 10 ID-1 cards (item 13).
fn a4_cards() -> SheetDraft {
    SheetDraft {
        label_width: um(85_600),
        label_height: um(54_000),
        top_margin: um(7_500),
        left_margin: um(14_400),
        top_padding: um(4_000),
        left_padding: um(4_000),
        columns: 2,
        rows: 5,
        column_gap: um(10_000),
        row_gap: um(3_000),
        ..a4_65()
    }
}

#[test]
fn the_factory_sheets_are_accepted() {
    let labels = Sheet::new(a4_65()).unwrap();
    assert_eq!(labels.positions(), 65);
    assert_eq!(labels.overflow(Axis::Across), None);
    assert_eq!(labels.overflow(Axis::Down), None);
    assert_eq!(Sheet::new(a4_cards()).unwrap().positions(), 10);
}

#[test]
fn positions_run_in_reading_order() {
    let sheet = Sheet::new(a4_65()).unwrap();
    let first = sheet.label_box(&Adjustment::NONE, 1).unwrap();
    assert_eq!((first.row, first.column), (1, 1));
    assert_eq!((first.x, first.y), (um(4_700), um(10_700)));
    assert_eq!((first.width, first.height), (um(38_100), um(21_200)));
    let seventh = sheet.label_box(&Adjustment::NONE, 7).unwrap();
    assert_eq!((seventh.row, seventh.column), (2, 2));
    assert_eq!(seventh.x, um(45_300));
    assert_eq!(seventh.y, um(31_900));
    let last = sheet.label_box(&Adjustment::NONE, 65).unwrap();
    assert_eq!((last.row, last.column), (13, 5));
    assert_eq!(last.x, um(167_100));
    assert_eq!(last.y, um(265_100));
    assert_eq!(sheet.label_box(&Adjustment::NONE, 0), None);
    assert_eq!(sheet.label_box(&Adjustment::NONE, 66), None);
    assert_eq!(sheet.label_boxes(&Adjustment::NONE).len(), 65);
}

#[test]
fn an_adjustment_moves_the_grid_and_grows_each_label() {
    let sheet = Sheet::new(a4_cards()).unwrap();
    let adjustment = Adjustment::new(um(1_000), um(-500), um(200), um(100)).unwrap();
    let first = sheet.label_box(&adjustment, 1).unwrap();
    assert_eq!((first.x, first.y), (um(15_400), um(7_000)));
    assert_eq!((first.width, first.height), (um(85_800), um(54_100)));
    // Creep adds up once per column and row before the box, as in Koha.
    let last = sheet.label_box(&adjustment, 10).unwrap();
    assert_eq!(last.x, um(111_200));
    assert_eq!(last.y, um(235_400));
}

#[test]
fn each_problem_of_a_draft_is_named() {
    let draft = SheetDraft {
        page_width: Length::ZERO,
        label_height: um(-1_000),
        row_gap: um(1_000_001),
        columns: 0,
        rows: 100,
        ..a4_65()
    };
    assert_eq!(
        Sheet::new(draft).unwrap_err(),
        [
            SheetRefusal::Zero(SheetLength::PageWidth),
            SheetRefusal::Negative(SheetLength::LabelHeight),
            SheetRefusal::TooLong(SheetLength::RowGap),
            SheetRefusal::BadCount(Axis::Across),
            SheetRefusal::BadCount(Axis::Down),
        ]
    );
}

#[test]
fn a_column_that_starts_off_the_page_is_refused() {
    // Six columns: the last starts at 4.7 + 5 × 40.6 = 207.7 mm, on the page.
    let six = SheetDraft {
        columns: 6,
        ..a4_65()
    };
    let sheet = Sheet::new(six).unwrap();
    assert_eq!(sheet.overflow(Axis::Across), Some(um(35_800)));
    // Seven: the last would start at 248.3 mm, past the 210 mm page.
    let seven = SheetDraft {
        columns: 7,
        ..a4_65()
    };
    assert_eq!(
        Sheet::new(seven).unwrap_err(),
        [SheetRefusal::StartsOffPage {
            axis: Axis::Across,
            overflow: um(38_300),
        }]
    );
    // A row that would start exactly on the edge is off the page too.
    let edge = SheetDraft {
        rows: 1,
        top_margin: um(297_000),
        ..a4_65()
    };
    assert_eq!(
        Sheet::new(edge).unwrap_err(),
        [SheetRefusal::StartsOffPage {
            axis: Axis::Down,
            overflow: Length::ZERO,
        }]
    );
}

#[test]
fn the_copys_overflowing_templates_are_accepted() {
    // One of the copy's label templates, in centimetres: its grid ends 0.6 mm past the
    // page's right edge and 1.2 mm past its bottom, and Koha prints it.
    let template = SheetDraft {
        page_width: um(211_000),
        page_height: um(298_000),
        label_width: um(38_000),
        label_height: um(21_000),
        top_margin: um(25_000),
        left_margin: um(9_600),
        top_padding: um(1_500),
        left_padding: um(3_500),
        columns: 5,
        rows: 13,
        column_gap: um(3_000),
        row_gap: um(100),
    };
    let sheet = Sheet::new(template).unwrap();
    assert_eq!(sheet.overflow(Axis::Across), Some(um(600)));
    assert_eq!(sheet.overflow(Axis::Down), Some(um(1_200)));
}

#[test]
fn padding_must_leave_room_in_the_label() {
    let draft = SheetDraft {
        left_padding: um(38_100),
        top_padding: um(30_000),
        ..a4_65()
    };
    assert_eq!(
        Sheet::new(draft).unwrap_err(),
        [
            SheetRefusal::PaddingTooLarge(Axis::Across),
            SheetRefusal::PaddingTooLarge(Axis::Down),
        ]
    );
}

#[test]
fn an_adjustment_stays_within_50_mm() {
    assert!(Adjustment::new(um(50_000), um(-50_000), um(0), um(0)).is_ok());
    assert_eq!(
        Adjustment::new(um(50_001), um(0), um(0), um(-51_000)).unwrap_err(),
        [
            AdjustmentRefusal(AdjustmentLength::OffsetAcross),
            AdjustmentRefusal(AdjustmentLength::CreepDown),
        ]
    );
    let adjustment = Adjustment::new(um(1_000), um(2_000), um(3_000), um(4_000)).unwrap();
    assert_eq!(adjustment.length(AdjustmentLength::CreepAcross), um(3_000));
    assert_eq!(Adjustment::default(), Adjustment::NONE);
}

/// Patron cards, item 41: the back of a card lands where its front's box lands with the
/// sheet turned over on its long edge, even when the margins differ, and the adjustment
/// then moves and grows the back's columns from the back's left edge.
#[test]
fn a_back_is_its_fronts_box_reflected_then_adjusted() {
    let sheet = Sheet::new(SheetDraft {
        left_margin: um(10_000),
        ..a4_cards()
    })
    .unwrap();
    let first = sheet.reflected_box(&Adjustment::NONE, 1).unwrap();
    assert_eq!((first.row, first.column), (1, 2));
    assert_eq!(first.x, um(114_400));
    assert_eq!(first.y, um(7_500));
    let second = sheet.reflected_box(&Adjustment::NONE, 2).unwrap();
    assert_eq!((second.row, second.column), (1, 1));
    assert_eq!(second.x, um(18_800));
    let adjustment = Adjustment::new(um(1_000), um(-500), um(500), um(100)).unwrap();
    let moved = sheet.reflected_box(&adjustment, 3).unwrap();
    let front = sheet.label_box(&adjustment, 3).unwrap();
    assert_eq!((moved.position, moved.row, moved.column), (3, 2, 2));
    assert_eq!(moved.x, um(114_400 + 1_000 + 500));
    assert_eq!(
        (moved.y, moved.width, moved.height),
        (front.y, front.width, front.height)
    );
    assert_eq!(sheet.reflected_box(&Adjustment::NONE, 11), None);
}

fn length(range: std::ops::RangeInclusive<i64>) -> impl Strategy<Value = Length> {
    range.prop_map(Length::from_micrometres)
}

fn draft() -> impl Strategy<Value = SheetDraft> {
    (
        (length(1..=1_000_000), length(1..=1_000_000)),
        (length(1..=300_000), length(1..=300_000)),
        (length(0..=100_000), length(0..=100_000)),
        (length(0..=10_000), length(0..=10_000)),
        (1..=MAX_GRID, 1..=MAX_GRID),
        (length(0..=20_000), length(0..=20_000)),
    )
        .prop_map(
            |(
                (page_width, page_height),
                (label_width, label_height),
                (top_margin, left_margin),
                (top_padding, left_padding),
                (columns, rows),
                (column_gap, row_gap),
            )| SheetDraft {
                page_width,
                page_height,
                label_width,
                label_height,
                top_margin,
                left_margin,
                top_padding,
                left_padding,
                columns,
                rows,
                column_gap,
                row_gap,
            },
        )
}

proptest! {
    /// Item 12: every label of an accepted sheet starts on the page, and no two overlap.
    #[test]
    fn accepted_labels_start_on_the_page_and_never_overlap(draft in draft()) {
        let Ok(sheet) = Sheet::new(draft) else { return Ok(()) };
        let boxes = sheet.label_boxes(&Adjustment::NONE);
        prop_assert_eq!(boxes.len(), usize::from(sheet.positions()));
        for (index, label) in boxes.iter().enumerate() {
            prop_assert_eq!(usize::from(label.position), index + 1);
            prop_assert!(label.x < draft.page_width && label.y < draft.page_height);
            prop_assert!(label.x >= Length::ZERO && label.y >= Length::ZERO);
        }
        for pair in boxes.windows(2) {
            let [before, after] = pair else { continue };
            if before.row == after.row {
                let end = before.x.checked_add(before.width).unwrap();
                prop_assert!(end <= after.x);
            } else {
                let end = before.y.checked_add(before.height).unwrap();
                prop_assert!(end <= after.y);
            }
        }
    }

    /// Item 11: position n is in row ⌈n / columns⌉, and the boxes cover every row and column.
    #[test]
    fn positions_map_to_rows_and_columns(draft in draft()) {
        let Ok(sheet) = Sheet::new(draft) else { return Ok(()) };
        for label in sheet.label_boxes(&Adjustment::NONE) {
            let columns = u16::from(draft.columns);
            prop_assert_eq!(u16::from(label.row), label.position.div_ceil(columns));
            prop_assert_eq!(
                u16::from(label.column),
                label.position - (u16::from(label.row) - 1) * columns
            );
        }
    }

    /// Item 15: an offset moves every box by itself; creep moves box n by one creep per
    /// column or row before it.
    #[test]
    fn adjustments_move_boxes_as_koha_does(
        draft in draft(),
        offset in -50_000_i64..=50_000,
        creep in -50_000_i64..=50_000,
    ) {
        let Ok(sheet) = Sheet::new(draft) else { return Ok(()) };
        let offset = Length::from_micrometres(offset);
        let creep = Length::from_micrometres(creep);
        let adjustment = Adjustment::new(offset, offset, creep, creep).unwrap();
        for (plain, moved) in sheet
            .label_boxes(&Adjustment::NONE)
            .into_iter()
            .zip(sheet.label_boxes(&adjustment))
        {
            let before = i64::from(plain.column) - 1;
            prop_assert_eq!(
                moved.x.micrometres(),
                plain.x.micrometres() + offset.micrometres() + before * creep.micrometres()
            );
            let above = i64::from(plain.row) - 1;
            prop_assert_eq!(
                moved.y.micrometres(),
                plain.y.micrometres() + offset.micrometres() + above * creep.micrometres()
            );
            prop_assert_eq!(moved.width.micrometres(), plain.width.micrometres() + creep.micrometres());
        }
    }
}

proptest! {
    /// Patron cards, item 41: without an adjustment a back and its front share their row
    /// and size, and their left edges are as far from the page's two sides.
    #[test]
    fn a_back_mirrors_its_front_across_the_page(draft in draft()) {
        let Ok(sheet) = Sheet::new(draft) else { return Ok(()) };
        for position in 1..=sheet.positions() {
            let front = sheet.label_box(&Adjustment::NONE, position).unwrap();
            let back = sheet.reflected_box(&Adjustment::NONE, position).unwrap();
            prop_assert_eq!((back.position, back.row), (front.position, front.row));
            prop_assert_eq!(back.column, draft.columns + 1 - front.column);
            prop_assert_eq!((back.y, back.width, back.height), (front.y, front.width, front.height));
            prop_assert_eq!(
                front.x.micrometres() + front.width.micrometres() + back.x.micrometres(),
                draft.page_width.micrometres()
            );
        }
    }
}
