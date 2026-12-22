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
    /// What reading the record in full adds.
    pub read: Option<AssistantRead>,
}

/// A place of the system under an answer.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantPlace {
    /// Its address.
    pub href: String,
    /// Its name.
    pub name: String,
    /// The area it belongs to.
    pub area: String,
}

/// A record that was read in full.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantRead {
    /// Its publisher.
    pub publisher: Option<String>,
    /// Where its Items are.
    pub holdings: Vec<AssistantHolding>,
    /// How many more groups of Items there are.
    pub more: usize,
}

/// Items that share a place, a call number and a state.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantHolding {
    /// Branch and location.
    pub place: String,
    /// Call number.
    pub call_number: Option<String>,
    /// How many, and their state.
    pub state: String,
    /// The next day one is due.
    pub due: Option<String>,
}

/// An answer still being made.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantLive {
    /// Which piece this is, so the page can ask for a newer one.
    pub seen: u64,
    /// What it waits for, while there is no text.
    pub doing: String,
    /// The text so far.
    pub paragraphs: Vec<String>,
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
    /// The title of the record, or the name of the screen, that was open and went with it.
    pub about: Option<String>,
    /// How far its answer is, until there is one.
    pub live: Option<AssistantLive>,
    /// The answer.
    pub paragraphs: Vec<String>,
    /// Why there is no answer, or no whole one.
    pub problem: Option<String>,
    /// Whether the person stopped it.
    pub stopped: bool,
    /// The records it names.
    pub records: Vec<AssistantRecord>,
    /// The places it names.
    pub places: Vec<AssistantPlace>,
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
        self.turns.last().is_some_and(|turn| turn.live.is_some())
    }

    fn count(&self, key: &str, count: usize) -> String {
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        self.t.get_numbers(key, &[("count", count)])
    }
}

/// The place of an answer still being made.
#[derive(Template)]
#[template(path = "staff_assistant_live.html")]
pub struct AssistantPiece {
    /// How far it is.
    pub live: AssistantLive,
}

/// The panel of a person whom no key answers, when they may register one.
#[derive(Template)]
#[template(path = "staff_assistant_no_key.html")]
pub struct AssistantNoKey<'a> {
    /// Interface texts.
    pub t: &'a I18n,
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
    /// Whether the key is the person's own, and not the library's.
    pub own_key: bool,
    /// Whether people may use keys of their own.
    pub own_offered: bool,
    /// The three above as the question sends them back.
    pub destination: String,
    /// The conversation.
    pub log: AssistantLog<'a>,
}
