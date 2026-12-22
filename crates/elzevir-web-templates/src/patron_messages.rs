// SPDX-License-Identifier: GPL-3.0-or-later
//! View models of the messages about and to a patron, on the record and on the patron's
//! account (docs/specs/circulation/patron-messages.md).

/// The messages of the record: the open ones, the form and a page of the ended ones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessagesPanel {
    /// The open messages, the latest first.
    pub open: Vec<MessageRow>,
    /// The ended messages of the page, the last to end first.
    pub earlier: Vec<EndedMessageRow>,
    /// "Earlier messages: N".
    pub earlier_title: String,
    /// "Page 2 of 3", when there is more than one page.
    pub page_text: Option<String>,
    /// The page before, by its address.
    pub previous: Option<String>,
    /// The page after, by its address.
    pub next: Option<String>,
    /// The form's fields.
    pub draft: MessageDraft,
    /// Longest text the form takes.
    pub max_text: usize,
}

/// What the message form starts with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageDraft {
    /// The form is open, with the focus in the text: what was typed was refused.
    pub open: bool,
    /// The message is for the patron, not for the desk.
    pub for_patron: bool,
    /// The text.
    pub text: String,
}

/// An open message on the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    /// Its number, which the button posts.
    pub id: i64,
    /// Message key of who reads it.
    pub audience: &'static str,
    /// The text, with its line breaks.
    pub text: String,
    /// The day and time, the author and the branch.
    pub about: String,
    /// Message key of what is known of its reading, for a message to the patron.
    pub reading: Option<&'static str>,
    /// Message key of the button that ends it.
    pub end: &'static str,
}

/// An ended message on the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedMessageRow {
    /// Message key of who read it.
    pub audience: &'static str,
    /// The text, with its line breaks.
    pub text: String,
    /// The day and time, the author and the branch.
    pub about: String,
    /// How and when it ended.
    pub ended: String,
}

/// A message on the patron's own account: without its author (item 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacMessageRow {
    /// Its number, which the button posts.
    pub id: i64,
    /// The text, with its line breaks.
    pub text: String,
    /// The day and the branch.
    pub about: String,
}
