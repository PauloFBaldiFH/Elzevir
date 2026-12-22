// SPDX-License-Identifier: GPL-3.0-or-later
//! The filled fields of a Work or Instance block in the overview
//! (docs/specs/catalog/listing.md, items 45a to 45e).

use askama::Template;

use crate::FieldValue;

/// The read-only fields of one block, in the order a cataloger reads the record.
#[derive(Template)]
#[template(path = "staff_card_summary.html")]
pub struct CardSummary {
    /// The filled fields, in order.
    pub rows: Vec<SummaryRow>,
    /// The drawn [`crate::LinkLines`] of the block, after its fields
    /// (docs/specs/catalog/linking-entries.md, item 19).
    pub links: String,
}

/// One filled field of a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryRow {
    /// Its label, already in the interface language.
    pub label: String,
    /// Its values, in order.
    pub values: Vec<FieldValue>,
    /// How it is laid out.
    pub shape: SummaryShape,
}

/// How a field takes its place in the block (item 45d).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryShape {
    /// A short field, two to a line.
    Pair,
    /// A field on its own line, values joined.
    Wide,
    /// A field on its own line, each value a chip.
    Chips,
    /// A long text on its own line, clamped.
    Text,
}

impl SummaryRow {
    /// The CSS class of its shape.
    #[must_use]
    pub const fn shape_class(&self) -> &'static str {
        match self.shape {
            SummaryShape::Pair => "summary-pair",
            SummaryShape::Wide => "summary-wide",
            SummaryShape::Chips => "summary-chips",
            SummaryShape::Text => "summary-text",
        }
    }

    /// Whether each value is its own chip.
    #[must_use]
    pub const fn chips(&self) -> bool {
        matches!(self.shape, SummaryShape::Chips)
    }

    /// The values as one line, each with its qualifier in parentheses, joined with " · ".
    #[must_use]
    pub fn joined(&self) -> String {
        self.values
            .iter()
            .map(|value| match &value.qualifier {
                Some(qualifier) => format!("{} ({qualifier})", value.text),
                None => value.text.clone(),
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
}
