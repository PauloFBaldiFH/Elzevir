// SPDX-License-Identifier: GPL-3.0-or-later
//! The relations of a record to others and the history of its title
//! (docs/specs/catalog/linking-entries.md, items 19 to 21), the same in the family, in the
//! OPAC and on the page of a subscription.

use askama::Template;

use crate::{HostLine, I18n};

/// The lines of a block's relations, and the titles the serial had.
#[derive(Template)]
#[template(path = "link_lines.html")]
pub struct LinkLines<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// One line a relation, labelled with it.
    pub lines: Vec<HostLine>,
    /// Every title, the earliest first; empty when the lines already say them all.
    pub titles: Vec<TitleLine>,
}

/// One title of the history of a serial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleLine {
    /// The title.
    pub title: String,
    /// Where it opens, when it is in the catalog and is not the record shown.
    pub href: Option<String>,
    /// What the title nearer to the record shown says of this one; `None` for the record
    /// itself.
    pub relationship: Option<String>,
}
