// SPDX-License-Identifier: GPL-3.0-or-later
//! Printing labels (docs/specs/catalog/labels.md, items 61 and 62): which designs, sheets
//! and printer adjustments the print form offers and chooses first, and the print report
//! of a plan.
//!
//! These are pure functions over rows already read, so the web layer only draws what they
//! decide.

mod csv;
pub mod range;
#[cfg(test)]
mod tests;

pub use csv::{csv, csv_row, prints_barcode};

use elzevir_domain::label_design::{Arrangement, LabelValues, Part, Plan, PlanWarning};
use elzevir_domain::print_sheet::SheetKind;
use elzevir_domain::symbology::SymbolRefusal;

use crate::print_settings::{
    AdjustmentId, DesignId, RowState, SheetId, StoredAdjustment, StoredDesign, StoredSheet,
};

/// The library's printing defaults (item 65): the design and labels sheet the quick prints
/// use and the print form chooses first. Either may be unset when its row was deleted
/// before the defaults guarded it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrintDefaults {
    /// The default label design.
    pub design: Option<DesignId>,
    /// The default labels sheet.
    pub sheet: Option<SheetId>,
}

/// The printer adjustment a print form asks for (item 61, case 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdjustmentChoice {
    /// The sheet's default adjustment, or none when it has none: the form as first drawn.
    SheetDefault,
    /// No adjustment.
    None,
    /// This adjustment.
    Chosen(AdjustmentId),
}

/// What a print form asked for; `None` asks for the first offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrintAsked {
    /// The design.
    pub design: Option<DesignId>,
    /// The sheet.
    pub sheet: Option<SheetId>,
    /// The printer adjustment.
    pub adjustment: AdjustmentChoice,
}

impl Default for PrintAsked {
    fn default() -> Self {
        Self {
            design: None,
            sheet: None,
            adjustment: AdjustmentChoice::SheetDefault,
        }
    }
}

/// What the print form offers, in order, and what it has chosen (item 61). A retired row
/// that was asked for stays offered, so a choice already made keeps working (item 18).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrintOffers {
    /// Designs: the default first, then the rest as read.
    pub designs: Vec<StoredDesign>,
    /// Labels sheets: the design's preferred sheet first, else the default sheet.
    pub sheets: Vec<StoredSheet>,
    /// Printer adjustments: the sheet's default first.
    pub adjustments: Vec<StoredAdjustment>,
    /// The chosen design, if any design is offered.
    pub design: Option<DesignId>,
    /// The chosen sheet, if any sheet is offered.
    pub sheet: Option<SheetId>,
    /// The chosen adjustment; `None` prints without one.
    pub adjustment: Option<AdjustmentId>,
}

/// Moves the row `first` names, if any, to the front of `rows`.
pub(crate) fn first_of<T>(rows: &mut [T], first: Option<i64>, id: impl Fn(&T) -> i64) {
    let at = first.and_then(|wanted| rows.iter().position(|row| id(row) == wanted));
    if let Some(head) = at.and_then(|at| rows.get_mut(..=at)) {
        head.rotate_right(1);
    }
}

