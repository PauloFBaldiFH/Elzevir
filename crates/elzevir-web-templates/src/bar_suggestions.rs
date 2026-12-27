// SPDX-License-Identifier: GPL-3.0-or-later
//! The list under the top bar's field while someone types
//! (docs/specs/interface/bar-suggestions.md).

use askama::Template;

use crate::I18n;

/// The list.
#[derive(Template)]
#[template(path = "bar_suggestions.html")]
pub struct BarSuggestions<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What is suggested, at least one.
    pub entries: Vec<BarSuggestion>,
}

/// The menu of the last patrons opened (docs/specs/circulation/lgpd.md, item 67).
#[derive(Template)]
#[template(path = "last_patrons.html")]
pub struct LastPatrons<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the button that clears the list.
    pub csrf: &'a str,
    /// The patrons, the latest first; empty when the session opened none.
    pub entries: Vec<BarSuggestion>,
}

impl BarSuggestions<'_> {
    /// What a screen reader hears when the list appears.
    fn announced(&self) -> String {
        let count = u64::try_from(self.entries.len()).unwrap_or(u64::MAX);
        self.t
            .get_numbers("bar-suggestions-count", &[("count", count)])
    }
}

/// One suggestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarSuggestion {
    /// The icon of what it is.
    pub icon: &'static str,
    /// Where choosing it leads.
    pub href: String,
    /// The title or the heading.
    pub heading: String,
    /// What tells it apart; empty when nothing does.
    pub detail: String,
}
