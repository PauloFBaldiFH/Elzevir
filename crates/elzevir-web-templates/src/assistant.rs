// SPDX-License-Identifier: GPL-3.0-or-later
//! The panel of the assistant (docs/specs/interface/assistant.md, section 3).

use askama::Template;

use crate::I18n;

/// A record under an answer.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantRecord {
    /// Its place in the staff catalog.
    pub href: String,
    /// Its title.
    pub title: String,
    /// Its first contributor.
    pub contributor: Option<String>,
    /// Its date of publication.
    pub date: Option<String>,
    /// How many Items it has and how many can be lent.
    pub items: String,
}

/// A search a turn made.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantSearch {
    /// Each condition and filter: what it is, and its value.
    pub understood: Vec<(String, String)>,
    /// How many records it found.
    pub total: usize,
    /// Whether only the approximate mode found them.
    pub approximate: bool,
    /// The same search on the catalog screen.
    pub href: String,
}

/// A question and what came of it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantTurn {
    /// Its number in the conversation.
    pub number: u64,
    /// The question, as asked.
    pub question: String,
    /// Whether it still waits for its answer.
    pub waiting: bool,
    /// The answer.
    pub paragraphs: Vec<String>,
    /// Why there is no answer.
    pub problem: Option<String>,
    /// The records it names.
    pub records: Vec<AssistantRecord>,
    /// The searches it made.
    pub searches: Vec<AssistantSearch>,
}

/// The turns of a conversation.
#[derive(Template)]
#[template(path = "staff_assistant_log.html")]
pub struct AssistantLog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Whether another conversation ended before this one.
    pub ended: bool,
    /// The turns, oldest first.
    pub turns: Vec<AssistantTurn>,
}

impl AssistantLog<'_> {
    fn waits(&self) -> bool {
        self.turns.last().is_some_and(|turn| turn.waiting)
    }

    fn count(&self, key: &str, count: usize) -> String {
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        self.t.get_numbers(key, &[("count", count)])
    }
}

/// The whole panel.
#[derive(Template)]
#[template(path = "staff_assistant.html")]
pub struct AssistantPanel<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the conversation goes.
    pub provider: &'a str,
    /// The model there.
    pub model: &'a str,
    /// The conversation.
    pub log: AssistantLog<'a>,
}
