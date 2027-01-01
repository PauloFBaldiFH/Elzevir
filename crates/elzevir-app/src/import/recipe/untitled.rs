// SPDX-License-Identifier: GPL-3.0-or-later
//! Rows without a usable title, which a recipe may leave out (spec
//! `import-recipe.md`, "Values for every copy and rows left out", point 3).
//! Nothing is left out unless the recipe says so, and each row is listed
//! with its reason.
use serde::{Deserialize, Serialize};

use super::rehearse::values;
use super::{Column, Decision, TITLE};
use crate::import::sheet::DescriptionMapping;

/// What the recipe does with the rows that have no usable title.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Untitled {
    /// Leave them out, counted and listed.
    LeaveOut,
}

/// Why a row has no usable title.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NoTitle {
    /// The cell is missing, or nothing is left of it after cleaning.
    Blank,
    /// The title cannot take what the cell holds.
    Refused,
}

/// A row left out because it has no usable title. No cell value.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct UntitledRow {
    /// Logical row, counting the header as 1.
    pub row: u64,
    /// Why.
    pub reason: NoTitle,
}

/// Rows of the subject without a usable title.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct UntitledCount {
    /// Rows whose title is missing.
    pub blank: u64,
    /// Rows whose title is refused.
    pub refused: u64,
    /// The first of both, counting the header as 1.
    pub first: u64,
}

impl UntitledCount {
    /// Adds one row to what was counted.
    pub(super) fn add(count: &mut Option<Self>, found: UntitledRow) {
        let count = count.get_or_insert(Self {
            blank: 0,
            refused: 0,
            first: found.row,
        });
        match found.reason {
            NoTitle::Blank => count.blank += 1,
            NoTitle::Refused => count.refused += 1,
        }
    }

    /// Every row counted.
    #[must_use]
    pub const fn rows(&self) -> u64 {
        self.blank.saturating_add(self.refused)
    }
}

/// Looks at the title of each row by itself.
pub(super) struct TitleCheck {
    /// Zero-based column of the title.
    index: usize,
    mapping: DescriptionMapping,
}

impl TitleCheck {
    /// The check of a recipe that maps the title; `None` for a draft.
    pub(super) fn of<'d>(decisions: impl IntoIterator<Item = &'d Decision>) -> Option<Self> {
        let title = decisions
            .into_iter()
            .find(|decision| decision.target == TITLE)?;
        Some(Self {
            index: title.position.checked_sub(1)?,
            mapping: DescriptionMapping::compile(&[TITLE.to_owned()])?,
        })
    }

    /// Why this row has no usable title; `None` for a row that has one and
    /// for a wholly blank row, which is counted as such.
    pub(super) fn missing(&self, columns: &[Column], cells: &[String]) -> Option<NoTitle> {
        let title = values(columns.get(self.index)?, cells.get(self.index)?);
        if !title.is_empty() {
            return (!self.mapping.accepts_values([title.as_slice()])).then_some(NoTitle::Refused);
        }
        columns
            .iter()
            .zip(cells)
            .any(|(column, cell)| !values(column, cell).is_empty())
            .then_some(NoTitle::Blank)
    }
}
