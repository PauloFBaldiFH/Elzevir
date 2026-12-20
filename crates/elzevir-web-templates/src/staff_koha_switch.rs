// SPDX-License-Identifier: GPL-3.0-or-later
//! The switch report page (docs/specs/migration/koha-cutover.md, item 11a).

use askama::Template;

use crate::I18n;

/// The latest switch report, one list at a time.
#[derive(Template)]
#[template(path = "staff_koha_switch.html")]
pub struct StaffKohaSwitch<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// When and by whom it was recorded; `None` when no switch was recorded.
    pub recorded: Option<String>,
    /// The three lists, as links with their counts.
    pub lists: Vec<SwitchListLink>,
    /// The lines of the chosen list on this page.
    pub rows: Vec<SwitchRow>,
    /// Lines in the chosen list.
    pub total: u64,
    /// The number of the first line shown, from 1.
    pub first: u64,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// One of the three lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchListLink {
    /// The list's name with its count.
    pub label: String,
    /// Its address.
    pub url: String,
    /// Whether it is the list shown.
    pub current: bool,
}

/// One preference or rule of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchRow {
    /// Preference or circulation rule.
    pub kind: String,
    /// The preference's name, or the rule's kind, Koha `id` and scope.
    pub name: String,
    /// The rule's value; empty for a preference, whose value stays out of the report.
    pub value: String,
    /// What became of it, and why.
    pub reason: String,
}
