// SPDX-License-Identifier: GPL-3.0-or-later
//! The reading lists of the courses in the OPAC
//! (docs/specs/circulation/course-reserves.md, items 26a to 26c).

use askama::Template;

use crate::{I18n, ResultLine};

/// A reading list, by what tells it from the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingListLink {
    /// Where its page is.
    pub href: String,
    /// The course, with its number.
    pub course: String,
    /// The department, or nothing.
    pub department: String,
    /// The term and the class.
    pub period: String,
    /// The day it starts or ends, in words, or nothing.
    pub when: String,
    /// Who teaches it, in words; nothing where the library does not show them.
    pub teachers: String,
    /// How many titles it has, in words.
    pub titles: String,
}

/// `GET /bibliografias`: the lists open now.
#[derive(Template)]
#[template(path = "opac_reading_lists.html")]
pub struct OpacReadingLists<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many lists were found, in words.
    pub total: String,
    /// Whether a teacher's name finds a list.
    pub by_teacher: bool,
    /// The words searched for.
    pub asked: String,
    /// One page of lists.
    pub lists: Vec<ReadingListLink>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

impl OpacReadingLists<'_> {
    /// The text that says what the search reads.
    fn search_key(&self) -> &'static str {
        if self.by_teacher {
            "opac-reading-lists-search"
        } else {
            "opac-reading-lists-search-plain"
        }
    }
}

/// One title of a reading list.
pub struct OpacEntry {
    /// What the course asks for, shown when the catalog has nothing of it.
    pub title: String,
    /// The note for the public, or nothing.
    pub note: String,
    /// Whether any edition serves.
    pub any_edition: bool,
    /// The editions the catalog has.
    pub rows: Vec<ResultLine>,
    /// Where the rest of the editions are, and how many, in words.
    pub more: Option<(String, String)>,
}

/// The titles of one kind.
pub struct OpacEntryGroup {
    /// The kind, in words.
    pub name: String,
    /// The titles, in the order of the list.
    pub entries: Vec<OpacEntry>,
}

/// `GET /bibliografias/{offering}`: one page of a reading list.
#[derive(Template)]
#[template(path = "opac_reading_list.html")]
pub struct OpacReadingList<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The list.
    pub list: ReadingListLink,
    /// The public note of the period, or nothing.
    pub note: String,
    /// The titles, by kind, without the kinds that have none here.
    pub groups: Vec<OpacEntryGroup>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}
