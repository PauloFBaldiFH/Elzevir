// SPDX-License-Identifier: GPL-3.0-or-later
//! The transfers page: sending an Item by hand and the transfers to receive
//! (docs/specs/circulation/transfers.md).

use askama::Template;

use crate::Notice;
use crate::{DeskOption, I18n};

/// The transfers page.
#[derive(Template)]
#[template(path = "staff_transfers.html")]
pub struct StaffTransfers<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The branches the desk may be at, and the one it is at.
    pub desks: Vec<DeskOption>,
    /// The branches an Item may go to, the last chosen selected.
    pub destinations: Vec<DeskOption>,
    /// What the last action did.
    pub notices: Vec<Notice>,
    /// The barcode to send anyway, when a hold held it back.
    pub anyway: Option<String>,
    /// The transfers on their way to the desk's branch.
    pub incoming: Vec<IncomingRow>,
}

/// One transfer to receive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingRow {
    /// The transfer's number, for cancelling it.
    pub id: i64,
    /// The Item's barcode, or a dash.
    pub barcode: String,
    /// The title.
    pub title: String,
    /// The call number, or a dash.
    pub call_number: String,
    /// Where it comes from.
    pub from: String,
    /// When it was sent, as shown.
    pub sent: String,
    /// Why it travels, as shown.
    pub reason: String,
    /// Whether it is late.
    pub late: bool,
}
