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
    /// How the switch started, when it recorded it.
    pub started: Option<String>,
    /// The report read before the switch, when there is one.
    pub before: Option<String>,
    /// Why an acceptance was not recorded.
    pub refused: Option<String>,
    /// What changed for patrons and Items, a sentence each.
    pub notices: Vec<String>,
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

/// The report before the switch, to read and accept
/// (docs/specs/migration/before-the-switch.md).
#[derive(Template)]
#[template(path = "staff_koha_preview.html")]
pub struct StaffKohaPreview<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token against forged forms.
    pub csrf: &'a str,
    /// When it was made and about which copy.
    pub made: String,
    /// Why an acceptance was not recorded.
    pub refused: Option<String>,
    /// The groups with lines.
    pub groups: Vec<SwitchGroup>,
    /// The names of the groups without lines, joined.
    pub empty: String,
    /// The points of the rehearsal.
    pub gaps: Vec<SwitchGap>,
    /// Who accepted it and when.
    pub accepted: Option<String>,
    /// Whether the switch was already made.
    pub switched: bool,
    /// The report's entry in the audit log.
    pub report: i64,
    /// The copy the report is about, whole.
    pub dump: String,
}

/// One group of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchGroup {
    /// Its name and how many lines it has.
    pub heading: String,
    /// What the library does about it.
    pub advice: String,
    /// Its first lines.
    pub examples: Vec<String>,
    /// The address and the text of the link to its whole list, when the examples are not
    /// all.
    pub all: Option<(String, String)>,
}

/// One point of the rehearsal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchGap {
    /// Its number and subject.
    pub point: String,
    /// Where it stands.
    pub state: String,
    /// Why, when it is not resolved.
    pub note: Option<String>,
}

/// Every line of one group of the report.
#[derive(Template)]
#[template(path = "staff_koha_preview_group.html")]
pub struct StaffKohaPreviewGroup<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The group's name.
    pub name: String,
    /// What the library does about it.
    pub advice: String,
    /// What the lines leave out, when something has to be said about it.
    pub note: Option<String>,
    /// Where the library goes on with the group: an address and its name.
    pub open: Option<(&'static str, String)>,
    /// The lines of this page.
    pub lines: Vec<String>,
    /// Lines in the group.
    pub total: u64,
    /// The number of the first line shown, from 1.
    pub first: u64,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
    /// The report.
    pub back: String,
}
