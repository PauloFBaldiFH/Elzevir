// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff worklist of purchase suggestions: what it reads and what selected rows take
//! (docs/specs/acquisitions/suggestions.md, items 15 to 17, 19 and 20).

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::suggestion::SuggestionStatus;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::purchase_suggestions::{
    MAX_NOTE_CHARS, MAX_REASON_CHARS, SuggestionField, SuggestionId, SuggestionRefusal,
};
use crate::staff::StaffId;
use crate::suggestion_cost::FundChoice;

/// The most rows one change takes, so one request cannot hold the writer for long.
pub const MAX_SELECTED: usize = 500;

/// What selected rows take on the worklist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StaffChange {
    /// A new status that staff may set, with the staff reason and note (item 17).
    Status {
        /// The new status.
        status: SuggestionStatus,
        /// The staff reason as text, from the list or typed; kept when `None`.
        reason: Option<String>,
        /// The staff note; kept when `None`.
        note: Option<String>,
    },
    /// Archived (`true`) or brought back (item 20).
    Archive(bool),
    /// Deleted for good (item 20).
    Delete,
    /// Given a manager, or none (item 19).
    Manager(Option<StaffId>),
}

impl StaffChange {
    /// The audit kind of the change (item 3).
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Status { .. } => "suggestions.set_status",
            Self::Archive(_) => "suggestions.archive",
            Self::Delete => "suggestions.delete",
            Self::Manager(_) => "suggestions.set_manager",
        }
    }
}

/// Selected rows and what they take, as the writer receives them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionBatch {
    /// The suggestions, without repeats.
    pub ids: Vec<SuggestionId>,
    /// What they take.
    pub change: StaffChange,
    /// Now in the library time zone: its day is the one a status change records, and the
    /// moment the reader's notice is queued (item 24).
    pub at: Zoned,
}

/// Trims an optional text and refuses one longer than `max` characters.
fn trimmed(text: Option<String>, max: usize) -> Result<Option<String>, ()> {
    let Some(text) = text else {
        return Ok(None);
    };
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if text.chars().count() > max {
        return Err(());
    }
    Ok(Some(text.to_owned()))
}

impl SuggestionBatch {
    /// The batch when it may go to the writer: at least one row and at most
    /// [`MAX_SELECTED`], without repeats, a status staff may set, and a reason and note
    /// within their lengths.
    ///
    /// # Errors
    /// The refusal of the first rule broken.
    pub fn checked(
        mut ids: Vec<SuggestionId>,
        change: StaffChange,
        at: Zoned,
    ) -> Result<Self, SuggestionRefusal> {
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return Err(SuggestionRefusal::NothingSelected);
        }
        if ids.len() > MAX_SELECTED {
            return Err(SuggestionRefusal::TooManySelected);
        }
        let change = match change {
            StaffChange::Status {
                status,
                reason,
                note,
            } => {
                if !status.set_by_staff() {
                    return Err(SuggestionRefusal::NotSetByStaff);
                }
                StaffChange::Status {
                    status,
                    reason: trimmed(reason, MAX_REASON_CHARS)
                        .map_err(|()| SuggestionRefusal::BadReasonName)?,
                    note: trimmed(note, MAX_NOTE_CHARS)
                        .map_err(|()| SuggestionRefusal::BadField(SuggestionField::Note))?,
                }
            }
            other => other,
        };
        Ok(Self { ids, change, at })
    }
}

/// Which rows the worklist shows (items 16 and 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorklistQuery {
    /// The tab.
    pub status: SuggestionStatus,
    /// Only this branch's suggestions.
    pub branch: Option<BranchId>,
    /// Whether archived suggestions show too.
    pub archived: bool,
    /// Only the suggestions a search found, on every tab and in every count.
    pub search: Option<WorklistSearch>,
    /// Only the suggestions with this fund, or with none (budgets.md, item 21).
    pub fund: FundFilter,
    /// The account that asks: the card number of a patron it does not see finds nothing.
    /// None for the code itself.
    pub asked_by: Option<StaffId>,
}

/// The worklist's fund filter (budgets.md, item 21).
///
/// Koha: `suggestion/suggestion.pl`, `budgetid` with `__ANY__` (no filter) and `__NONE__`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FundFilter {
    /// Every suggestion, with a fund or without.
    #[default]
    Any,
    /// Only suggestions without a fund.
    Without,
    /// Only suggestions with this fund.
    Fund(FundId),
}

/// What the worklist's search box found (item 25): the suggestions the acquisitions
/// index matched, and the text again as a card number, so the store adds that reader's
/// suggestions without any patron data in the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorklistSearch {
    /// The suggestions the index found by words or ISBN.
    pub found: Vec<SuggestionId>,
    /// The typed text, trimmed, compared whole with card numbers.
    pub card: String,
}

