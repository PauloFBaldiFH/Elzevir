// SPDX-License-Identifier: GPL-3.0-or-later
//! The order a library sends (docs/specs/acquisitions/edifact.md, items 42 to 45).

use crate::amount::Amount;
use crate::charset;
use crate::line::CopyFact;
use crate::write::{Envelope, MessageWriter, interchange};

/// Most characters of a number, of a code, and of a piece of a description.
pub const MAX_NUMBER: usize = 35;
/// Most characters of a piece of a note.
const NOTE_PIECE: usize = 70;
/// Most pieces of a note in one segment.
const NOTE_PIECES: usize = 5;
/// Most facts of a copy in one segment.
const COPY_FACTS: usize = 5;

/// An order, with what it says of itself and its lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    /// The number of the message, which the answer to it repeats.
    pub reference: String,
    /// The number of the order.
    pub number: String,
    /// What is said to the vendor of all of it.
    pub note: String,
    /// The currency of its prices.
    pub currency: Option<String>,
    /// Whether it is marked as the answer to a quote (`22V`), of the British standard.
    pub answers_quote: bool,
    /// Its lines, in order.
    pub lines: Vec<OrderLine>,
}

/// A title ordered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderLine {
    /// Its thirteen digits: an ISBN or another EAN.
    pub ean: Option<String>,
    /// The other number of the title, with its kind: `IB` of ten digits, `IS` an ISSN.
    pub other: Option<(String, &'static str)>,
    /// What it is, by the codes of the trade (`050` the title), in order.
    pub description: Vec<(&'static str, String)>,
    /// How many copies.
    pub quantity: u32,
    /// What is said of each copy.
    pub copies: Vec<Vec<(CopyFact, String)>>,
    /// What is said to the vendor of the line.
    pub note: String,
    /// The list price of one.
    pub price: Option<Amount>,
    /// The library's number of the line, which the vendor sends back.
    pub number: String,
    /// The vendor's number of the title, when it is no EAN.
    pub vendor_product: Option<String>,
    /// What the vendor called the line in its quote: `QLI` or `SLI`, and the number.
    pub vendor_line: Option<(String, String)>,
}

impl Order {
    /// The bytes of the file, in the character set its header says (item 45).
    ///
    /// Koha: `Koha::Edifact::Order::encode`
    #[must_use]
    pub fn write(&self, envelope: &Envelope) -> Vec<u8> {
        let text = |characters| interchange(envelope, characters, vec![self.message(envelope)]);
        charset::latin_1(&text(charset::LATIN_1))
            .unwrap_or_else(|| text(charset::UTF_8).into_bytes())
    }

    /// Koha: `Koha::Edifact::Order::order_msg_header`, `message_trailer`
    fn message(&self, envelope: &Envelope) -> MessageWriter {
        let identifier = ["ORDERS", "D", "96A", "UN", "EAN008"];
        let mut message = MessageWriter::new(&self.reference, &identifier);
        let code = if self.answers_quote { "22V" } else { "220" };
        message.segment("BGM", &[&[code], &[&first(&self.number)], &["9"]]);
        let day = envelope.prepared;
        let day = format!("{:04}{:02}{:02}", day.year(), day.month(), day.day());
        message.segment("DTM", &[&["137", &day, "102"]]);
        note(&mut message, "GEN", &self.note);
        for (role, party) in [("BY", &envelope.sender), ("SU", &envelope.recipient)] {
            // EAN has another number in this segment.
            let given_by = match party.given_by.as_str() {
                "14" => "9",
                other => other,
            };
            message.segment("NAD", &[&[role], &[&party.code, "", given_by]]);
        }
        if let Some(currency) = &self.currency {
            message.segment("CUX", &[&["2", currency, "9"]]);
        }
        for (at, line) in (1_usize..).zip(&self.lines) {
            line.write(&mut message, at);
        }
        message.segment("UNS", &[&["S"]]);
        message.segment("CNT", &[&["2", &self.lines.len().to_string()]]);
        message
    }
}

impl OrderLine {
    /// Koha: `Koha::Edifact::Order::order_line`
    fn write(&self, message: &mut MessageWriter, at: usize) {
        let ean: &[&str] = match &self.ean {
            Some(ean) => &[ean, "EN"],
            None => &[],
        };
        message.segment("LIN", &[&[&at.to_string()], &[], ean]);
        if let Some((number, kind)) = &self.other {
            message.segment("PIA", &[&["5"], &[number, kind]]);
        }
        if let Some(number) = &self.vendor_product {
            message.segment("PIA", &[&["5"], &[number, "SA"]]);
        }
        for (code, text) in &self.description {
            describe(message, code, text);
        }
        message.segment("QTY", &[&["21", &self.quantity.to_string()]]);
        for (at, copy) in (1_usize..).zip(&self.copies) {
            let number = format!("{at:03}");
            for facts in copy.chunks(COPY_FACTS) {
                copied(message, &number, facts);
            }
        }
        note(message, "LIN", &self.note);
        if let Some(price) = self.price {
            message.segment("PRI", &[&["AAE", &price.written(), "CA"]]);
        }
        message.segment("RFF", &[&["LI", &self.number]]);
        // Koha: `suppliers_reference_qualifier`, `suppliers_reference_number`
        if let Some((qualifier, number)) = &self.vendor_line {
            message.segment("RFF", &[&[qualifier, &first(number)]]);
        }
    }
}

/// What is said of a copy.
///
/// Koha: `Koha::Edifact::Order::gir_segments`, which starts a segment once and leaves every
/// fact after the fifth in it
fn copied(message: &mut MessageWriter, number: &str, facts: &[(CopyFact, String)]) {
    let facts: Vec<(String, &str)> = facts
        .iter()
        .map(|(fact, value)| (first(value), fact.code()))
        .collect();
    let facts: Vec<[&str; 2]> = facts
        .iter()
        .map(|(value, code)| [&**value, *code])
        .collect();
    let number = [number];
    let mut elements: Vec<&[&str]> = vec![&number];
    elements.extend(facts.iter().map(<[&str; 2]>::as_slice));
    message.segment("GIR", &elements);
}

/// A description, in as many segments as it takes, with two pieces each.
///
/// Koha: `Koha::Edifact::Order::imd_segment`, which counts the escaped characters
fn describe(message: &mut MessageWriter, code: &str, text: &str) {
    let letters: Vec<char> = charset::plain(text.trim()).chars().collect();
    let pieces: Vec<String> = (letters.chunks(MAX_NUMBER))
        .map(|piece| piece.iter().collect())
        .collect();
    for two in pieces.chunks(2) {
        let mut parts = vec!["", "", ""];
        parts.extend(two.iter().map(String::as_str));
        message.segment("IMD", &[&["L"], &[code], &parts]);
    }
}

/// A note, cut between words.
fn note(message: &mut MessageWriter, subject: &str, text: &str) {
    let mut pieces: Vec<String> = Vec::new();
    for word in charset::plain(text).split_whitespace() {
        let letters: Vec<char> = word.chars().collect();
        // A word with more than a piece has room for is cut too.
        for part in letters.chunks(NOTE_PIECE) {
            match pieces.last_mut() {
                Some(piece) if piece.chars().count() + 1 + part.len() <= NOTE_PIECE => {
                    piece.push(' ');
                    piece.extend(part);
                }
                _ => pieces.push(part.iter().collect()),
            }
        }
    }
    for of_one in pieces.chunks(NOTE_PIECES) {
        let parts: Vec<&str> = of_one.iter().map(String::as_str).collect();
        message.segment("FTX", &[&[subject], &[], &[], &parts]);
    }
}

/// As much of a number or of a code as there is room for.
fn first(text: &str) -> String {
    charset::plain(text.trim())
        .chars()
        .take(MAX_NUMBER)
        .collect()
}
