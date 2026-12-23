// SPDX-License-Identifier: GPL-3.0-or-later
//! The live inventory at the shelf: its sessions and the screen that takes the readings
//! (docs/specs/catalog/inventory.md, section 6).

use askama::Template;

use crate::{I18n, InventoryForm};

/// The list of sessions and the form of a new one (items 14 and 15).
#[derive(Template)]
#[template(path = "staff_shelf_sessions.html")]
pub struct StaffShelfSessions<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The part of the collection, as typed or with the branch in use.
    pub form: InventoryForm,
    /// Message key of why the session was not opened.
    pub refused: Option<&'static str>,
    /// The open sessions, newest first.
    pub open: Vec<ShelfSessionRow>,
    /// The last sessions that ended.
    pub ended: Vec<ShelfSessionRow>,
}

impl StaffShelfSessions<'_> {
    /// The two lists: the message key of each title and its sessions.
    fn sections(&self) -> [(&'static str, &[ShelfSessionRow]); 2] {
        [
            ("shelf-open-sessions", &self.open),
            ("shelf-ended-sessions", &self.ended),
        ]
    }
}

/// A session, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfSessionRow {
    /// Its address.
    pub url: String,
    /// "Session 3".
    pub title: String,
    /// What it counts.
    pub plan: String,
    /// When it was opened, by whom, and when it ended.
    pub stamp: String,
    /// How many books were read and how many need attention.
    pub counts: String,
}

/// The screen of a session (items 17 to 24).
#[derive(Template)]
#[template(path = "staff_shelf_session.html")]
pub struct StaffShelfSession<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The number of the inventory session.
    pub number: i64,
    /// The inventory session.
    pub session: ShelfSessionRow,
    /// The name of the next reading without scripts; `None` when the session ended.
    pub key: Option<String>,
    /// Why the last reading was not stored.
    pub refused: Option<String>,
    /// The latest readings, the last one first.
    pub lines: Vec<ShelfLineView>,
}

/// One reading, in words (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfLineView {
    /// The barcode.
    pub barcode: String,
    /// The title, or empty.
    pub title: String,
    /// The call number, or empty.
    pub call_number: String,
    /// Whether somebody has to do something about the book.
    pub attention: bool,
    /// The answer.
    pub text: String,
}

/// The line alone, which the script puts on the page.
#[derive(Template)]
#[template(path = "shelf_answer.html")]
pub struct ShelfAnswer {
    /// The reading.
    pub line: ShelfLineView,
}

/// A list of a session: what is missing, or what needs attention (items 27 to 29).
#[derive(Template)]
#[template(path = "staff_shelf_list.html")]
pub struct StaffShelfList<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The title of the list.
    pub title: String,
    /// What the list is, in one line.
    pub hint: String,
    /// The session.
    pub session: ShelfSessionRow,
    /// How many lines the whole list has, and the page, in words.
    pub status: String,
    /// The heading of the last column.
    pub when: String,
    /// The lines of the page.
    pub lines: Vec<ShelfListLine>,
    /// The address of the file with every line.
    pub csv: String,
    /// The address of the previous page.
    pub previous: Option<String>,
    /// The address of the next page.
    pub next: Option<String>,
}

/// One line of a list of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfListLine {
    /// The barcode, or empty.
    pub barcode: String,
    /// The title, or empty.
    pub title: String,
    /// The address of the Item, when it can be found by its barcode.
    pub url: Option<String>,
    /// The call number, or empty.
    pub call_number: String,
    /// What there is to know, in words.
    pub text: String,
    /// The address of the checkin with the barcode, for a book on loan.
    pub checkin: Option<String>,
    /// The day it was last seen, or when and by whom it was read.
    pub when: String,
}
