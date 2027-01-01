// SPDX-License-Identifier: GPL-3.0-or-later
//! Legacy character sets to UTF-8 (task 1.4, docs/specs/marc/character-conversion.md).

mod iso5426;
mod marc8;

pub use iso5426::iso5426_to_utf8;
pub use marc8::{Marc8Text, marc8_to_utf8};

use std::borrow::Cow;

use unicode_normalization::{UnicodeNormalization as _, is_nfc};

use crate::{Field, Record};

/// `value` in Unicode NFC, when it is text and is not so already.
fn composed(value: &[u8]) -> Option<Vec<u8>> {
    if value.is_ascii() {
        return None;
    }
    let text = std::str::from_utf8(value).ok()?;
    (!is_nfc(text)).then(|| text.nfc().collect::<String>().into_bytes())
}

/// The character set the operator says a file is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceCharset {
    /// UTF-8.
    Utf8,
    /// MARC-8.
    Marc8,
    /// ISO-8859-1. What Windows writes in the 32 codes ISO-8859-1 leaves to controls, curly
    /// quotation marks and dashes among them, is read as Windows does.
    Latin1,
}

/// Windows-1252 from 0x80 to 0x9F; the five codes it leaves empty keep their number.
const WINDOWS: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

fn windows(byte: u8) -> char {
    byte.checked_sub(0x80)
        .and_then(|at| WINDOWS.get(usize::from(at)))
        .copied()
        .unwrap_or(char::from(byte))
}

/// Whether `value` switches character sets as MARC-8 does (`ESC` and a designation), which no
/// text in UTF-8 has.
fn designates(value: &[u8]) -> bool {
    value
        .windows(3)
        .any(|code| matches!(code, [0x1b, b'(' | b',' | b'$' | b')' | b'-', 0x21..=0x7e]))
        || value
            .windows(2)
            .any(|code| matches!(code, [0x1b, b'g' | b'b' | b'p' | b's']))
}

/// The first word of `text` with a letter and accents that go together in no Portuguese word
/// and in no language written with Latin-1 or Latin Extended-A, such as `praȧ`: what a text in
/// one character set looks like when it is read in another.
#[must_use]
pub fn unusual_word(text: &str) -> Option<&str> {
    if text.is_ascii() {
        return None;
    }
    text.split(|c: char| c.is_whitespace() || c.is_ascii_punctuation() || c.is_control())
        .find(|word| !word.is_ascii() && unusual(word))
}

fn unusual(word: &str) -> bool {
    let apart: Vec<char> = word.nfd().collect();
    let mut rest = apart.as_slice();
    while let Some((&letter, after)) = rest.split_first() {
        let marks = after
            .iter()
            .take_while(|c| unicode_normalization::char::is_combining_mark(**c))
            .count();
        let Some((marks, after)) = after.split_at_checked(marks) else {
            return false;
        };
        rest = after;
        if marks.is_empty() || !letter.is_ascii() {
            continue;
        }
        let mut joined = std::iter::once(letter).chain(marks.iter().copied()).nfc();
        let usual = matches!(
            (joined.next(), joined.next()),
            (Some('\u{c0}'..='\u{17f}'), None)
        );
        if !usual {
            return true;
        }
    }
    false
}

/// The character set a record turned out to be in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedEncoding {
    /// Already UTF-8; nothing was converted.
    Utf8,
    /// Converted from MARC-8.
    Marc8,
    /// MARC-8 failed somewhere in the record, by a byte it does not have or by an accent with
    /// no letter to go on, so every value was read as ISO-8859-1.
    Latin1,
}

