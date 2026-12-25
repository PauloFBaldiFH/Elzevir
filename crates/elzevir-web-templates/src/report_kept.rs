// SPDX-License-Identifier: GPL-3.0-or-later
//! What is kept of a report.

use askama::Template;

use crate::{ChartShape, I18n, ReportRunLines};

/// The results kept of a report, on its page.
pub struct KeptList {
    /// Each one, the newest first.
    pub rows: Vec<KeptRow>,
    /// Whether one was just deleted.
    pub deleted: bool,
}

/// One of them.
pub struct KeptRow {
    /// Its page.
    pub address: String,
    /// The day and the time it ran.
    pub ran_at: String,
    /// Who ran it.
    pub ran_by: String,
    /// How many lines it has, when it opens for the account.
    pub lines: Option<u64>,
    /// Until when it is kept, in words.
    pub until: String,
    /// Whether nothing is left of it but its place.
    pub emptied: bool,
}

/// A kept result.
#[derive(Template)]
#[template(path = "report_kept.html")]
pub struct ReportKept<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Session token of the forms.
    pub csrf: &'a str,
    /// The title the report had when it ran.
    pub name: &'a str,
    /// The address of the page itself.
    pub action: &'a str,
    /// The page that runs the report.
    pub run_again: &'a str,
    /// When it ran, by whom, and until when it is kept. Empty when it does not open.
    pub about: String,
    /// Each question with its answers.
    pub answers: Vec<(String, Vec<String>)>,
    /// The fields of the form that ran it.
    pub typed: Vec<(String, String)>,
    /// Why something was refused.
    pub refusal: Option<&'a str>,
    /// A page of its lines.
    pub result: Option<ReportRunLines>,
    /// Whether the account may delete it.
    pub may_delete: bool,
}
