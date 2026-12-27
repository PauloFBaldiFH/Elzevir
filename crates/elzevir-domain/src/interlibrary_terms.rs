// SPDX-License-Identifier: GPL-3.0-or-later
//! What whoever asks another library for a book or a copy has to accept
//! (docs/specs/circulation/interlibrary-loan.md, items 75 to 79).

use serde::{Deserialize, Serialize};

/// The most answers the library offers.
pub const MAX_ANSWERS: usize = 20;

/// The most characters of an answer.
pub const MAX_ANSWER_CHARS: usize = 200;

/// The terms of a kind of request, as the library wrote them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terms {
    text: String,
    answers: Vec<String>,
}

/// What somebody accepted: the text they read, and what they answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accepted {
    /// The text.
    pub text: String,
    /// The answer chosen, or anything that is not empty when the text has none to choose.
    pub answer: String,
}

impl Terms {
    /// The terms `text` with the `answers`, one in each line; `None` when the library wrote
    /// no text, which asks nothing.
    ///
    /// Koha: `Koha::ILL::Request::Workflow::TypeDisclaimer::show_type_disclaimer`.
    #[must_use]
    pub fn written(text: &str, answers: &str) -> Option<Self> {
        let text = as_read(text);
        (!text.is_empty()).then(|| Self {
            text,
            answers: answer_lines(answers).map(str::to_owned).collect(),
        })
    }

    /// What is read.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The answers one of which is chosen; with none, the text is accepted as it is.
    #[must_use]
    pub fn answers(&self) -> &[String] {
        &self.answers
    }

    /// The answer kept when `given` accepts these terms, empty when they have none to choose;
    /// `None` when it is about another text, or no answer of theirs.
    #[must_use]
    pub fn accepted_by(&self, given: &Accepted) -> Option<&str> {
        let answer = given.answer.trim();
        if as_read(&given.text) != self.text || answer.is_empty() {
            return None;
        }
        if self.answers.is_empty() {
            return Some("");
        }
        self.answers
            .iter()
            .map(String::as_str)
            .find(|one| *one == answer)
    }
}

/// The answers written one in each line, without the empty lines.
pub fn answer_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}

/// The text without what a form does to its line ends.
fn as_read(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(text: &str, answer: &str) -> Accepted {
        Accepted {
            text: text.to_owned(),
            answer: answer.to_owned(),
        }
    }

    #[test]
    fn a_text_alone_is_accepted_whatever_the_box_sends() {
        let terms = Terms::written("One\nTwo\n", " \n").unwrap();
        assert_eq!(terms.accepted_by(&given("One\r\nTwo", "1")), Some(""));
        assert_eq!(terms.accepted_by(&given("One\r\nTwo", " ")), None);
        assert_eq!(terms.accepted_by(&given("One", "1")), None);
    }

    #[test]
    fn only_an_answer_of_the_library_is_taken() {
        let terms = Terms::written("Text", " Yes \n\nAsk me first\r\n").unwrap();
        assert_eq!(terms.answers(), ["Yes", "Ask me first"]);
        assert_eq!(
            terms.accepted_by(&given("Text", "Ask me first")),
            Some("Ask me first")
        );
        assert_eq!(terms.accepted_by(&given("Text", "1")), None);
    }

    #[test]
    fn answers_without_a_text_ask_nothing() {
        assert_eq!(Terms::written(" \n", "Yes"), None);
    }
}
