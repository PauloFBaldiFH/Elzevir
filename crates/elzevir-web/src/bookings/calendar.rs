// SPDX-License-Identifier: GPL-3.0-or-later
//! The days of a title, copy by copy (docs/specs/circulation/bookings.md, item 19).

use elzevir_app::bookings::TitleBookings;
use elzevir_web_templates::{BookingCalendar, BookingCalendarRow, I18n};
use jiff::ToSpan as _;
use jiff::civil::Date;

use crate::patrons::shown;

/// How many days a page of the calendar has.
const DAYS: i32 = 14;

/// What a copy is on `day`: the Fluent key, and whether it is free.
fn state(title: &TitleBookings, copy: usize, day: Date) -> (&'static str, bool) {
    let Some(copy) = title.copies.get(copy) else {
        return ("booking-calendar-free", true);
    };
    let booked = title.bookings.iter().any(|booking| {
        let its = booking
            .item
            .as_ref()
            .is_some_and(|(item, _)| *item == copy.item);
        its && booking.period.from.date() <= day && day <= booking.period.to.date()
    });
    if booked {
        ("booking-calendar-booked", false)
    } else if copy.on_loan_until.is_some_and(|due| day <= due.date()) {
        ("booking-calendar-out", false)
    } else if copy.bookable {
        ("booking-calendar-free", true)
    } else {
        ("booking-calendar-not", false)
    }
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
        rows: (title.copies.iter().enumerate())
            .map(|(at, copy)| BookingCalendarRow {
                barcode: copy.barcode.clone(),
                days: (days.iter())
                    .map(|day| {
                        let (key, free) = state(title, at, *day);
                        (t.get(key), free)
                    })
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
