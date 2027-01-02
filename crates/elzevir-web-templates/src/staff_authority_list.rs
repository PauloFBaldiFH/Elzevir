// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of authorities that the top bar's Authorities scope opens
//! (docs/specs/catalog/authorities.md, items 33 to 41).

use askama::Template;

use crate::I18n;

/// One page of the list of authorities.
#[derive(Template)]
#[template(path = "staff_authority_list.html")]
pub struct AuthorityListPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The search as read; empty before a search.
    pub query: String,
    /// The two tabs, agents first; empty before a search.
    pub tabs: Vec<AuthorityTab>,
    /// The `classe` of the tab shown, for the field to keep it; `None` for agents.
    pub class: Option<&'static str>,
    /// The count, the order and the page, or what to type or try, in the screen's language.
    pub status: String,
    /// The rows of this page.
    pub rows: Vec<AuthorityRow>,
    /// The address of the previous page, when there is one.
    pub previous: Option<String>,
    /// The address of the next page, when there is one.
    pub next: Option<String>,
    /// Where a new authority is made with the text searched, for cataloguers (item 105).
    pub new: Option<String>,
    /// The form that exports what the tab found, for who may export.
    pub export: Option<String>,
}

/// A tab of the list: one class of authority and how many it finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityTab {
    /// Its name with its count, such as "Agents (12)".
    pub text: String,
    /// Its address, with the search.
    pub href: String,
    /// Whether it is the tab shown.
    pub current: bool,
}

/// One authority as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityRow {
    /// Symbol of its kind in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// Its class, such as "Agent".
    pub class: String,
    /// Its heading.
    pub heading: String,
    /// The catalog filtered by it, which lists the Works that name it.
    pub href: String,
    /// How many Works name it, such as "2 Works".
    pub works: String,
    /// "Also known as: …" with the variant forms that hold the search, when the heading
    /// does not.
    pub also: Option<String>,
    /// What its record says the heading is for, while the library shows it
    /// (docs/specs/catalog/authorities.md, item 84).
    pub uses: Option<String>,
    /// The page of the authority, for cataloguers (item 106).
    pub page: Option<String>,
    /// Its History, for cataloguers.
    pub history: Option<String>,
}
