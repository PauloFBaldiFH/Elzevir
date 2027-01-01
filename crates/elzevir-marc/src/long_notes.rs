// SPDX-License-Identifier: GPL-3.0-or-later
//! Notes too long for a field of ISO 2709, written as repeated notes
//! (docs/specs/marc/writing.md, items 8 and 9).

use std::ops::RangeInclusive;

use crate::iso2709_writer::MAX_FIELD_LEN;
use crate::{Field, LEADER_LEN, Record, Subfield, Tag, WriteError};

/// Bytes a data field has besides its subfields: two indicators and the terminator.
const FRAME: usize = 3;
/// Bytes a subfield has besides its value: the delimiter and the code.
const SUBFIELD_FRAME: usize = 2;
/// The notes of MARC21.
const MARC21_NOTES: RangeInclusive<[u8; 3]> = *b"500"..=*b"599";
/// The notes MARC21 does not let repeat.
const MARC21_SINGLE: [[u8; 3]; 2] = [*b"507", *b"514"];
/// The data that is not MARC, where an export puts what an import kept of a file.
const MARC21_FOREIGN: [u8; 3] = *b"887";
/// The subfields that say something of the whole note, and so go in each part: the source
/// of its code, the material it is about and the institution it applies to.
const OF_THE_WHOLE: [u8; 3] = *b"235";
/// Bytes those may take: with more, they are broken as the others.
const MAX_OF_THE_WHOLE: usize = 1_000;
/// The notes of UNIMARC.
const UNIMARC_NOTES: RangeInclusive<[u8; 3]> = *b"300"..=*b"399";

/// Which fields of a record are notes that may repeat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteBlock {
    /// `5XX`, but `507` and `514`, and `887`.
    Marc21,
    /// `3XX`.
    Unimarc,
}

impl NoteBlock {
    fn has(self, tag: Tag) -> bool {
        let tag = tag.as_bytes();
        match self {
            Self::Marc21 => {
                *tag == MARC21_FOREIGN || MARC21_NOTES.contains(tag) && !MARC21_SINGLE.contains(tag)
            }
            Self::Unimarc => UNIMARC_NOTES.contains(tag),
        }
    }
}

impl Record {
    /// Turns each note that does not fit in a field of ISO 2709 into as many notes as it
    /// needs, one after the other, with the same tag and indicators and no text lost. Its
    /// `$2`, `$3` and `$5` go in each. The text breaks between subfields when it can, and otherwise at a space.
    pub fn split_long_notes(&mut self, block: NoteBlock) {
        let long = |field: &Field| block.has(field.tag()) && field_len(field) > MAX_FIELD_LEN;
        if !self.fields.iter().any(long) {
            return;
        }
        let mut fields = Vec::with_capacity(self.fields.len().saturating_add(1));
        for field in std::mem::take(&mut self.fields) {
            match field {
                Field::Data {
                    tag,
                    indicators,
                    subfields,
                } if block.has(tag) => {
                    fields.extend(parts(subfields).into_iter().map(|subfields| Field::Data {
                        tag,
                        indicators,
                        subfields,
                    }));
                }
                other => fields.push(other),
            }
        }
        self.fields = fields;
    }

    /// The record as the ISO 2709 writer leaves it, for a format that has no limit of
    /// length: the leader with the lengths and the constants of MARC21. A record that does
    /// not fit in ISO 2709 has zeros for its lengths, which nothing outside ISO 2709 reads.
    ///
    /// # Errors
    ///
    /// [`WriteError::DelimiterInData`], as in ISO 2709.
    pub fn with_written_leader(mut self) -> Result<Self, WriteError> {
        let mut bytes = Vec::new();
        match self.write_iso2709(&mut bytes) {
            Ok(()) => {
                if let Some(leader) = bytes.first_chunk::<LEADER_LEN>() {
                    self.leader = *leader;
                }
            }
            Err(WriteError::FieldTooLong { .. } | WriteError::RecordTooLong { .. }) => {
                self.check_delimiters()?;
                self.fill_leader(0, 0);
            }
            Err(error) => return Err(error),
        }
        Ok(self)
    }
}