/// One row of the worklist (item 16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorklistRow {
    /// Which suggestion.
    pub id: SuggestionId,
    /// The title.
    pub title: String,
    /// The author, if typed.
    pub author: Option<String>,
    /// The ISBN, if typed.
    pub isbn: Option<String>,
    /// The format, by the official content kind's name.
    pub format: Option<String>,
    /// The patron who suggested it, if any.
    pub patron: Option<WorklistPatron>,
    /// The branch's name, if any.
    pub branch: Option<String>,
    /// The day it was made.
    pub suggested_on: Date,
    /// The manager's login, if any.
    pub manager: Option<String>,
    /// The staff reason, as it was when chosen.
    pub staff_reason: Option<String>,
    /// Whether staff archived it.
    pub archived: bool,
    /// The fund's code and name, if it has one (budgets.md, item 21).
    pub fund: Option<WorklistFund>,
    /// The total in the library's currency, if it has a price.
    pub total: Option<Amount>,
}

/// The fund of a worklist row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorklistFund {
    /// Its code.
    pub code: String,
    /// Its name.
    pub name: String,
}

/// The patron of a worklist row, for the staff only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorklistPatron {
    /// The patron.
    pub id: PatronId,
    /// The surname.
    pub surname: String,
    /// The first name, when the record has one.
    pub first_name: Option<String>,
    /// The card number.
    pub card: String,
}

/// The worklist: how many suggestions each tab has and the rows of the one shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worklist {
    /// Each status with its count, in [`SuggestionStatus::ALL`] order.
    pub counts: Vec<(SuggestionStatus, u32)>,
    /// The rows of the tab, newest first.
    pub rows: Vec<WorklistRow>,
    /// The funds suggestions name, and the one filtered by, for the fund filter
    /// (budgets.md, item 21).
    pub funds: Vec<FundChoice>,
    /// The library's active currency, the one totals are in; `None` without currencies.
    pub currency: Option<CurrencyCode>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn ids(values: &[i64]) -> Vec<SuggestionId> {
        values.iter().copied().map(SuggestionId).collect()
    }

    #[test]
    fn a_batch_needs_rows_and_a_status_staff_may_set() {
        let today = date(2026, 12, 6)
            .at(10, 0, 0, 0)
            .to_zoned(jiff::tz::TimeZone::UTC)
            .unwrap();
        assert_eq!(
            SuggestionBatch::checked(Vec::new(), StaffChange::Delete, today.clone()),
            Err(SuggestionRefusal::NothingSelected)
        );
        let many = (1..=501).collect::<Vec<_>>();
        assert_eq!(
            SuggestionBatch::checked(ids(&many), StaffChange::Delete, today.clone()),
            Err(SuggestionRefusal::TooManySelected)
        );
        for status in [SuggestionStatus::Ordered, SuggestionStatus::Available] {
            let change = StaffChange::Status {
                status,
                reason: None,
                note: None,
            };
            assert_eq!(
                SuggestionBatch::checked(ids(&[1]), change, today.clone()),
                Err(SuggestionRefusal::NotSetByStaff)
            );
        }
        let batch =
            SuggestionBatch::checked(ids(&[3, 1, 3]), StaffChange::Archive(true), today.clone())
                .unwrap();
        assert_eq!(batch.ids, ids(&[1, 3]));
    }

    #[test]
    fn the_reason_and_note_are_trimmed_and_bounded() {
        let today = date(2026, 12, 6)
            .at(10, 0, 0, 0)
            .to_zoned(jiff::tz::TimeZone::UTC)
            .unwrap();
        let change = |reason: &str, note: &str| StaffChange::Status {
            status: SuggestionStatus::Rejected,
            reason: Some(reason.to_owned()),
            note: Some(note.to_owned()),
        };
        let batch =
            SuggestionBatch::checked(ids(&[1]), change("  Out of print ", " "), today.clone())
                .unwrap();
        assert_eq!(
            batch.change,
            StaffChange::Status {
                status: SuggestionStatus::Rejected,
                reason: Some("Out of print".to_owned()),
                note: None,
            }
        );
        assert_eq!(
            SuggestionBatch::checked(ids(&[1]), change(&"x".repeat(101), ""), today.clone()),
            Err(SuggestionRefusal::BadReasonName)
        );
        assert_eq!(
            SuggestionBatch::checked(ids(&[1]), change("", &"x".repeat(2_001)), today.clone()),
            Err(SuggestionRefusal::BadField(SuggestionField::Note))
        );
    }
}
