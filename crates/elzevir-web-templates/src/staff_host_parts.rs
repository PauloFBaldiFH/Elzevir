// SPDX-License-Identifier: GPL-3.0-or-later
//! The parts dialog of a host record (docs/specs/catalog/parts-and-host.md, item 20).

use askama::Template;

use crate::{I18n, MoveChoice, MoveRecord};

/// The body of the parts dialog: the host and its parts by title, each a link to its
/// family, with its place in the host.
#[derive(Template)]
#[template(path = "staff_host_parts.html")]
pub struct HostPartsDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The host's title.
    pub title: String,
    /// How many parts it has, listed or not.
    pub total: u64,
    /// The parts listed.
    pub parts: Vec<HostPartView>,
    /// The catalog search that finds every part, linked when some are left out (item 25).
    pub search: String,
}

/// A part as the dialog lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostPartView {
    /// Title.
    pub title: String,
    /// Its family on the catalog screen.
    pub family: String,
    /// Its place in the host.
    pub place: Option<String>,
}

impl HostPartsDialog<'_> {
    /// "3 parts".
    #[must_use]
    pub fn total_text(&self) -> String {
        self.t
            .get_numbers("parts-dialog-total", &[("count", self.total)])
    }

    /// How many parts the dialog leaves out.
    #[must_use]
    pub fn more(&self) -> u64 {
        self.total
            .saturating_sub(u64::try_from(self.parts.len()).unwrap_or(u64::MAX))
    }

    /// "12 more parts are not listed…".
    #[must_use]
    pub fn more_text(&self) -> String {
        self.t
            .get_numbers("parts-dialog-more", &[("count", self.more())])
    }
}

/// The body of the dialog that finds the record a "Contained in" row names
/// (docs/specs/catalog/parts-and-host.md, item 21): the record found, or the records the
/// search finds to choose from.
#[derive(Template)]
#[template(path = "staff_host_choice.html")]
pub struct HostChoiceDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the dialog asks again: under the edited Instance, or under the new family.
    pub endpoint: String,
    /// The record found.
    pub to: Option<MoveRecord>,
    /// What was typed.
    pub query: String,
    /// Message key of why the record found cannot be chosen, or why nothing was found.
    pub problem: Option<&'static str>,
    /// The records the search finds, when the text names none exactly.
    pub choices: Vec<MoveChoice>,
}

impl HostChoiceDialog<'_> {
    /// "Record N".
    #[must_use]
    pub fn record_text(&self, record: &MoveRecord) -> String {
        self.t.get_numbers(
            "move-record",
            &[("id", u64::try_from(record.id).unwrap_or_default())],
        )
    }
}