fn field_len(field: &Field) -> usize {
    match field {
        Field::Control { value, .. } => value.len().saturating_add(1),
        Field::Data { subfields, .. } => subfields
            .iter()
            .map(|s| s.value.len().saturating_add(SUBFIELD_FRAME))
            .fold(FRAME, usize::saturating_add),
    }
}

/// `subfields` in groups that each fit in a field; what is of the whole note goes in each.
fn parts(subfields: Vec<Subfield>) -> Vec<Vec<Subfield>> {
    let len = |subfields: &[Subfield]| {
        subfields
            .iter()
            .map(|s| s.value.len().saturating_add(SUBFIELD_FRAME))
            .fold(FRAME, usize::saturating_add)
    };
    if len(&subfields) <= MAX_FIELD_LEN {
        return vec![subfields];
    }
    let (whole, text): (Vec<_>, Vec<_>) = subfields
        .iter()
        .cloned()
        .partition(|subfield| OF_THE_WHOLE.contains(&subfield.code));
    let frame = len(&whole);
    if whole.is_empty() || frame > MAX_OF_THE_WHOLE {
        return broken_parts(subfields, FRAME);
    }
    // `$3` opens a field; the others close it.
    let (first, last): (Vec<_>, Vec<_>) = whole
        .into_iter()
        .partition(|subfield| subfield.code == b'3');
    broken_parts(text, frame)
        .into_iter()
        .map(|part| [first.clone(), part, last.clone()].concat())
        .collect()
}

/// `subfields` in groups that fit in a field where `frame` bytes are already taken.
fn broken_parts(subfields: Vec<Subfield>, frame: usize) -> Vec<Vec<Subfield>> {
    let mut parts = Vec::new();
    let mut part = Vec::new();
    let mut used = frame;
    for Subfield { code, mut value } in subfields {
        loop {
            let len = value.len().saturating_add(SUBFIELD_FRAME);
            if used.saturating_add(len) <= MAX_FIELD_LEN {
                used = used.saturating_add(len);
                part.push(Subfield { code, value });
                break;
            }
            // A subfield that fits in a field of its own goes whole to the next one.
            if len.saturating_add(frame) > MAX_FIELD_LEN {
                let room = MAX_FIELD_LEN.saturating_sub(used.saturating_add(SUBFIELD_FRAME));
                if let Some((head, rest)) = broken(&value, room, part.is_empty()) {
                    part.push(Subfield { code, value: head });
                    value = rest;
                }
            }
            parts.push(std::mem::take(&mut part));
            used = frame;
        }
    }
    parts.push(part);
    parts
}

