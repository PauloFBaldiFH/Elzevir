// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether the date of the computer can be trusted, against the last moment the library
//! recorded (docs/specs/operations/clock.md, items 1 and 2).

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

/// How far back the clock may go: a small correction is not a wrong date.
pub const MOST_BACK: SignedDuration = SignedDuration::from_hours(24);
/// How long the server may be off without anybody being asked: a school's long holidays.
pub const MOST_AHEAD: SignedDuration = SignedDuration::from_hours(24 * 90);

/// Why the date of the computer is in doubt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockDoubt {
    /// It is before what is already recorded.
    Back,
    /// It is too long after it.
    Ahead,
}

/// Why `now` is in doubt when the last moment recorded is `last`; `None` when it is not.
#[must_use]
pub fn doubt(last: Timestamp, now: Timestamp) -> Option<ClockDoubt> {
    let passed = now.duration_since(last);
    if passed < -MOST_BACK {
        Some(ClockDoubt::Back)
    } else if passed > MOST_AHEAD {
        Some(ClockDoubt::Ahead)
    } else {
        None
    }
}

/// Whether `zone` is that of a computer nobody gave a place to, as rented servers come: the
/// day of the library would change with the one of Greenwich (item 12).
#[must_use]
pub fn follows_no_place(zone: &TimeZone) -> bool {
    zone.iana_name().is_none_or(|name| {
        matches!(
            name.strip_prefix("Etc/").unwrap_or(name),
            "UTC" | "UCT" | "GMT" | "Universal" | "Zulu"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_not_the_zone_of_a_rented_server() {
        assert!(follows_no_place(&TimeZone::UTC));
        for (name, expected) in [
            ("Etc/UTC", true),
            ("GMT", true),
            ("America/Sao_Paulo", false),
            ("Europe/London", false),
        ] {
            assert_eq!(follows_no_place(&TimeZone::get(name).unwrap()), expected);
        }
    }

    #[test]
    fn a_day_back_and_a_long_holiday_raise_no_doubt() {
        let last: Timestamp = "2027-03-15T20:00:00Z".parse().unwrap();
        for (now, expected) in [
            ("2009-01-01T03:00:00Z", Some(ClockDoubt::Back)),
            ("2027-03-14T19:59:59Z", Some(ClockDoubt::Back)),
            ("2027-03-14T20:00:00Z", None),
            ("2027-03-15T20:00:00Z", None),
            ("2027-06-13T20:00:00Z", None),
            ("2027-06-13T20:00:01Z", Some(ClockDoubt::Ahead)),
            ("2036-03-15T20:00:00Z", Some(ClockDoubt::Ahead)),
        ] {
            assert_eq!(doubt(last, now.parse().unwrap()), expected, "{now}");
        }
    }
}
