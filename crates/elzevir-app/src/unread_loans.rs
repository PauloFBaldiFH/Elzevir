// SPDX-License-Identifier: GPL-3.0-or-later
//! The loans whose stored due date cannot be read, and the new one the staff gives them
//! (docs/specs/operations/tasks.md, item 19a).

use elzevir_domain::catalog::ItemId;
use jiff::civil::Date;
use jiff::{ToSpan as _, Zoned};
use serde::{Deserialize, Serialize};

use crate::circulation_rules::CirculationDeskError;
use crate::staff::StaffId;

/// Most loans the page shows at once.
pub const MOST_SHOWN: usize = 100;

/// An open loan with a due date nobody can read. It never has the patron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadLoan {
    /// The Item that is out.
    pub item: ItemId,
    /// The title of its Instance.
    pub title: String,
    /// Its barcode, when it has one.
    pub barcode: Option<String>,
    /// The day it was lent, when that can be read.
    pub lent: Option<Date>,
}

/// The loans of item 19a.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnreadLoans {
    /// How many there are.
    pub total: usize,
    /// The first [`MOST_SHOWN`] of them, the oldest loan first.
    pub first: Vec<UnreadLoan>,
}

/// Gives the open loan of `item` a new due date, when the one it has cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GiveDueDate {
    /// The Item that is out.
    pub item: ItemId,
    /// The day it is due, at 23:59.
    pub day: Date,
    /// The staff saw that the day is in doubt and wants it.
    pub sure: bool,
    /// When it was asked, in the library's time zone.
    pub at: Zoned,
}

/// Why no due date was given.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GiveDueDateRefusal {
    /// The loan has a due date that can be read, or is over.
    #[error("no open loan of the Item has a due date that cannot be read")]
    NothingToMend,
    /// The day is before today: the loan is late at once.
    #[error("{0} is before today")]
    Past(Date),
    /// The day is more than a year from today.
    #[error("{0} is more than a year from today")]
    Far(Date),
    /// The day does not exist in the library's time zone.
    #[error("{0} cannot be a due date")]
    NoSuchDay(Date),
}

impl GiveDueDateRefusal {
    /// The Fluent message of this refusal.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::NothingToMend => "unread-loans-error-nothing",
            Self::Past(_) => "unread-loans-error-past",
            Self::Far(_) => "unread-loans-error-far",
            Self::NoSuchDay(_) => "unread-loans-error-day",
        }
    }

    /// The day in doubt, which the same request with `sure` accepts.
    #[must_use]
    pub const fn in_doubt(&self) -> Option<Date> {
        match self {
            Self::Past(day) | Self::Far(day) => Some(*day),
            Self::NothingToMend | Self::NoSuchDay(_) => None,
        }
    }
}

impl GiveDueDate {
    /// The moment the loan is due.
    ///
    /// # Errors
    ///
    /// [`GiveDueDateRefusal::Past`] and [`GiveDueDateRefusal::Far`] for a day in doubt nobody
    /// confirmed, and [`GiveDueDateRefusal::NoSuchDay`].
    pub fn due(&self) -> Result<Zoned, GiveDueDateRefusal> {
        let today = self.at.date();
        if !self.sure {
            if self.day < today {
                return Err(GiveDueDateRefusal::Past(self.day));
            }
            if today
                .checked_add(1.year())
                .is_ok_and(|year| self.day > year)
            {
                return Err(GiveDueDateRefusal::Far(self.day));
            }
        }
        elzevir_domain::circulation::chosen_due(self.day, &self.at)
            .map_err(|_| GiveDueDateRefusal::NoSuchDay(self.day))
    }
}

/// Finds those loans and gives them a due date.
pub trait UnreadLoanDesk: Send + Sync {
    /// The open loans whose due date cannot be read.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn unread_loans(&self) -> Result<UnreadLoans, CirculationDeskError>;

    /// Runs `circ.give_due_date` as `actor` and gives back when the loan is now due.
    ///
    /// # Errors
    ///
    /// The refusal, or when storage fails.
    fn give_due_date(
        &self,
        actor: StaffId,
        asked: GiveDueDate,
    ) -> Result<Zoned, CirculationDeskError>;
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn asked(day: Date, sure: bool) -> Result<Zoned, GiveDueDateRefusal> {
        GiveDueDate {
            item: ItemId(1),
            day,
            sure,
            at: "2027-01-02T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        }
        .due()
    }

    #[test]
    fn a_day_is_due_at_its_last_minute() {
        for day in [date(2027, 1, 2), date(2027, 1, 20), date(2028, 1, 2)] {
            let due = asked(day, false).unwrap();
            assert_eq!(due.datetime(), day.at(23, 59, 0, 0));
        }
    }

    #[test]
    fn a_day_in_doubt_is_asked_about_first() {
        for (day, refusal) in [
            (
                date(2027, 1, 1),
                GiveDueDateRefusal::Past as fn(Date) -> GiveDueDateRefusal,
            ),
            (date(2028, 1, 3), GiveDueDateRefusal::Far),
        ] {
            let told = asked(day, false).unwrap_err();
            assert_eq!(told, refusal(day));
            assert_eq!(told.in_doubt(), Some(day));
            assert_eq!(asked(day, true).unwrap().date(), day);
        }
    }
}