/// `value` broken at its last space within `room` bytes, without that space. With no
/// space there, `None`, or between two characters when it `must` break.
fn broken(value: &[u8], room: usize, must: bool) -> Option<(Vec<u8>, Vec<u8>)> {
    // The space itself may be the byte just past the room.
    let window = value.get(..=room)?;
    if let Some(at) = window
        .iter()
        .rposition(|byte| *byte == b' ')
        .filter(|at| *at > 0)
    {
        let (head, rest) = value.split_at_checked(at)?;
        return Some((head.to_vec(), rest.get(1..)?.to_vec()));
    }
    // The first byte of a UTF-8 character is never `10xxxxxx`.
    let at = window
        .iter()
        .rposition(|byte| byte & 0xC0 != 0x80)
        .filter(|at| *at > 0)
        .unwrap_or(room);
    let (head, rest) = value.split_at_checked(at)?;
    must.then(|| (head.to_vec(), rest.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(tag: [u8; 3], subfields: &[(u8, String)]) -> Field {
        Field::Data {
            tag: Tag::new(tag),
            indicators: *b"0 ",
            subfields: subfields
                .iter()
                .map(|(code, value)| Subfield {
                    code: *code,
                    value: value.clone().into_bytes(),
                })
                .collect(),
        }
    }

    fn record(fields: Vec<Field>) -> Record {
        Record {
            leader: *b"00000nam a2200000 a 4500",
            fields,
        }
    }

    fn split(field: Field) -> Vec<Field> {
        let mut record = record(vec![field]);
        record.split_long_notes(NoteBlock::Marc21);
        record.write_iso2709(&mut Vec::new()).unwrap();
        record.fields
    }

    fn texts(fields: &[Field]) -> Vec<String> {
        fields
            .iter()
            .flat_map(|field| match field {
                Field::Data { subfields, .. } => subfields.clone(),
                Field::Control { .. } => Vec::new(),
            })
            .map(|subfield| String::from_utf8(subfield.value).unwrap())
            .collect()
    }

    #[test]
    fn a_long_text_becomes_notes_broken_at_a_space_with_every_word() {
        let text = "ação de graças ".repeat(1_000).trim_end().to_owned();
        let fields = split(note(*b"520", &[(b'a', text.clone())]));
        assert_eq!(fields.len(), 2);
        assert_eq!(texts(&fields).join(" "), text);
        for field in &fields {
            let Field::Data {
                tag, indicators, ..
            } = field
            else {
                panic!("a control field");
            };
            assert_eq!((tag.as_bytes(), indicators), (b"520", b"0 "));
        }
    }

    #[test]
    fn subfields_that_fit_are_not_broken() {
        let title = |letter: &str| (b't', letter.repeat(4_000));
        let fields = split(note(*b"505", &[title("a"), title("b"), title("c")]));
        assert_eq!(fields.len(), 2);
        assert_eq!(
            texts(&fields),
            ["a", "b", "c"].map(|letter| letter.repeat(4_000))
        );
    }

    #[test]
    fn what_is_of_the_whole_note_goes_in_each_part() {
        let long = "word ".repeat(3_000).trim_end().to_owned();
        let source = (b'2', "elzevir-import".to_owned());
        let fields = split(note(
            *b"887",
            &[(b'a', long), source, (b'3', "v. 1".to_owned())],
        ));
        assert_eq!(fields.len(), 2);
        for field in &fields {
            let Field::Data { subfields, .. } = field else {
                panic!("a control field");
            };
            let codes: Vec<u8> = subfields.iter().map(|subfield| subfield.code).collect();
            assert_eq!(codes, b"3a2");
        }
    }

    #[test]
    fn a_text_with_no_space_breaks_between_characters() {
        let text = "é".repeat(12_000);
        let fields = split(note(*b"500", &[(b'a', text.clone())]));
        assert_eq!(fields.len(), 3);
        assert_eq!(texts(&fields).concat(), text);
    }

    #[test]
    fn a_note_at_the_limit_is_one_field_and_one_byte_more_is_two() {
        let most = MAX_FIELD_LEN - FRAME - SUBFIELD_FRAME;
        for (len, notes) in [(most, 1), (most + 1, 2)] {
            assert_eq!(
                split(note(*b"500", &[(b'a', "a".repeat(len))])).len(),
                notes
            );
        }
    }

    #[test]
    fn only_notes_that_may_repeat_are_split() {
        let long = |tag| note(tag, &[(b'a', "word ".repeat(3_000))]);
        for (block, tag, split) in [
            (NoteBlock::Marc21, *b"500", true),
            (NoteBlock::Marc21, *b"507", false),
            (NoteBlock::Marc21, *b"245", false),
            (NoteBlock::Marc21, *b"330", false),
            (NoteBlock::Unimarc, *b"330", true),
            (NoteBlock::Unimarc, *b"500", false),
        ] {
            let mut record = record(vec![long(tag)]);
            record.split_long_notes(block);
            assert_eq!(record.fields.len() > 1, split, "{tag:?}");
        }
    }

    #[test]
    fn the_written_leader_has_the_lengths_or_zeros() {
        let short = record(vec![note(*b"500", &[(b'a', "a".to_owned())])]);
        let mut bytes = Vec::new();
        short.write_iso2709(&mut bytes).unwrap();
        let written = short.with_written_leader().unwrap();
        assert_eq!(bytes.get(..24), Some(written.leader.as_slice()));

        let long = record(vec![note(*b"245", &[(b'a', "a".repeat(12_000))])]);
        let written = long.with_written_leader().unwrap();
        assert_eq!(&written.leader, b"00000nam a2200000 a 4500");

        let mut field = note(*b"245", &[(b'a', "a".repeat(12_000))]);
        if let Field::Data { subfields, .. } = &mut field {
            subfields.push(Subfield {
                code: b'b',
                value: vec![0x1E],
            });
        }
        assert!(matches!(
            record(vec![field]).with_written_leader(),
            Err(WriteError::DelimiterInData { .. })
        ));
    }
}
