// SPDX-License-Identifier: GPL-3.0-or-later
//! The interchange: who sends it to whom, and its messages
//! (docs/specs/acquisitions/edifact.md, items 1 to 7).

use crate::charset;
use crate::message::Message;
use crate::segment::{Marks, Segment, cut};

/// The largest file read. Koha's largest sample has 120 KB.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

/// Segments of one file.
pub const MAX_SEGMENTS: usize = 300_000;

/// Why a file is no interchange that can be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EdifactError {
    /// Larger than [`MAX_BYTES`].
    #[error("the file has {0} bytes, more than the {MAX_BYTES} that are read")]
    TooLarge(usize),
    /// More than [`MAX_SEGMENTS`].
    #[error("the file has more than {MAX_SEGMENTS} segments")]
    TooManySegments,
    /// The segment of this number, from 1, has more elements or components than are read.
    #[error("the segment {0} has too many parts")]
    SegmentTooLong(usize),
    /// The first line says marks that cannot cut a text.
    #[error("the first line says marks that cannot be used")]
    BadMarks,
    /// It does not start with the header of an interchange.
    #[error("the file does not start with the header of an EDIFACT interchange")]
    NotEdifact,
    /// It ends before the trailer, so part of it did not arrive.
    #[error("the file ends before its trailer: part of it is missing")]
    Truncated,
    /// A segment where the standard has another.
    #[error("the segment {at}, {tag}, is out of its place")]
    OutOfPlace {
        /// Its number, from 1.
        at: usize,
        /// Its tag.
        tag: String,
    },
}

/// What the file says of itself and is not so. It is read all the same, and somebody should
/// look at it before anything is done with it (ADR 0045, decision 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// The character set of the header is none of those read, and Latin-1 was taken.
    UnknownCharacters(String),
    /// The trailer says another number of messages.
    Messages {
        /// As the trailer says.
        said: String,
        /// Those there are.
        found: usize,
    },
    /// The reference of the trailer is not that of the header.
    Reference {
        /// Of the header.
        opened: String,
        /// Of the trailer.
        closed: String,
    },
    /// The trailer of a message says another number of segments.
    Segments {
        /// As the trailer says.
        said: String,
        /// Those there are.
        found: usize,
    },
    /// A message says another number of lines.
    Lines {
        /// As it says.
        said: String,
        /// Those there are.
        found: usize,
    },
    /// An amount or a quantity of a line that is no number.
    Unreadable {
        /// The line, as the vendor numbers it; empty for the message itself.
        line: String,
        /// The tag and the code of what it says.
        what: String,
        /// As it came.
        text: String,
    },
}

/// One side of an interchange: its code, and who gives such codes (`14` for EAN, `31B` for
/// SAN, `91` and `92` for one agreed between the two).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Party {
    /// The code.
    pub code: String,
    /// Who gives it; empty when it is not said.
    pub given_by: String,
}

/// An interchange that was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interchange {
    /// Who sends it.
    pub sender: Party,
    /// Who it is for.
    pub recipient: Party,
    /// When it was prepared, as written (`140430:1849`).
    pub prepared: String,
    /// The number its sender gave it.
    pub reference: String,
    /// What it is for, when it says (`ORDERS`).
    pub application: String,
    /// Whether its sender marked it as a test.
    pub test: bool,
    /// The messages in order.
    pub messages: Vec<Message>,
    /// What does not add up in the envelope. Each message has its own.
    pub warnings: Vec<Warning>,
}

