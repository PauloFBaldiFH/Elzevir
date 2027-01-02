// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of an authority in the OPAC (docs/specs/catalog/authorities.md, items 125 to
//! 131).

use askama::Template;

use crate::{AuthorFactLine, I18n};

/// The page of a name or a subject.
#[derive(Template)]
#[template(path = "opac_authority.html")]
pub struct OpacAuthority<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Its name.
    pub heading: &'a str,
    /// Symbol of its class in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// The Fluent key of its class.
    pub class_key: &'static str,
    /// Its other names.
    pub variants: &'a [String],
    /// When to use it.
    pub scope: &'a [String],
    /// What the library chose to tell of who it names, one line for each kind.
    pub facts: Vec<AuthorFactLine>,
    /// The headings around it, by the Fluent key of what they are to it.
    pub around: Vec<(&'static str, Vec<HeadingAround>)>,
    /// Its titles, in one list or two.
    pub titles: Vec<AuthorityTitles>,
}

/// A broader, narrower or related heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingAround {
    /// The heading.
    pub heading: String,
    /// Its page.
    pub url: String,
    /// "3 titles".
    pub titles: String,
}

/// The titles an authority contributed to, or those about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityTitles {
    /// The Fluent key of the list's name.
    pub name_key: &'static str,
    /// The newest ones.
    pub rows: Vec<AuthorityTitle>,
    /// "12 titles".
    pub total: String,
    /// The search that has them all, when the list does not.
    pub all: Option<String>,
}

/// A title in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityTitle {
    /// Its record.
    pub id: i64,
    /// The title.
    pub title: String,
    /// The main author and the year, those there are.
    pub detail: String,
}
