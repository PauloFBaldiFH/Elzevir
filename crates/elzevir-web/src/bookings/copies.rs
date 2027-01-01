// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of a title as the pages of its bookings show them
//! (docs/specs/circulation/bookings.md, item 19).

use elzevir_app::bookings::BookingCopy;
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{BookingCopyRow, I18n};

use crate::patrons::shown;

fn state(t: &I18n, copy: &BookingCopy) -> String {
    let bookable = t.get(if copy.bookable {
        "booking-copy-yes"
    } else {
        "booking-copy-no"
    });
    match copy.on_loan_until {
        Some(due) => {
            let day = shown(t, due.date());
            format!(
                "{bookable} · {}",
                t.get_with("booking-copy-out", "date", &day)
            )
        }
        None => bookable,
    }
}

/// The copies, with the one the form has `chosen`.
pub(super) fn rows(
    t: &I18n,
    copies: Vec<BookingCopy>,
    chosen: Option<ItemId>,
) -> Vec<BookingCopyRow> {
    copies
        .into_iter()
        .map(|copy| BookingCopyRow {
            state: state(t, &copy),
            item: copy.item.0,
            chosen: chosen == Some(copy.item),
            bookable: copy.bookable,
            barcode: copy.barcode,
            branch: copy.branch_name,
        })
        .collect()
}