/// Reads the bytes of a file, which has one interchange or more, one after the other.
///
/// # Errors
/// [`EdifactError`] when one of them is not whole, or the file goes over a limit.
///
/// Koha: `Koha::Edifact::new`, `message_array`. A file without a trailer, or with a message
/// that did not end, is refused here: Koha takes what arrived of it.
pub fn read(bytes: &[u8]) -> Result<Vec<Interchange>, EdifactError> {
    if bytes.len() > MAX_BYTES {
        return Err(EdifactError::TooLarge(bytes.len()));
    }
    let text = charset::decode(bytes);
    let text = text.trim_start_matches(['\u{feff}', ' ', '\r', '\n', '\t']);
    if !text.starts_with("UNA") && !text.starts_with("UNB") {
        return Err(EdifactError::NotEdifact);
    }
    let (marks, text) = Marks::of(text)?;
    let segments = cut(text, marks)?;
    let mut interchanges = Vec::new();
    let mut header = None;
    for (at, segment) in segments.iter().enumerate() {
        match (segment.tag.as_str(), header) {
            ("UNB", None) => header = Some((at, segment)),
            ("UNZ", Some((from, opened))) => {
                let body = segments.get(from + 1..at).unwrap_or_default();
                interchanges.push(one(opened, body, segment, from + 2)?);
                header = None;
            }
            // The marks said again before another interchange.
            ("UNA", None) if !interchanges.is_empty() => {}
            (_, None) if interchanges.is_empty() => return Err(EdifactError::NotEdifact),
            (_, None) => return Err(out_of_place(segment, at + 1)),
            (_, Some(_)) => {}
        }
    }
    if header.is_some() {
        return Err(EdifactError::Truncated);
    }
    if interchanges.is_empty() {
        return Err(EdifactError::NotEdifact);
    }
    Ok(interchanges)
}

fn out_of_place(segment: &Segment, at: usize) -> EdifactError {
    EdifactError::OutOfPlace {
        at,
        tag: segment.tag.clone(),
    }
}

/// The interchange between `header` and `trailer`. Its first segment after the header is the
/// one of number `first` in the file.
fn one(
    header: &Segment,
    body: &[Segment],
    trailer: &Segment,
    first: usize,
) -> Result<Interchange, EdifactError> {
    let messages = messages(body, first)?;
    let said = |element, component| header.at(element, component).unwrap_or_default().to_owned();
    let party = |element| Party {
        code: said(element, 0),
        given_by: said(element, 1),
    };
    let reference = said(4, 0);
    Ok(Interchange {
        warnings: envelope(header, trailer, &reference, messages.len()),
        sender: party(1),
        recipient: party(2),
        prepared: header.joined(3, 0, ":"),
        reference,
        application: said(6, 0),
        test: header.at(10, 0) == Some("1"),
        messages,
    })
}

/// What the header and the trailer of the interchange say that is not so.
fn envelope(header: &Segment, trailer: &Segment, reference: &str, found: usize) -> Vec<Warning> {
    let mut warnings = Vec::new();
    let characters = header.at(0, 0).unwrap_or_default();
    if !charset::is_read(characters) {
        warnings.push(Warning::UnknownCharacters(characters.to_owned()));
    }
    let said = trailer.at(0, 0).unwrap_or_default();
    if said.parse() != Ok(found) {
        warnings.push(Warning::Messages {
            said: said.to_owned(),
            found,
        });
    }
    let closed = trailer.at(1, 0).unwrap_or_default();
    if closed != reference {
        warnings.push(Warning::Reference {
            opened: reference.to_owned(),
            closed: closed.to_owned(),
        });
    }
    warnings
}

/// The messages among `body`, each from its header to its trailer. Groups of messages, which
/// the book trade does not use, are read as if they were not there.
fn messages(body: &[Segment], first: usize) -> Result<Vec<Message>, EdifactError> {
    let mut messages = Vec::new();
    let mut from = None;
    for (at, segment) in body.iter().enumerate() {
        match (segment.tag.as_str(), from) {
            ("UNH", None) => from = Some(at),
            ("UNT", Some(start)) => {
                messages.push(Message::of(body.get(start..=at).unwrap_or_default()));
                from = None;
            }
            ("UNG" | "UNE", None) => {}
            (_, None) | ("UNH" | "UNA" | "UNB" | "UNG" | "UNE", Some(_)) => {
                return Err(out_of_place(segment, first + at));
            }
            (_, Some(_)) => {}
        }
    }
    if from.is_some() {
        return Err(EdifactError::Truncated);
    }
    Ok(messages)
}
