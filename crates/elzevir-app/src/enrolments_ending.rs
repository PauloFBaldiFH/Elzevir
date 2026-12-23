// SPDX-License-Identifier: GPL-3.0-or-later
//! The work list of the enrolments about to end
//! (docs/specs/circulation/expiry-notices.md, items 17 to 22).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::civil::Date;

use crate::pending::PendingError;

/// Rows a page of the list shows.
pub const ENDING_PAGE: usize = 50;

/// Which patrons are on the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndingFilter {
    /// The first last day of an enrolment on the list: today.
    pub from: Date,
    /// The last one.
    pub to: Date,
    /// The patrons of a branch, or of every branch.
    pub branch: Option<BranchId>,
    /// The category registrations wait in, which has its own list.
    pub waiting: Option<PatronCategoryId>,
}

impl EndingFilter {
    /// The enrolments the screens warn about at `today`, when they start to `days` before
    /// the last day; `None` at zero, which never warns
    /// ([`elzevir_domain::patron::enrolment_ends_soon`]).
    #[must_use]
    pub fn warned(today: Date, days: u32) -> Option<Self> {
        (days > 0).then(|| Self {
            from: today,
            // A number past the calendar's end takes in every enrolment.
            to: today.saturating_add(jiff::SignedDuration::from_hours(24 * i64::from(days))),
            branch: None,
            waiting: None,
        })
    }
}

/// What the list is sorted by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EndingOrder {
    /// The first to end first, then by name.
    #[default]
    Day,
    /// By name, as the patron search.
    Name,
}

/// A patron whose enrolment is about to end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndingEnrolment {
    /// The patron.
    pub patron: PatronId,
    /// The surname.
    pub surname: String,
    /// The preferred name, or the first name.
    pub first_name: Option<String>,
    /// The card number.
    pub cardnumber: String,
    /// The name of the category.
    pub category: String,
    /// The last day of the enrolment.
    pub expires: Date,
}

/// A page of the list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndingPage {
    /// How many patrons the list has in all.
    pub total: u64,
    /// The page's rows, at most [`ENDING_PAGE`].
    pub rows: Vec<EndingEnrolment>,
}

/// Reads the list and its count.
pub trait EndingReader: Send + Sync {
    /// Page `page` (from 1) of the list. A page past the end has the total and no rows.
    ///
    /// # Errors
    /// [`PendingError`] when storage fails.
    fn enrolments_ending(
        &self,
        filter: EndingFilter,
        order: EndingOrder,
        page: usize,
    ) -> Result<EndingPage, PendingError>;

    /// The total [`Self::enrolments_ending`] gives, for the counts that open the list.
    ///
    /// # Errors
    /// [`PendingError`] when storage fails.
    fn enrolments_ending_count(&self, filter: EndingFilter) -> Result<u64, PendingError>;
}

#[cfg(test)]
mod tests {
    use elzevir_domain::patron::{enrolment_ends_soon, is_expired};
    use jiff::civil::{Date, date};

    use super::EndingFilter;

    /// The list holds the patrons whose record has the warning, and no other (item 17).
    #[test]
    fn the_list_has_the_days_the_record_warns_about() {
        let today = date(2028, 2, 10);
        for days in [0, 1, 29, 30, 365] {
            let filter = EndingFilter::warned(today, days);
            for ends in today
                .saturating_sub(jiff::Span::new().days(3))
                .series(jiff::Span::new().days(1))
                .take(400)
            {
                assert_eq!(
                    filter.is_some_and(|filter| (filter.from..=filter.to).contains(&ends)),
                    !is_expired(ends, today) && enrolment_ends_soon(ends, today, days),
                    "{ends} at {days}"
                );
            }
        }
        let every = EndingFilter::warned(today, u32::MAX).unwrap();
        assert_eq!(every.to, Date::MAX);
    }
}
