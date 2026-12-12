// SPDX-License-Identifier: GPL-3.0-or-later
//! Sheets of labels or cards, printer adjustments and where each label lands
//! (docs/specs/catalog/labels.md, section 2).

use crate::length::Length;

/// The most columns or rows of a sheet (item 10).
pub const MAX_GRID: u8 = 99;

/// The longest page, label, margin, padding or gap: one metre (item 12).
pub const MAX_LENGTH: Length = Length::from_micrometres(1_000_000);

/// The most an offset or creep moves labels either way: 50 mm (item 15).
pub const MAX_ADJUSTMENT: Length = Length::from_micrometres(50_000);

/// What a sheet carries (item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum SheetKind {
    /// Labels for Items.
    Labels,
    /// Patron cards.
    Cards,
}

/// Across or down the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Axis {
    /// Across: widths, the left margin, columns.
    Across,
    /// Down: heights, the top margin, rows.
    Down,
}

/// One length of a sheet's geometry, to name it in a refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum SheetLength {
    /// The page's width.
    PageWidth,
    /// The page's height.
    PageHeight,
    /// A label's width.
    LabelWidth,
    /// A label's height.
    LabelHeight,
    /// From the page's top edge to the first row.
    TopMargin,
    /// From the page's left edge to the first column.
    LeftMargin,
    /// From a label's top edge to its content.
    TopPadding,
    /// From a label's left edge to its content.
    LeftPadding,
    /// Between two labels side by side.
    ColumnGap,
    /// Between two labels one above the other.
    RowGap,
}

/// The geometry a form proposes for a sheet, before it is checked (item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SheetDraft {
    /// The page's width.
    pub page_width: Length,
    /// The page's height.
    pub page_height: Length,
    /// A label's width.
    pub label_width: Length,
    /// A label's height.
    pub label_height: Length,
    /// From the page's top edge to the first row.
    pub top_margin: Length,
    /// From the page's left edge to the first column.
    pub left_margin: Length,
    /// From a label's top edge to its content.
    pub top_padding: Length,
    /// From a label's left edge to its content.
    pub left_padding: Length,
    /// Columns of labels.
    pub columns: u8,
    /// Rows of labels.
    pub rows: u8,
    /// Between two labels side by side.
    pub column_gap: Length,
    /// Between two labels one above the other.
    pub row_gap: Length,
}

/// Why a sheet's geometry is refused (item 12, cases 2 to 6). A draft may have several.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SheetRefusal {
    /// A page or label width or height is zero.
    #[error("{0:?} must be more than zero")]
    Zero(SheetLength),
    /// A length is above [`MAX_LENGTH`].
    #[error("{0:?} is longer than one metre")]
    TooLong(SheetLength),
    /// A margin, padding or gap is negative, or a size is.
    #[error("{0:?} must not be negative")]
    Negative(SheetLength),
    /// Columns (across) or rows (down) are outside 1 to [`MAX_GRID`].
    #[error("the count of {0:?} labels must be 1 to {MAX_GRID}")]
    BadCount(Axis),
    /// The last column (across) or row (down) would start at or past the page's edge, which
    /// it passes by `overflow`.
    #[error("the last labels {axis:?} start off the page, {overflow:?} past its edge")]
    StartsOffPage {
        /// Which way.
        axis: Axis,
        /// From the page's edge to where the last labels start.
        overflow: Length,
    },
    /// The padding is not less than the label's width (across) or height (down).
    #[error("the {0:?} padding must be less than the label")]
    PaddingTooLarge(Axis),
}

/// A sheet whose geometry was checked: every label lies on the page (item 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Sheet(SheetDraft);

impl Sheet {
    /// The sheet of `draft`, or every reason it is refused.
    ///
    /// # Errors
    ///
    /// Each [`SheetRefusal`] of the draft, in the order of [`SheetLength`] and then the grid.
    pub fn new(draft: SheetDraft) -> Result<Self, Vec<SheetRefusal>> {
        let mut refusals = Vec::new();
        for (which, length, size) in lengths(&draft) {
            if length < Length::ZERO {
                refusals.push(SheetRefusal::Negative(which));
            } else if size && length == Length::ZERO {
                refusals.push(SheetRefusal::Zero(which));
            } else if length > MAX_LENGTH {
                refusals.push(SheetRefusal::TooLong(which));
            }
        }
        for (axis, count) in [(Axis::Across, draft.columns), (Axis::Down, draft.rows)] {
            if !(1..=MAX_GRID).contains(&count) {
                refusals.push(SheetRefusal::BadCount(axis));
            }
        }
        if refusals.is_empty() {
            for axis in [Axis::Across, Axis::Down] {
                let (start, _) = extent(&draft, axis);
                if start >= Length::ZERO {
                    refusals.push(SheetRefusal::StartsOffPage {
                        axis,
                        overflow: start,
                    });
                }
            }
            if draft.left_padding >= draft.label_width {
                refusals.push(SheetRefusal::PaddingTooLarge(Axis::Across));
            }
            if draft.top_padding >= draft.label_height {
                refusals.push(SheetRefusal::PaddingTooLarge(Axis::Down));
            }
        }
        if refusals.is_empty() {
            Ok(Self(draft))
        } else {
            Err(refusals)
        }
    }

