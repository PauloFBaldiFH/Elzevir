// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice that a patron's enrolment is about to end: which days a run looks at and how
//! the notice goes (docs/specs/circulation/expiry-notices.md).

use jiff::civil::Date;
use jiff::{Span, ToSpan};

use crate::due_notice::Transports;
use crate::notice::Transport;

/// Most days without a run that the next one makes up for (item 5).
pub const MAX_MISSED_DAYS: i32 = 7;

/// The first and the last of the enrolment ends the run of `today` tells about: `days` from
/// today, and the days before it that no run looked at since `last_run`. `None` when the
/// choice is zero, or the days go past the last date.
///
/// Koha: `Koha::Patrons::search_upcoming_membership_expires`, whose `before` is the number
/// of missed days.
#[must_use]
pub fn ends_to_tell(today: Date, last_run: Option<Date>, days: u32) -> Option<(Date, Date)> {
    if days == 0 {
        return None;
    }
    let last = today
        .checked_add(Span::new().try_days(i64::from(days)).ok()?)
        .ok()?;
    let missed = last_run.map_or(0, |run| {
        (today - run)
            .get_days()
            .saturating_sub(1)
            .clamp(0, MAX_MISSED_DAYS)
    });
    let first = last.checked_sub(missed.days()).ok()?;
    Some((first, last))
}

/// How the library can reach a patron.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reach {
    /// The patron has an e-mail address.
    pub email: bool,
    /// The patron has a mobile number.
    pub mobile: bool,
    /// The library has a channel to phones.
    pub channel: bool,
}

/// How the notice goes: by each transport of `wanted`, one printed notice in place of those
/// that cannot reach the patron; when the patron wants none, by the first that reaches the
/// patron if the category requires the notice (items 3 and 6).
///
/// Koha: `Koha::Patron::queue_notice` with `expiry_notice_mandatory`.
#[must_use]
pub fn ways(wanted: Option<Transports>, required: bool, reach: Reach) -> Vec<Transport> {
    let Some(by) = wanted.filter(|by| by.any()) else {
        return match (required, reach) {
            (false, _) => Vec::new(),
            (true, Reach { email: true, .. }) => vec![Transport::Email],
            (
                true,
                Reach {
                    mobile: true,
                    channel: true,
                    ..
                },
            ) => vec![Transport::Mobile],
            (true, _) => vec![Transport::Print],
        };
    };
    let mut ways = Vec::new();
    for (asked, reached, way) in [
        (by.email, reach.email, Transport::Email),
        (by.sms, reach.mobile, Transport::Mobile),
    ] {
        let way = if reached { way } else { Transport::Print };
        if asked && !ways.contains(&way) {
            ways.push(way);
        }
    }
    ways
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn a_run_looks_at_the_day_of_the_choice_and_at_the_days_missed() {
        let today = date(2026, 12, 21);
        let day = date(2027, 1, 20);
        let ends = |last_run| ends_to_tell(today, last_run, 30);
        assert_eq!(ends(None), Some((day, day)));
        assert_eq!(ends(Some(date(2026, 12, 20))), Some((day, day)));
        // Off for two days, then for a month.
        assert_eq!(
            ends(Some(date(2026, 12, 18))),
            Some((date(2027, 1, 18), day))
        );
        assert_eq!(
            ends(Some(date(2026, 11, 20))),
            Some((date(2027, 1, 13), day))
        );
        // A clock set back.
        assert_eq!(ends(Some(date(2026, 12, 25))), Some((day, day)));
    }

    #[test]
    fn zero_or_too_many_days_tell_nobody() {
        let today = date(2026, 12, 21);
        assert_eq!(ends_to_tell(today, None, 0), None);
        assert_eq!(ends_to_tell(today, None, u32::MAX), None);
    }

    #[test]
    fn the_notice_goes_as_wanted_or_as_the_category_requires() {
        let both = Some(Transports {
            email: true,
            sms: true,
        });
        let all = Reach {
            email: true,
            mobile: true,
            channel: true,
        };
        let no_email = Reach {
            email: false,
            ..all
        };
        let nothing = Reach::default();
        assert_eq!(
            ways(both, false, all),
            [Transport::Email, Transport::Mobile]
        );
        assert_eq!(
            ways(both, false, no_email),
            [Transport::Print, Transport::Mobile]
        );
        assert_eq!(ways(both, false, nothing), [Transport::Print]);
        assert_eq!(ways(None, false, all), []);
        assert_eq!(ways(None, true, all), [Transport::Email]);
        assert_eq!(ways(None, true, no_email), [Transport::Mobile]);
        let no_channel = Reach {
            channel: false,
            ..no_email
        };
        assert_eq!(ways(None, true, no_channel), [Transport::Print]);
        // What the patron wants wins over what the category requires.
        assert_eq!(ways(Some(Transports::EMAIL), true, all), [Transport::Email]);
    }
}
