// SPDX-License-Identifier: GPL-3.0-or-later
//! The reminder of a hold waiting for pickup: which last days a run looks at
//! (docs/specs/circulation/hold-reminder.md).

use jiff::civil::Date;

use crate::expiry_notice::ends_to_tell;

/// The first and the last of the last days for pickup the run of `today` reminds of: `days`
/// from today, and the days before it that no run looked at since `last_run`, never one
/// before today, whose holds are to collect. `None` when the choice is zero, or the days go
/// past the last date.
///
/// Koha counts the days waiting instead: `misc/cronjobs/holds/holds_reminder.pl -days`.
#[must_use]
pub fn last_days_to_remind(today: Date, last_run: Option<Date>, days: u32) -> Option<(Date, Date)> {
    let (first, last) = ends_to_tell(today, last_run, days)?;
    Some((first.max(today), last))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn a_run_looks_at_the_day_of_the_choice_and_at_the_days_missed() {
        let today = date(2026, 12, 21);
        let days = |last_run| last_days_to_remind(today, last_run, 2);
        assert_eq!(days(None), Some((date(2026, 12, 23), date(2026, 12, 23))));
        assert_eq!(
            days(Some(date(2026, 12, 19))),
            Some((date(2026, 12, 22), date(2026, 12, 23)))
        );
        // Off for three days: yesterday's last day is past, and its hold is to collect.
        assert_eq!(
            days(Some(date(2026, 12, 17))),
            Some((today, date(2026, 12, 23)))
        );
    }

    #[test]
    fn zero_or_too_many_days_remind_nobody() {
        let today = date(2026, 12, 21);
        assert_eq!(last_days_to_remind(today, None, 0), None);
        assert_eq!(last_days_to_remind(today, None, u32::MAX), None);
    }
}