    /// The checked geometry.
    #[must_use]
    pub const fn geometry(&self) -> &SheetDraft {
        &self.0
    }

    /// How far the grid passes the page's edge `axis`-wise, if it does: accepted, and shown as
    /// a warning, since a label's content may still lie on the page (item 12, case 5).
    #[must_use]
    pub fn overflow(&self, axis: Axis) -> Option<Length> {
        let (_, end) = extent(&self.0, axis);
        (end > Length::ZERO).then_some(end)
    }

    /// How many labels one page holds.
    #[must_use]
    pub fn positions(&self) -> u16 {
        u16::from(self.0.columns) * u16::from(self.0.rows)
    }

    /// The box of position `position` on the page, after `adjustment` (items 11 and 15);
    /// `None` when the page has no such position.
    ///
    /// Koha: `C4::Creators::Template::get_label_position`, with `_apply_profile`, measured from
    /// the top of the page instead of PDF's bottom.
    #[must_use]
    pub fn label_box(&self, adjustment: &Adjustment, position: u16) -> Option<LabelBox> {
        let sheet = &self.0;
        let columns = u16::from(sheet.columns);
        if position == 0 || position > self.positions() {
            return None;
        }
        let row = (position - 1) / columns + 1;
        let column = position - (row - 1) * columns;
        let width = sheet.label_width.checked_add(adjustment.creep_across)?;
        let height = sheet.label_height.checked_add(adjustment.creep_down)?;
        let step = |start: Length, size: Length, gap: Length, index: u16| {
            size.checked_add(gap)?
                .checked_mul(i64::from(index - 1))?
                .checked_add(start)
        };
        let left = sheet.left_margin.checked_add(adjustment.offset_across)?;
        let top = sheet.top_margin.checked_add(adjustment.offset_down)?;
        Some(LabelBox {
            position,
            row: u8::try_from(row).ok()?,
            column: u8::try_from(column).ok()?,
            x: step(left, width, sheet.column_gap, column)?,
            y: step(top, height, sheet.row_gap, row)?,
            width,
            height,
        })
    }

    /// The box of position `position` on the back of the page, turned over on its long
    /// edge: the front's box reflected across the page's vertical centre line, then
    /// `adjustment`, which moves and grows the back's columns from its own left edge as it
    /// does the front's (docs/specs/circulation/patron-cards.md, item 41). `None` when the
    /// page has no such position. The box keeps the front's position and row, and its
    /// column is the one it stands in on the back, counted from the left.
    #[must_use]
    pub fn reflected_box(&self, adjustment: &Adjustment, position: u16) -> Option<LabelBox> {
        let plain = self.label_box(&Adjustment::NONE, position)?;
        let adjusted = self.label_box(adjustment, position)?;
        let sheet = &self.0;
        let column = sheet.columns.checked_add(1)?.checked_sub(plain.column)?;
        let left = sheet
            .page_width
            .micrometres()
            .checked_sub(plain.x.micrometres())?
            .checked_sub(sheet.label_width.micrometres())?;
        let creep = adjustment
            .creep_across
            .micrometres()
            .checked_mul(i64::from(column) - 1)?;
        let x = left
            .checked_add(adjustment.offset_across.micrometres())?
            .checked_add(creep)?;
        Some(LabelBox {
            column,
            x: Length::from_micrometres(x),
            ..adjusted
        })
    }

    /// Every box of the page in position order, after `adjustment`.
    #[must_use]
    pub fn label_boxes(&self, adjustment: &Adjustment) -> Vec<LabelBox> {
        (1..=self.positions())
            .filter_map(|position| self.label_box(adjustment, position))
            .collect()
    }
}

