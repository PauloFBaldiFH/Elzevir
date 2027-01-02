// SPDX-License-Identifier: GPL-3.0-or-later
//! The connections with vendors and the messages that came from them
//! (docs/specs/acquisitions/edifact.md, items 25 to 36).

use askama::Template;

use crate::{BarBranch, I18n, Notice};

/// A link to the messages that stand in one way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiTab {
    /// Its address.
    pub href: String,
    /// How they stand.
    pub name: String,
    /// It is the one shown.
    pub here: bool,
}

/// A message on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiMessageRow {
    /// Its page.
    pub href: String,
    /// What it is, with the number of the document.
    pub name: String,
    /// What calls for attention in it.
    pub marks: Vec<String>,
    /// The vendor.
    pub vendor: String,
    /// How many lines it has.
    pub lines: u64,
    /// The day it came.
    pub received: String,
}

/// The messages of vendors (items 29 to 32).
#[derive(Template)]
#[template(path = "staff_edi_messages.html")]
pub struct EdiMessagesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// The messages of a file that were left out, each with its reason.
    pub left: Vec<String>,
    /// Whether the account receives files.
    pub receives: bool,
    /// Whether it keeps the connections.
    pub connects: bool,
    /// The ways a message stands.
    pub tabs: Vec<EdiTab>,
    /// How many stand so.
    pub total: String,
    /// The messages of the page.
    pub rows: Vec<EdiMessageRow>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// A line of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiLineRow {
    /// Its number.
    pub number: String,
    /// The title.
    pub title: String,
    /// The author.
    pub author: String,
    /// The numbers of the product.
    pub products: Vec<String>,
    /// The order line it is about.
    pub order_line: Option<String>,
    /// How many, each with what the number is.
    pub copies: Vec<String>,
    /// The price of one.
    pub price: String,
    /// What the vendor says of it.
    pub said: Vec<String>,
}

/// A message (items 33 to 36).
#[derive(Template)]
#[template(path = "staff_edi_message.html")]
pub struct EdiMessagePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// What it is.
    pub heading: String,
    /// Its address.
    pub action: String,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// What does not add up.
    pub troubles: Vec<String>,
    /// What it says of itself.
    pub facts: Vec<(String, String)>,
    /// Its version.
    pub row_version: i64,
    /// Whether the account says what was done with it.
    pub acts: bool,
    /// Whether nobody did yet.
    pub waits: bool,
    /// The reason typed and refused.
    pub reason: String,
    /// What was typed comes back.
    pub warns: bool,
    /// How many lines it has.
    pub total: String,
    /// Its lines.
    pub lines: Vec<EdiLineRow>,
}

/// A connection on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiConnectionRow {
    /// Its page.
    pub href: String,
    /// What the staff call it.
    pub description: String,
    /// The vendor.
    pub vendor: String,
    /// The vendor's code.
    pub code: String,
    /// What comes from it.
    pub comes: String,
    /// Whether it is on.
    pub on: bool,
}

/// The connections (item 25).
#[derive(Template)]
#[template(path = "staff_edi_connections.html")]
pub struct EdiConnectionsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was done.
    pub notice: Option<Notice>,
    /// Whether the account opens the messages.
    pub messages: bool,
    /// How many there are.
    pub total: String,
    /// The connections.
    pub rows: Vec<EdiConnectionRow>,
}

/// Something to choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiChoice {
    /// As the form sends it.
    pub value: &'static str,
    /// As it is shown.
    pub name: String,
    /// It is chosen.
    pub selected: bool,
}

/// What only a connection that is kept has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiKept {
    /// Its version.
    pub row_version: i64,
    /// How many messages came from it, in words.
    pub messages: String,
    /// It has none, so it can be removed.
    pub removable: bool,
}

/// A connection, or the form that adds one (items 25 to 27).
#[derive(Template)]
#[template(path = "staff_edi_connection.html")]
pub struct EdiConnectionPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// Its description, or what the page adds.
    pub heading: String,
    /// Its address.
    pub action: String,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// What only one that is kept has.
    pub kept: Option<EdiKept>,
    /// The description, as typed.
    pub description: String,
    /// The vendors.
    pub vendors: Vec<BarBranch>,
    /// The code, as typed.
    pub code: String,
    /// Who gives codes.
    pub given_by: Vec<EdiChoice>,
    /// The kinds of message.
    pub kinds: Vec<EdiChoice>,
    /// Whether it is on.
    pub on: bool,
    /// What was typed comes back.
    pub warns: bool,
}

/// The code of a branch, or of the whole library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiCodeRow {
    /// The branch; empty for the whole library.
    pub id: String,
    /// Its name.
    pub branch: String,
    /// The code, as typed; empty for none.
    pub code: String,
    /// Who gives codes.
    pub given_by: Vec<EdiChoice>,
}

/// The codes of the library (item 28).
#[derive(Template)]
#[template(path = "staff_edi_codes.html")]
pub struct EdiCodesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// What the form had read.
    pub read: String,
    /// How many lines there are, in words.
    pub total: String,
    /// The whole library first, then each branch.
    pub rows: Vec<EdiCodeRow>,
    /// What was typed comes back.
    pub warns: bool,
}
