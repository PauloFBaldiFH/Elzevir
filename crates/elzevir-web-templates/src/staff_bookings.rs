// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items kept for patrons between two days (docs/specs/circulation/bookings.md, items 18 to
//! 20).

use askama::Template;

use crate::{DeskOption, I18n, Notice, PatronPick};

/// A booking, as the lists show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingRow {
    /// Its page.
    pub url: String,
    /// The title.
    pub title: String,
    /// The barcode of the copy it has; `None` when no copy is left for it.
    pub barcode: Option<String>,
    /// Whose it is.
    pub patron: String,
    /// Their record; `None` when the account does not see them.
    pub patron_url: Option<String>,
    /// The first day.
    pub first: String,
    /// The last day.
    pub last: String,
    /// Where it is picked up.
    pub pickup: String,
}

/// An open booking on the record of its patron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronBookingRow {
    /// Its page, for who manages the bookings.
    pub url: Option<String>,
    /// The title.
    pub title: String,
    /// The barcode of the copy it has; `None` when no copy is left for it.
    pub barcode: Option<String>,
    /// From when until when.
    pub days: String,
    /// Where it is picked up.
    pub pickup: String,
}

/// The open bookings.
#[derive(Template)]
#[template(path = "staff_bookings.html")]
pub struct StaffBookings<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was just done.
    pub notices: Vec<Notice>,
    /// The page of what may be booked, for who chooses it.
    pub bookable_url: Option<&'static str>,
    /// The days ahead offered, each with its words and whether it is the one shown.
    pub spans: Vec<(&'static str, String, bool)>,
    /// The pickup branches.
    pub branches: Vec<DeskOption>,
    /// Whether every branch is shown.
    pub every_branch: bool,
    /// Whether only the bookings without a copy are shown.
    pub without_copy: bool,
    /// How many there are.
    pub total: String,
    /// The ones of this page.
    pub rows: Vec<BookingRow>,
    /// The page before, if any.
    pub previous_url: Option<String>,
    /// The page after, if any.
    pub next_url: Option<String>,
}

/// A copy of the title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingCopyRow {
    /// The Item.
    pub item: i64,
    /// Its barcode.
    pub barcode: String,
    /// Its branch.
    pub branch: String,
    /// Whether it may be booked now.
    pub bookable: bool,
    /// Whether the form has it chosen.
    pub chosen: bool,
    /// Whether it may be booked, and until when it is on loan.
    pub state: String,
}

/// A copy in the calendar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingCalendarRow {
    /// Its barcode.
    pub barcode: String,
    /// What it is on each day, and whether it is free.
    pub days: Vec<(String, bool)>,
}

/// The days of a title, copy by copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingCalendar {
    /// The days shown.
    pub days: Vec<String>,
    /// The copies.
    pub rows: Vec<BookingCalendarRow>,
    /// The days before, if any is not over.
    pub previous_url: Option<String>,
    /// The days after.
    pub next_url: Option<String>,
}

/// The days, the copy and the branch, as the forms ask for them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookingForm {
    /// The first day.
    pub first: String,
    /// The last day.
    pub last: String,
    /// From and until which hour; `None` where nothing is lent by the hour.
    pub hours: Option<(String, String)>,
    /// The first day it may have.
    pub today: String,
    /// The pickup branches.
    pub pickups: Vec<DeskOption>,
    /// The copies.
    pub copies: Vec<BookingCopyRow>,
}

impl BookingForm {
    /// Whether any copy serves.
    #[must_use]
    pub fn any_copy(&self) -> bool {
        !self.copies.iter().any(|copy| copy.chosen)
    }
}

/// The bookings of a title, and the form for another.
#[derive(Template)]
#[template(path = "staff_booking_title.html")]
pub struct StaffBookingTitle<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// The page's own address.
    pub address: String,
    /// The list of bookings.
    pub list_url: &'static str,
    /// The title.
    pub title: String,
    /// Its record.
    pub record_url: String,
    /// What was just done, or refused.
    pub notices: Vec<Notice>,
    /// The patron typed.
    pub patron: String,
    /// The words the patrons below were found by.
    pub found_by: String,
    /// The patrons found.
    pub picks: Vec<PatronPick>,
    /// The rest of the form; `None` when nothing of the title is for booking.
    pub form: Option<BookingForm>,
    /// The copies.
    pub copies: Vec<BookingCopyRow>,
    /// Their next days; `None` when there is no copy.
    pub calendar: Option<BookingCalendar>,
    /// Its open bookings.
    pub rows: Vec<BookingRow>,
}

/// One booking.
#[derive(Template)]
#[template(path = "staff_booking.html")]
pub struct StaffBooking<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// The page's own address.
    pub address: String,
    /// The list of bookings.
    pub list_url: &'static str,
    /// What was just done, or refused.
    pub notices: Vec<Notice>,
    /// The booking; `None` when it is no longer open.
    pub booking: Option<BookingView>,
}

/// An open booking and what may be done with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingView {
    /// What the lists show of it.
    pub row: BookingRow,
    /// The bookings of its title.
    pub title_url: String,
    /// The version of the row, sent back.
    pub version: i64,
    /// The form of the change.
    pub form: BookingForm,
    /// The reasons to cancel, by id.
    pub reasons: Vec<(i64, String)>,
}

/// A circulation policy whose Items may be for booking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookablePolicyRow {
    /// Its id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether its Items are.
    pub bookable: bool,
}

/// An Item that says it for itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookableItemRow {
    /// Its barcode.
    pub barcode: String,
    /// Its title.
    pub title: String,
    /// What it says.
    pub bookable: bool,
}

/// What may be booked.
#[derive(Template)]
#[template(path = "staff_bookable.html")]
pub struct StaffBookable<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// The page's own address.
    pub address: &'static str,
    /// The list of bookings; `None` when the account does not manage them.
    pub list_url: Option<&'static str>,
    /// What was just done, or refused.
    pub notices: Vec<Notice>,
    /// The circulation policies.
    pub policies: Vec<BookablePolicyRow>,
    /// The Items that differ.
    pub items: Vec<BookableItemRow>,
    /// The barcode typed.
    pub barcode: String,
}