/// Each length of `draft`, and whether it is a size that must be more than zero.
fn lengths(draft: &SheetDraft) -> [(SheetLength, Length, bool); 10] {
    [
        (SheetLength::PageWidth, draft.page_width, true),
        (SheetLength::PageHeight, draft.page_height, true),
        (SheetLength::LabelWidth, draft.label_width, true),
        (SheetLength::LabelHeight, draft.label_height, true),
        (SheetLength::TopMargin, draft.top_margin, false),
        (SheetLength::LeftMargin, draft.left_margin, false),
        (SheetLength::TopPadding, draft.top_padding, false),
        (SheetLength::LeftPadding, draft.left_padding, false),
        (SheetLength::ColumnGap, draft.column_gap, false),
        (SheetLength::RowGap, draft.row_gap, false),
    ]
}

/// Where the last column (across) or row (down) starts and where the grid ends, both
/// measured from the page's far edge: negative while on the page (item 12, case 5). Lengths
/// are at most a metre and counts at most 99, so the sums fit.
fn extent(draft: &SheetDraft, axis: Axis) -> (Length, Length) {
    let (page, margin, size, gap, count) = match axis {
        Axis::Across => (
            draft.page_width,
            draft.left_margin,
            draft.label_width,
            draft.column_gap,
            draft.columns,
        ),
        Axis::Down => (
            draft.page_height,
            draft.top_margin,
            draft.label_height,
            draft.row_gap,
            draft.rows,
        ),
    };
    let before_last = i64::from(count) - 1;
    let start = margin.micrometres() + before_last * (size.micrometres() + gap.micrometres());
    let end = start + size.micrometres();
    (
        Length::from_micrometres(start - page.micrometres()),
        Length::from_micrometres(end - page.micrometres()),
    )
}

/// Where one label lands on the page, from its top-left corner (item 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LabelBox {
    /// Its number in reading order, from 1.
    pub position: u16,
    /// Its row, from 1.
    pub row: u8,
    /// Its column, from 1.
    pub column: u8,
    /// From the page's left edge.
    pub x: Length,
    /// From the page's top edge.
    pub y: Length,
    /// Its width, creep included.
    pub width: Length,
    /// Its height, creep included.
    pub height: Length,
}

/// A printer's correction: offset moves the grid, creep grows each label (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Adjustment {
    offset_across: Length,
    offset_down: Length,
    creep_across: Length,
    creep_down: Length,
}

/// One of the four lengths of an [`Adjustment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum AdjustmentLength {
    /// Moves the grid right when positive.
    OffsetAcross,
    /// Moves the grid down when positive.
    OffsetDown,
    /// Widens each label when positive.
    CreepAcross,
    /// Heightens each label when positive.
    CreepDown,
}

/// A length of an adjustment beyond ±[`MAX_ADJUSTMENT`] (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} must be within 50 mm either way")]
pub struct AdjustmentRefusal(pub AdjustmentLength);

impl Adjustment {
    /// No correction: Koha's default profile (item 17).
    pub const NONE: Self = Self {
        offset_across: Length::ZERO,
        offset_down: Length::ZERO,
        creep_across: Length::ZERO,
        creep_down: Length::ZERO,
    };

    /// The adjustment of these offsets and creeps.
    ///
    /// # Errors
    ///
    /// An [`AdjustmentRefusal`] for each length beyond ±50 mm.
    pub fn new(
        offset_across: Length,
        offset_down: Length,
        creep_across: Length,
        creep_down: Length,
    ) -> Result<Self, Vec<AdjustmentRefusal>> {
        let refusals: Vec<AdjustmentRefusal> = [
            (AdjustmentLength::OffsetAcross, offset_across),
            (AdjustmentLength::OffsetDown, offset_down),
            (AdjustmentLength::CreepAcross, creep_across),
            (AdjustmentLength::CreepDown, creep_down),
        ]
        .into_iter()
        .filter(|(_, length)| length.micrometres().abs() > MAX_ADJUSTMENT.micrometres())
        .map(|(which, _)| AdjustmentRefusal(which))
        .collect();
        if refusals.is_empty() {
            Ok(Self {
                offset_across,
                offset_down,
                creep_across,
                creep_down,
            })
        } else {
            Err(refusals)
        }
    }

    /// One of the four lengths.
    #[must_use]
    pub const fn length(&self, which: AdjustmentLength) -> Length {
        match which {
            AdjustmentLength::OffsetAcross => self.offset_across,
            AdjustmentLength::OffsetDown => self.offset_down,
            AdjustmentLength::CreepAcross => self.creep_across,
            AdjustmentLength::CreepDown => self.creep_down,
        }
    }
}

#[cfg(test)]
mod tests;
