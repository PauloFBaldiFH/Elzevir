// SPDX-License-Identifier: GPL-3.0-or-later
//! The slip printed for the Item set aside for a hold (docs/specs/circulation/holds.md,
//! items 47 to 49).

use askama::Template;

use crate::I18n;

/// The page of the slip.
#[derive(Template)]
#[template(path = "staff_hold_slip.html")]
pub struct StaffHoldSlip<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// When it was printed, as shown.
    pub printed: String,
    /// The list of holds waiting for pickup, to go back.
    pub list_url: &'static str,
    /// The slip; `None` when the hold is not set aside.
    pub slip: Option<HoldSlipView>,
}

/// What the slip says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldSlipView {
    /// Where the Item goes, with the branch.
    pub heading: String,
    /// The patron, surname first.
    pub name: String,
    /// The patron's card number.
    pub cardnumber: String,
    /// The title.
    pub title: String,
    /// The main contributor.
    pub author: Option<String>,
    /// The Item's barcode.
    pub barcode: Option<String>,
    /// The Item's call number.
    pub call_number: Option<String>,
    /// The day it started waiting, as shown.
    pub since: Option<String>,
    /// The last day to pick it up, as shown.
    pub last_day: Option<String>,
}