/// The offers and choices of a print form, from every stored row (item 61): in-use rows
/// only (labels sheets only), plus a retired row that was asked for; each list's first
/// row is its preferred one, and a choice that is not offered falls back to the first.
#[must_use]
pub fn print_offers(
    designs: Vec<StoredDesign>,
    sheets: Vec<StoredSheet>,
    adjustments: Vec<StoredAdjustment>,
    defaults: PrintDefaults,
    asked: PrintAsked,
) -> PrintOffers {
    let mut designs: Vec<StoredDesign> = designs
        .into_iter()
        .filter(|row| row.state == RowState::InUse || Some(row.id) == asked.design)
        .collect();
    first_of(&mut designs, defaults.design.map(|id| id.0), |row| row.id.0);
    let design = asked
        .design
        .filter(|id| designs.iter().any(|row| row.id == *id))
        .or_else(|| designs.first().map(|row| row.id));
    let preferred = designs
        .iter()
        .find(|row| Some(row.id) == design)
        .and_then(|row| row.fields.sheet);
    let mut sheets: Vec<StoredSheet> = sheets
        .into_iter()
        .filter(|row| row.kind == SheetKind::Labels)
        .filter(|row| row.state == RowState::InUse || Some(row.id) == asked.sheet)
        .collect();
    let lead = preferred
        .filter(|id| sheets.iter().any(|row| row.id == *id))
        .or(defaults.sheet);
    first_of(&mut sheets, lead.map(|id| id.0), |row| row.id.0);
    let sheet = asked
        .sheet
        .filter(|id| sheets.iter().any(|row| row.id == *id))
        .or_else(|| sheets.first().map(|row| row.id));
    let sheet_default = sheets
        .iter()
        .find(|row| Some(row.id) == sheet)
        .and_then(|row| row.fields.adjustment);
    let chosen = match asked.adjustment {
        AdjustmentChoice::Chosen(id) => Some(id),
        AdjustmentChoice::SheetDefault | AdjustmentChoice::None => None,
    };
    let mut adjustments: Vec<StoredAdjustment> = adjustments
        .into_iter()
        .filter(|row| row.state == RowState::InUse || Some(row.id) == chosen)
        .collect();
    first_of(&mut adjustments, sheet_default.map(|id| id.0), |row| {
        row.id.0
    });
    let wanted = match asked.adjustment {
        AdjustmentChoice::SheetDefault => sheet_default,
        AdjustmentChoice::None => None,
        AdjustmentChoice::Chosen(id) => Some(id),
    };
    let adjustment = wanted.filter(|id| adjustments.iter().any(|row| row.id == *id));
    PrintOffers {
        designs,
        sheets,
        adjustments,
        design,
        sheet,
        adjustment,
    }
}

/// Where a label falls: its page and its position on the page, both from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    /// The page, from 1.
    pub page: usize,
    /// The position on the page, from 1, in reading order.
    pub position: usize,
}

/// A label whose barcode cannot be printed (item 62).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarcodeProblem {
    /// Where the label is.
    pub spot: Spot,
    /// The barcode as stored; `None` for an Item without one.
    pub barcode: Option<String>,
    /// Why it cannot be printed.
    pub refusal: SymbolRefusal,
}

/// The print report (item 62): what cannot print as the design asks, label by label, and
/// the plan's sheet-wide warnings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrintReport {
    /// How many labels the print takes (two per Item for an alternating design).
    pub labels: usize,
    /// How many pages it takes.
    pub pages: usize,
    /// Every Item without a barcode under a design that prints one.
    pub without_barcode: Vec<Spot>,
    /// Every other barcode that cannot be printed.
    pub barcodes: Vec<BarcodeProblem>,
    /// Every label whose text passes the bottom of its text area.
    pub cut: Vec<Spot>,
    /// The sheet-wide warnings, each once.
    pub sheet_wide: Vec<PlanWarning>,
}

impl PrintReport {
    /// The report of `plan`, made from `values` with an `arrangement` design from
    /// position `start` of a sheet with `positions` labels a page.
    #[must_use]
    pub fn of(
        plan: &Plan,
        values: &[LabelValues],
        arrangement: Arrangement,
        start: u16,
        positions: u16,
    ) -> Self {
        // An alternating design takes two positions per Item, text first (item 32).
        let per_item = if arrangement == Arrangement::Alternating {
            2
        } else {
            1
        };
        let per_page = usize::from(positions.max(1));
        let spot = |index: usize, offset: usize| {
            let slot = usize::from(start.max(1) - 1) + index * per_item + offset;
            Spot {
                page: slot / per_page + 1,
                position: slot % per_page + 1,
            }
        };
        let mut report = Self {
            labels: plan.labels.len(),
            pages: plan.pages,
            ..Self::default()
        };
        for warning in &plan.warnings {
            match *warning {
                PlanWarning::Barcode { label, refusal } => {
                    let barcode = values
                        .get(label)
                        .and_then(|each| each.value(&Part::Barcode));
                    let at = spot(label, per_item - 1);
                    match barcode {
                        Some(barcode) if !barcode.trim().is_empty() => {
                            report.barcodes.push(BarcodeProblem {
                                spot: at,
                                barcode: Some(barcode),
                                refusal,
                            });
                        }
                        _ => report.without_barcode.push(at),
                    }
                }
                PlanWarning::Cut { label } => report.cut.push(spot(label, 0)),
                PlanWarning::BarcodeTooTall | PlanWarning::NarrowBars => {
                    report.sheet_wide.push(*warning);
                }
            }
        }
        report
    }

    /// How many things the report lists, for the PDF response's header (item 62).
    #[must_use]
    pub fn count(&self) -> usize {
        self.without_barcode.len() + self.barcodes.len() + self.cut.len() + self.sheet_wide.len()
    }
}
