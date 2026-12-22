// SPDX-License-Identifier: GPL-3.0-or-later
//! The desk's work list of the loans overdue at a branch
//! (docs/specs/circulation/overdue-list.md). It names Items and never a patron.

use elzevir_domain::catalog::{BranchId, ItemId};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime};

use crate::pending::PendingError;

/// Rows a page of the list shows.
pub const ROWS_PER_PAGE: usize = 50;

/// What the list is sorted by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OverdueOrder {
    /// The first due first, so the latest loan of all comes first.
    #[default]
    Due,
    /// By title, then by due time.
    Title,
}

/// An overdue loan as the list shows it: the Item, never who has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverdueLoan {
    /// The Item lent.
    pub item: ItemId,
    /// Its barcode, if it has one.
    pub barcode: Option<String>,
    /// The title of its Instance.
    pub title: String,
    /// When the loan was due, as the library's clock said it.
    pub due: DateTime,
}

impl OverdueLoan {
    /// Whole calendar days from the due day to `today`: 0 for a loan of hours due earlier
    /// today.
    #[must_use]
    pub fn days_late(&self, today: Date) -> i64 {
        days_between(self.due.date(), today)
    }
}

/// Calendar days from `due` to `today`, 0 when `today` is not later.
#[must_use]
pub fn days_between(due: Date, today: Date) -> i64 {
    let days = today.duration_since(due).as_hours() / 24;
    days.max(0)
}

/// A page of the list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverduePage {
    /// How many loans are overdue at the branch: the number the staff home shows
    /// ([`crate::pending::PendingCounts::overdue`]), read with the rows.
    pub total: u64,
    /// The page's rows, at most [`ROWS_PER_PAGE`].
    pub rows: Vec<OverdueLoan>,
}

/// Reads the list.
pub trait OverdueReader: Send + Sync {
    /// Page `page` (from 1) of the loans overdue at `now` made at `branch`, or at every
    /// branch, lost Items left out. A page past the end has the total and no rows.
    ///
    /// # Errors
    /// [`PendingError`] when storage fails.
    fn overdue_loans(
        &self,
        now: Timestamp,
        branch: Option<BranchId>,
        order: OverdueOrder,
        page: usize,
    ) -> Result<OverduePage, PendingError>;
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::days_between;

    #[test]
    fn days_late_are_calendar_days_and_never_negative() {
        assert_eq!(days_between(date(2026, 3, 9), date(2026, 3, 10)), 1);
        assert_eq!(days_between(date(2026, 2, 28), date(2026, 3, 1)), 1);
        assert_eq!(days_between(date(2026, 3, 9), date(2026, 3, 9)), 0);
        assert_eq!(days_between(date(2026, 3, 9), date(2026, 3, 8)), 0);
    }
}