impl Record {
    /// This record with each accent of its subfields in one character with its letter
    /// (Unicode NFC), or itself when they already are. MARC-8 and ISO 5426 write them
    /// apart, and so do some files in UTF-8: read as they came, one name would be two.
    ///
    /// Koha: `C4::Charset::SetUTF8Flag`, NFC unless asked for NFD.
    #[must_use]
    pub fn composed(&self) -> Cow<'_, Self> {
        let apart = |field: &Field| match field {
            Field::Control { .. } => false,
            Field::Data { subfields, .. } => subfields
                .iter()
                .any(|subfield| composed(&subfield.value).is_some()),
        };
        if !self.fields.iter().any(apart) {
            return Cow::Borrowed(self);
        }
        let mut record = self.clone();
        for field in &mut record.fields {
            if let Field::Data { subfields, .. } = field {
                for subfield in subfields {
                    if let Some(value) = composed(&subfield.value) {
                        subfield.value = value;
                    }
                }
            }
        }
        Cow::Owned(record)
    }

    /// Brings a MARC21 record of unknown character set to UTF-8 and sets leader position 9
    /// to `a`. Only subfield values change: control fields and indicators are left as read.
    ///
    /// Koha: `C4::Charset::MarcToUTF8Record` without a source encoding, for MARC21
    /// (`_default_marc21_charconv_to_utf8`). Unlike it, an accent with no letter to go on and
    /// the escapes of a record in plain ASCII are looked at (docs/known-deviations.md,
    /// DEV-0110).
    pub fn marc21_to_utf8(&mut self) -> DetectedEncoding {
        let detected = if self.is_utf8() {
            DetectedEncoding::Utf8
        } else if self.convert_values(|value| {
            let decoded = marc8_to_utf8(value);
            (decoded.unmapped.is_empty() && decoded.stray.is_empty())
                .then(|| decoded.text.into_owned().into_bytes())
        }) {
            DetectedEncoding::Marc8
        } else {
            self.convert_values(|value| {
                Some(
                    value
                        .iter()
                        .map(|&b| char::from(b))
                        .collect::<String>()
                        .into_bytes(),
                )
            });
            DetectedEncoding::Latin1
        };
        if let Some(position) = self.leader.get_mut(9) {
            *position = b'a';
        }
        detected
    }

    /// Brings a record to UTF-8 from the character set the operator chose, as
    /// [`Record::marc21_to_utf8`] does from the one it finds out. A record whose accents are
    /// in UTF-8 is left in it, whatever was chosen: no text in another set looks like that.
    /// `None`, with the record untouched, when it is not in `charset`.
    ///
    /// Koha: the encoding of the stage tool, given to `C4::Charset::MarcToUTF8Record`.
    pub fn to_utf8_from(&mut self, charset: SourceCharset) -> Option<DetectedEncoding> {
        let detected = if self.is_utf8() {
            DetectedEncoding::Utf8
        } else {
            match charset {
                SourceCharset::Utf8 => return None,
                SourceCharset::Marc8 => self
                    .convert_values(|value| {
                        let decoded = marc8_to_utf8(value);
                        decoded
                            .unmapped
                            .is_empty()
                            .then(|| decoded.text.into_owned().into_bytes())
                    })
                    .then_some(DetectedEncoding::Marc8)?,
                SourceCharset::Latin1 => {
                    self.convert_values(|value| {
                        let text: String = value.iter().map(|&byte| windows(byte)).collect();
                        Some(text.into_bytes())
                    });
                    DetectedEncoding::Latin1
                }
            }
        };
        if let Some(position) = self.leader.get_mut(9) {
            *position = b'a';
        }
        Some(detected)
    }

    /// Whether the record reads as UTF-8 and nothing in it says MARC-8: one in plain ASCII
    /// that switches character sets is in MARC-8.
    fn is_utf8(&self) -> bool {
        self.values()
            .all(|value| std::str::from_utf8(value).is_ok())
            && (self.values().any(|value| !value.is_ascii()) || !self.values().any(designates))
    }

    /// Every value in the record, control fields included (Koha checks the whole blob).
    fn values(&self) -> impl Iterator<Item = &[u8]> {
        self.fields
            .iter()
            .flat_map(|field| -> Box<dyn Iterator<Item = &[u8]>> {
                match field {
                    Field::Control { value, .. } => Box::new(std::iter::once(value.as_slice())),
                    Field::Data { subfields, .. } => {
                        Box::new(subfields.iter().map(|subfield| subfield.value.as_slice()))
                    }
                }
            })
    }

    /// Replaces every subfield value with `convert(value)`, all or nothing: returns
    /// `false` and leaves the record untouched if any value fails.
    fn convert_values(&mut self, convert: impl Fn(&[u8]) -> Option<Vec<u8>>) -> bool {
        let mut converted = Vec::new();
        for field in &self.fields {
            if let Field::Data { subfields, .. } = field {
                for subfield in subfields {
                    match convert(&subfield.value) {
                        Some(value) => converted.push(value),
                        None => return false,
                    }
                }
            }
        }
        let mut converted = converted.into_iter();
        for field in &mut self.fields {
            if let Field::Data { subfields, .. } = field {
                for subfield in subfields {
                    if let Some(value) = converted.next() {
                        subfield.value = value;
                    }
                }
            }
        }
        true
    }
}
