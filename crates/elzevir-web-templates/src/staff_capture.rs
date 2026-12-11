// SPDX-License-Identifier: GPL-3.0-or-later
//! Final session-bound capture review (docs/specs/catalog/ai-proposals.md).
use crate::I18n;
use askama::Template;

/// Staff page for one prepared capture revision.
#[derive(Template)]
#[template(path = "staff_capture.html")]
pub struct StaffCapture<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Session anti-forgery token.
    pub csrf: &'a str,
    /// An earlier dispatch may already have committed.
    pub dispatched: bool,
    /// Path of this exact review revision.
    pub path: String,
    /// Field label, displayed values and their server-assigned origin.
    pub fields: Vec<(&'static str, Vec<String>, String)>,
    /// Distinct candidate Instance IDs and titles.
    pub candidates: Vec<(i64, String)>,
}
