// SPDX-License-Identifier: GPL-3.0-or-later
//! What the resolved choices say about due dates ([`super`]; docs/specs/circulation/due-date.md).

use jiff::civil::Date;

use super::{CirculationPolicy, Resolved};
use crate::calendar::Calendar;
use crate::due_date::{ConsiderLibraryHours, DueDateContext, LibraryHours, LoanRule};

impl CirculationPolicy {
    /// How a loan by the hour meets the hours the library is closed (Koha:
    /// `ConsiderLibraryHoursInCirculation`, `close`; docs/specs/circulation/due-date.md, items
    /// 5 to 7a).
    #[must_use]
    pub const fn opening_hours(&self) -> Resolved<ConsiderLibraryHours> {
        self.opening_hours
    }

    /// What computing a due date reads besides the rule, the calendar and the patron.
    ///
    /// Koha: `ConsiderLibraryHoursInCirculation` and `ReturnBeforeExpiry` as resolved.
    #[must_use]
    pub const fn due_date<'a>(
        &self,
        rule: &'a LoanRule,
        (calendar, hours): (&'a Calendar, &'a LibraryHours),
        patron_expiry: Option<Date>,
    ) -> DueDateContext<'a> {
        DueDateContext {
            rule,
            calendar,
            hours,
            consider_hours: self.opening_hours.value,
            return_before_expiry: self.return_before_expiry.value,
            patron_expiry,
        }
    }
}
