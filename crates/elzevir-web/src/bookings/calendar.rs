// SPDX-License-Identifier: GPL-3.0-or-later
//! The days of a title, copy by copy (docs/specs/circulation/bookings.md, item 19).

use elzevir_app::bookings::{BookedPeriod, BookingCopy, TitleBookings};
use elzevir_web_templates::{BookingCalendar, BookingCalendarRow, I18n};
use jiff::ToSpan as _;
use jiff::civil::{Date, DateTime};

use crate::patrons::shown;

/// How many days a page of the calendar has.
const DAYS: i32 = 14;

/// What a copy is on `day`, and whether it is free all day.
fn state(t: &I18n, title: &TitleBookings, copy: &BookingCopy, day: Date) -> (String, bool) {
    let whole = BookedPeriod::days(day, day);
    let booked: Vec<BookedPeriod> = (title.bookings.iter())
        .filter(|booking| (booking.item.as_ref()).is_some_and(|(item, _)| *item == copy.item))
        .map(|booking| booking.period)
        .filter(|period| period.meets(&whole))
        .collect();
    let all_day = |period: &BookedPeriod| period.from <= whole.from && period.to >= whole.to;
    let (key, free) = if booked.iter().any(all_day) {
        ("booking-calendar-booked", false)
    } else if !booked.is_empty() {
        let hours: Vec<String> = booked.iter().map(|one| hours(t, one, &whole)).collect();
        let text = t.get_with("booking-calendar-hours", "hours", &hours.join(", "));
        return (text, false);
    } else if copy.on_loan_until.is_some_and(|due| day <= due.date()) {
        ("booking-calendar-out", false)
    } else if copy.bookable {
        ("booking-calendar-free", true)
    } else {
        ("booking-calendar-not", false)
    };
    (t.get(key), free)
}

/// The hours of the booking that fall on the `day`.
fn hours(t: &I18n, period: &BookedPeriod, day: &BookedPeriod) -> String {
    let time = |at: DateTime| t.forms().time.write(at.time());
    let from = time(period.from.max(day.from));
    if period.to >= day.to {
        return t.get_with("booking-calendar-from", "from", &from);
    }
    let until = time(period.until());
    t.get_texts(
        "booking-calendar-between",
        &[("from", &from), ("until", &until)],
    )
}

/// The calendar from `from`, never before `today`; `None` when the title has no copy.
pub(super) fn of(
    t: &I18n,
    title: &TitleBookings,
    address: &str,
    (from, today): (Option<Date>, Date),
) -> Option<BookingCalendar> {
    if title.copies.is_empty() {
        return None;
    }
    let from = from.map_or(today, |day| day.max(today));
    let days: Vec<Date> = (0..DAYS)
        .filter_map(|ahead| from.checked_add(ahead.days()).ok())
        .collect();
    let page = |day: Date| format!("{address}?desde={day}#booking-calendar");
    Some(BookingCalendar {
        days: days.iter().map(|day| shown(t, *day)).collect(),
        rows: (title.copies.iter())
            .map(|copy| BookingCalendarRow {
                barcode: copy.barcode.clone(),
                days: (days.iter())
                    .map(|day| state(t, title, copy, *day))
                    .collect(),
            })
            .collect(),
        previous_url: (from > today)
            .then(|| {
                from.checked_sub(DAYS.days())
                    .map_or(today, |day| day.max(today))
            })
            .map(page),
        next_url: from.checked_add(DAYS.days()).ok().map(page),
    })
}
