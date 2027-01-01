// SPDX-License-Identifier: GPL-3.0-or-later
//! Segments back into text (docs/specs/acquisitions/edifact.md, items 19 to 22).

use jiff::civil::DateTime;

use crate::interchange::Party;

/// What the first line of an interchange says: the usual marks.
const MARKS: &str = "UNA:+.? '";

/// Who sends an interchange, to whom, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    /// Who sends it.
    pub sender: Party,
    /// Who it is for.
    pub recipient: Party,
    /// When it was prepared, in the time of the library.
    pub prepared: DateTime,
    /// Its number, which a second try repeats (ADR 0045, decision 4).
    pub reference: String,
    /// What it is for (`ORDERS`).
    pub application: String,
    /// Whether it is a test, which the vendor then does not act upon.
    pub test: bool,
}

/// Writes the segments of one message and counts them.
#[derive(Debug, Clone)]
pub struct MessageWriter {
    text: String,
    segments: usize,
    reference: String,
}

impl MessageWriter {
    /// Starts a message of `reference`, of the kind and version of `identifier`
    /// (`["ORDERS", "D", "96A", "UN", "EAN008"]`).
    #[must_use]
    pub fn new(reference: &str, identifier: &[&str]) -> Self {
        let mut writer = Self {
            text: String::new(),
            segments: 0,
            reference: reference.to_owned(),
        };
        writer.segment("UNH", &[&[reference], identifier]);
        writer
    }

    /// Adds a segment. Empty components and elements at the end are left out, and the marks
    /// within a text are escaped.
    pub fn segment(&mut self, tag: &str, elements: &[&[&str]]) {
        segment(&mut self.text, tag, elements);
        self.segments += 1;
    }

    /// Ends the message.
    fn end(mut self) -> String {
        let count = (self.segments + 1).to_string();
        let reference = std::mem::take(&mut self.reference);
        self.segment("UNT", &[&[&count], &[&reference]]);
        self.text
    }
}

/// The text of an interchange with `messages`, in the character set of UTF-8 or Latin-1 that
/// the caller then encodes it in: `characters` is the code the header says (`UNOC`).
///
/// Koha: `Koha::Edifact::Order::encode`, `interchange_header`
#[must_use]
pub fn interchange(envelope: &Envelope, characters: &str, messages: Vec<MessageWriter>) -> String {
    let mut text = MARKS.to_owned();
    let at = envelope.prepared;
    let day = format!("{:02}{:02}{:02}", at.year() % 100, at.month(), at.day());
    let hour = format!("{:02}{:02}", at.hour(), at.minute());
    let side = |party: &Party| [party.code.clone(), party.given_by.clone()];
    let (sender, recipient) = (side(&envelope.sender), side(&envelope.recipient));
    segment(
        &mut text,
        "UNB",
        &[
            &[characters, "3"],
            &sender.each_ref().map(String::as_str),
            &recipient.each_ref().map(String::as_str),
            &[&day, &hour],
            &[&envelope.reference],
            &[],
            &[&envelope.application],
            &[],
            &[],
            &[],
            &[if envelope.test { "1" } else { "" }],
        ],
    );
    let count = messages.len().to_string();
    text.extend(messages.into_iter().map(MessageWriter::end));
    segment(&mut text, "UNZ", &[&[&count], &[&envelope.reference]]);
    text
}

fn segment(text: &mut String, tag: &str, elements: &[&[&str]]) {
    text.push_str(tag);
    let is_empty = |element: &&[&str]| element.iter().all(|component| component.is_empty());
    let last = elements.iter().rposition(|element| !is_empty(element));
    for element in elements.iter().take(last.map_or(0, |last| last + 1)) {
        text.push('+');
        let last = element.iter().rposition(|component| !component.is_empty());
        for (at, component) in (element.iter().take(last.map_or(0, |last| last + 1))).enumerate() {
            if at > 0 {
                text.push(':');
            }
            escape(text, component);
        }
    }
    text.push('\'');
}

/// `component` with its marks escaped. Ends of line and tabs are spaces: the reader of the
/// vendor may take them for the end of a segment. Koha joins the words on each side.
fn escape(text: &mut String, component: &str) {
    for character in component.chars() {
        match character {
            '?' | '\'' | ':' | '+' => text.extend(['?', character]),
            '\r' | '\n' | '\t' => text.push(' '),
            other => text.push(other),
        }
    }
}
