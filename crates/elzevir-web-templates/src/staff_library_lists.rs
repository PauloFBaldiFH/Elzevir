// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the library's lists (docs/specs/opac/lists.md, item 9).

use askama::Template;

use crate::{I18n, Notice};

/// One sort a list can take, as the forms offer it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListSortChoice {
    /// Its stable code.
    pub code: &'static str,
    /// Its name, in words.
    pub label: String,
    /// Whether the form has it chosen.
    pub chosen: bool,
}

/// One library list on the staff page of lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryListRow {
    /// Where its page is.
    pub href: String,
    /// Its name.
    pub name: String,
    /// Whether the OPAC shows it.
    pub published: bool,
    /// Its sort, in words.
    pub sort: String,
    /// How many titles it holds, in words.
    pub entries: String,
}

/// The library's lists (item 9).
#[derive(Template)]
#[template(path = "staff_library_lists.html")]
pub struct StaffLibraryLists<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The lists, by name.
    pub rows: Vec<LibraryListRow>,
    /// The name typed for a new list.
    pub name: String,
    /// The sorts for a new list.
    pub sorts: Vec<ListSortChoice>,
}

/// One entry of a library list on its staff page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryListEntryRow {
    /// The Instance's number, sent back to remove it.
    pub instance: i64,
    /// Where its staff record is.
    pub href: String,
    /// Its title; empty when the record cannot be read.
    pub title: String,
    /// Its first contributor and publication date, as one line; empty when it has none.
    pub byline: String,
    /// Whether the OPAC hides the record, so readers do not see the entry (item 5).
    pub hidden: bool,
    /// The day it was added, in words.
    pub added: String,
}

/// One library list with its entries and forms (item 9).
#[derive(Template)]
#[template(path = "staff_library_list.html")]
pub struct StaffLibraryList<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// Where the page posts.
    pub action: String,
    /// Whether holds are placed on several of its titles at once
    /// (docs/specs/circulation/holds.md, item 62).
    pub holding: bool,
    /// The list's name as stored.
    pub heading: String,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The name in the form.
    pub name: String,
    /// The sorts, the list's own chosen.
    pub sorts: Vec<ListSortChoice>,
    /// The mark of the name and the sort as read, which their form sends back.
    pub read: String,
    /// Whether the OPAC shows the list.
    pub published: bool,
    /// Where readers find it once published.
    pub opac_href: String,
    /// The barcodes typed, shown again when some were not found.
    pub barcodes: String,
    /// The entries of this page, the one added last first.
    pub entries: Vec<LibraryListEntryRow>,
    /// How many titles the list holds, in words.
    pub count: String,
    /// The previous page, if any.
    pub previous: Option<String>,
    /// The next page, if any.
    pub next: Option<String>,
}

/// One library list the adding dialog offers (item 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryListOption {
    /// The list's number.
    pub id: i64,
    /// Its name.
    pub name: String,
}

/// The dialog that adds an Instance, or the families selected in the listing, to a
/// library list (item 10).
#[derive(Template)]
#[template(path = "staff_library_list_choice.html")]
pub struct LibraryListChoice<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The library's lists, in name order.
    pub lists: Vec<LibraryListOption>,
}

/// The page that adds the Instances a report lists to a library list (item 10).
#[derive(Template)]
#[template(path = "staff_library_list_adding.html")]
pub struct StaffLibraryListAdding<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// Where the forms go.
    pub action: &'static str,
    /// The numbers of the Instances, separated by spaces.
    pub instances: String,
    /// How many they are, in words.
    pub count: String,
    /// The library's lists, by name.
    pub lists: Vec<LibraryListOption>,
    /// The list chosen before a refusal.
    pub chosen: Option<i64>,
    /// The name typed for a new list.
    pub name: String,
    /// Why they were not added.
    pub refusal: Option<String>,
}
