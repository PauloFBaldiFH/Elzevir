// SPDX-License-Identifier: GPL-3.0-or-later
//! One page of a field's headings, for the staff listing and the OPAC
//! (docs/specs/catalog/advanced-search.md, item 58), and the spelling suggestion (item 60).

use crate::I18n;

/// A page of headings in alphabetical order, with "Previous" and "Next".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingsView {
    /// Message key of the field browsed.
    pub field_key: &'static str,
    /// The headings, in order.
    pub headings: Vec<HeadingLine>,
    /// The page before, when there is one.
    pub previous_url: Option<String>,
    /// The page after, when there is one.
    pub next_url: Option<String>,
}

/// "Did you mean …?" under a search that found nothing (item 60).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// The corrected search's words.
    pub text: String,
    /// The corrected search.
    pub url: String,
}

/// Says that a search found nothing with all its words, over the results of the same search
/// without some of them (docs/specs/catalog/search.md, item 5d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FewerWordsLine {
    /// The words typed.
    pub typed: String,
    /// The words left out.
    pub left_out: Vec<String>,
}

impl FewerWordsLine {
    /// The line.
    #[must_use]
    pub fn text(&self, t: &I18n) -> String {
        let without = self.left_out.join(", ");
        t.get_texts(
            "search-fewer-words",
            &[("query", self.typed.as_str()), ("words", without.as_str())],
        )
    }
}

/// One heading of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingLine {
    /// The heading as most records give it.
    pub text: String,
    /// The search of the field for exactly this heading.
    pub url: String,
    /// Records that carry it.
    pub instances: usize,
}

impl HeadingsView {
    /// The page's title: what is browsed.
    #[must_use]
    pub fn title(&self, t: &I18n) -> String {
        t.get_with("browse-title", "field", &t.get(self.field_key))
    }

    /// How many records carry `heading`, as a short phrase.
    #[must_use]
    pub fn records(&self, heading: &HeadingLine, t: &I18n) -> String {
        t.get_numbers(
            "browse-records",
            &[(
                "count",
                u64::try_from(heading.instances).unwrap_or(u64::MAX),
            )],
        )
    }
}
