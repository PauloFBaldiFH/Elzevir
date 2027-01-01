// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of the delivery of reports (docs/specs/operations/reports.md, "Delivery of a
//! report").

use askama::Template;

use crate::{I18n, Notice};

/// The results sent to an account, and the address it gives for them.
#[derive(Template)]
#[template(path = "report_delivered.html")]
pub struct ReportsSent<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token of the form.
    pub csrf: &'a str,
    /// Each result.
    pub rows: Vec<SentRow>,
    /// The address, as it is or as it was typed.
    pub email: &'a str,
    /// Whether the address was typed and refused.
    pub unsaved: bool,
    /// Whether the library sends messages.
    pub mails: bool,
    /// What was done, or why it was not.
    pub notice: Option<&'a Notice>,
}

/// A result sent to an account.
pub struct SentRow {
    /// Its page.
    pub address: String,
    /// The title of the report.
    pub title: String,
    /// When it ran.
    pub ran_at: String,
    /// How many lines it has, or that it was emptied.
    pub lines: String,
    /// Until when it is kept.
    pub until: String,
    /// The account whose schedule sent it.
    pub from: String,
}

/// The addresses outside the accounts that get results.
#[derive(Template)]
#[template(path = "report_destinations.html")]
pub struct ReportDestinations<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token of the forms.
    pub csrf: &'a str,
    /// Each destination.
    pub rows: Vec<DestinationRow>,
    /// The form of a new one, as it was typed when it was refused.
    pub new: DestinationForm,
    /// Whether the library sends messages.
    pub mails: bool,
    /// What was done, or why it was not.
    pub notice: Option<&'a Notice>,
}

/// A destination in the list.
pub struct DestinationRow {
    /// Its number.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its address.
    pub email: String,
    /// Whether it gets personal data, and who marked it.
    pub personal: String,
    /// Its form, as it is or as it was typed when it was refused.
    pub form: DestinationForm,
}

/// The fields of a destination.
#[derive(Clone, Default)]
pub struct DestinationForm {
    /// Its name.
    pub name: String,
    /// Its address.
    pub email: String,
    /// Whether it may get personal data.
    pub personal: bool,
    /// Whether what the fields hold was typed and refused.
    pub unsaved: bool,
    /// The mark of the destination as read, which its form sends back; empty for a new one.
    pub read: String,
}

/// Who a schedule can send its results to.
pub struct ScheduleSends {
    /// Each account: its number, its login, and whether it is picked.
    pub accounts: Vec<(i64, String, bool)>,
    /// Each destination: its number, its name, whether it gets personal data, and whether it
    /// is picked.
    pub destinations: Vec<(i64, String, bool, bool)>,
    /// Why there is no destination to pick, when there is a reason.
    pub closed: Option<String>,
    /// Whether a result without lines goes too.
    pub empty: bool,
    /// Whether the account keeps the destinations.
    pub administers: bool,
}
