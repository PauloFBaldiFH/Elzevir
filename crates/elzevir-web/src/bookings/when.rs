// SPDX-License-Identifier: GPL-3.0-or-later
//! When a booking is, in words and in the fields of its forms
//! (docs/specs/circulation/bookings.md, item 30).

use elzevir_app::bookings::{BookedPeriod, BookingCopy};
use elzevir_web_templates::I18n;
use jiff::civil::{DateTime, Time};

use crate::patrons::shown;
use crate::title_holds::Typed;

/// When something begins: the day, and the time unless it is the beginning of the day.
pub(crate) fn begins(t: &I18n, at: DateTime) -> String {
    if at.time() == Time::midnight() {
        shown(t, at.date())
    } else {
        t.forms().moment(t.language(), at)
    }
}

/// When the booking begins and when it is over.
pub(crate) fn ends(t: &I18n, period: &BookedPeriod) -> (String, String) {
    (
        begins(t, period.from),
        t.forms().due(t.language(), period.until()),
    )
}

/// The same, in one sentence.
pub(crate) fn text(t: &I18n, period: &BookedPeriod) -> String {
    let (first, last) = ends(t, period);
    t.get_texts("booking-days", &[("first", &first), ("last", &last)])
}

/// The hours of a booking, as the fields have them, both empty for whole days.
pub(super) fn fields(period: &BookedPeriod) -> (String, String) {
    hours(period).unwrap_or_default()
}

/// From and until which hour it is; `None` for whole days.
pub(crate) fn hours(period: &BookedPeriod) -> Option<(String, String)> {
    if period.is_of_days() {
        return None;
    }
    let until = if period.until() == period.to {
        Time::midnight()
    } else {
        period.until().time()
    };
    Some((written(period.from.time()), written(until)))
}

/// A time as the field of a form has it.
fn written(time: Time) -> String {
    time.strftime("%H:%M").to_string()
}

/// The hours the form asks for; the Fluent key of what is wrong with them.
pub(super) fn asked(typed: &Typed) -> Result<Option<(Time, Time)>, &'static str> {
    if typed.from_hour.is_empty() && typed.until_hour.is_empty() {
        return Ok(None);
    }
    let time = |typed: &str| typed.parse::<Time>().ok();
    match (time(&typed.from_hour), time(&typed.until_hour)) {
        (Some(from), Some(until)) => Ok(Some((from, until))),
        _ => Err("booking-error-hours-missing"),
    }
}

/// The hours for the form, when a copy is lent by the hour or some were typed.
pub(super) fn offered(copies: &[BookingCopy], typed: &Typed) -> Option<(String, String)> {
    let some = !typed.from_hour.is_empty() || !typed.until_hour.is_empty();
    (some || copies.iter().any(|copy| copy.by_the_hour))
        .then(|| (typed.from_hour.clone(), typed.until_hour.clone()))
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};

    use super::*;

    #[test]
    fn the_hours_of_a_booking_go_to_the_form_and_come_back() {
        let day = date(2027, 3, 10);
        let typed = |from: &str, until: &str| Typed {
            from_hour: from.to_owned(),
            until_hour: until.to_owned(),
            ..Typed::default()
        };
        for (from, until) in [(10, 12), (8, 0)] {
            let period =
                BookedPeriod::hours((day, time(from, 0, 0, 0)), (day, time(until, 0, 0, 0)));
            let (from_hour, until_hour) = fields(&period);
            let asked = asked(&typed(&from_hour, &until_hour)).unwrap().unwrap();
            assert_eq!(asked, (time(from, 0, 0, 0), time(until, 0, 0, 0)));
        }
        assert_eq!(asked(&typed("", "")), Ok(None));
        for (from, until) in [("10:00", ""), ("", "12:00"), ("10:00", "noon")] {
            assert_eq!(
                asked(&typed(from, until)),
                Err("booking-error-hours-missing")
            );
        }
        assert_eq!(
            fields(&BookedPeriod::days(day, day)),
            (String::new(), String::new())
        );
    }
}
