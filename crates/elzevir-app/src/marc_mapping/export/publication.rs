// SPDX-License-Identifier: GPL-3.0-or-later
//! The places, publishers and date back to the `264` of the publication, or the `260`
//! (docs/specs/catalog/marc21-mapping.md, §7, item 4b).
//!
//! The model joins the places and joins the publishers, so it does not say which publisher
//! is of which place; the original field does. Only what changed is written over it.
use elzevir_marc::{Field, Record, Subfield};

use super::super::text::clean;
use super::fields::{data_field, first_index, insert_in_tag_order};
use super::{admin, closed};
use crate::catalog::NewRecord;

/// Writes the places, publishers and date that differ from those of `before`.
pub(super) fn write(out: &mut Record, model: &NewRecord, before: Option<&NewRecord>) {
    let wanted = parts(model);
    let was = before.map(parts);
    if was.as_ref() == Some(&wanted) {
        return;
    }
    let index = out
        .fields
        .iter()
        .position(|f| {
            matches!(f, Field::Data { tag, indicators, .. }
                if tag.as_bytes() == b"264" && indicators[1] == b'1')
        })
        .or_else(|| first_index(out, *b"260"));
    let subfields = match index.and_then(|index| out.fields.get(index)) {
        Some(Field::Data { subfields, .. }) => subfields.as_slice(),
        _ => &[],
    };
    let mut places = Places::of(subfields);
    for (at, code) in CODES.into_iter().enumerate() {
        let (wanted, was) = (wanted.get(at), was.as_ref().and_then(|was| was.get(at)));
        if wanted != was {
            places.set(code, wanted.map(Vec::as_slice).unwrap_or_default());
        }
    }
    let written = places.written();
    match index {
        Some(index) if written.is_empty() => {
            out.fields.remove(index);
        }
        Some(index) => {
            if let Some(Field::Data { subfields, .. }) = out.fields.get_mut(index) {
                *subfields = written;
            }
        }
        None if written.is_empty() => {}
        None => {
            // AACR 2 publishes in `260`; RDA, and the LC way back, in `264`.
            let aacr = admin::description_follows(&model.instance.description, "aacr");
            let (tag, indicators) = if aacr {
                (*b"260", *b"  ")
            } else {
                (*b"264", *b" 1")
            };
            let mut field = data_field(tag, indicators, &[]);
            if let Field::Data { subfields, .. } = &mut field {
                *subfields = written;
            }
            insert_in_tag_order(out, vec![field]);
        }
    }
}

/// The subfields of the publication, in the order a new field has them.
const CODES: [u8; 3] = *b"abc";

/// The places, the publishers and the date of a record, each value apart.
fn parts(record: &NewRecord) -> [Vec<String>; 3] {
    let split = |text: &Option<String>, separator: &str| -> Vec<String> {
        text.as_deref()
            .map(|text| text.split(separator).map(str::to_owned).collect())
            .unwrap_or_default()
    };
    let instance = &record.instance;
    [
        split(&instance.place, " ; "),
        split(&instance.publisher, " : "),
        instance.date.iter().cloned().collect(),
    ]
}

/// One subfield as it is edited: what it says, and how it was written.
struct Part {
    code: u8,
    /// The value without the punctuation of the area.
    text: String,
    /// The original value, and the subfield that followed it.
    written: Option<(Vec<u8>, Option<u8>)>,
}

struct Places(Vec<Part>);

impl Places {
    fn of(subfields: &[Subfield]) -> Self {
        let next = subfields.iter().skip(1).map(|s| Some(s.code));
        Self(
            subfields
                .iter()
                .zip(next.chain([None]))
                .map(|(subfield, next)| Part {
                    code: subfield.code,
                    text: clean(&subfield.value).unwrap_or_default(),
                    written: Some((subfield.value.clone(), next)),
                })
                .collect(),
        )
    }

    /// The places of the values the model has of `code`.
    fn said(&self, code: u8) -> Vec<usize> {
        let said = self
            .0
            .iter()
            .enumerate()
            .filter(|(_, part)| part.code == code && !part.text.is_empty())
            .map(|(at, _)| at);
        // The model reads the first date alone; another one is the copyright's.
        said.take(if code == b'c' { 1 } else { usize::MAX })
            .collect()
    }

    /// Makes the values of `code` be `wanted`, each in the place of the one it corrects.
    fn set(&mut self, code: u8, wanted: &[String]) {
        let said = self.said(code);
        if said.len() == wanted.len() {
            for (at, text) in said.into_iter().zip(wanted) {
                if let Some(part) = self.0.get_mut(at) {
                    part.text.clone_from(text);
                }
            }
            return;
        }
        // One came or went: those that stay keep their places.
        let mut rest = wanted.iter();
        for at in said {
            let Some(part) = self.0.get_mut(at) else {
                continue;
            };
            let found = rest.clone().position(|text| *text == part.text);
            if let Some(found) = found {
                rest.nth(found);
            } else {
                part.text.clear();
                part.written = None;
            }
        }
        self.0
            .retain(|part| part.written.is_some() || !part.text.is_empty());
        let mut from = 0;
        for text in wanted {
            let kept = self
                .0
                .iter()
                .skip(from)
                .position(|part| part.code == code && part.text == *text);
            if let Some(kept) = kept {
                from += kept + 1;
                continue;
            }
            let at = self.room(code, from);
            self.0.insert(
                at,
                Part {
                    code,
                    text: text.clone(),
                    written: None,
                },
            );
            from = at + 1;
        }
    }

    /// Where a new value of `code` goes, after the first `from` subfields: a place after the
    /// publishers of the one before it, a publisher after the last publisher or place.
    fn room(&self, code: u8, from: usize) -> usize {
        let area = |part: &Part| CODES.contains(&part.code);
        let start = self.0.iter().position(area).unwrap_or(0);
        let after = |codes: &[u8]| {
            self.0
                .iter()
                .rposition(|part| codes.contains(&part.code))
                .map_or(start, |at| at + 1)
        };
        match code {
            b'a' if from > 0 => self
                .0
                .iter()
                .enumerate()
                .skip(from)
                .find(|(_, part)| part.code != b'b')
                .map_or(self.0.len(), |(at, _)| at),
            b'a' => start,
            b'b' => after(b"ab").max(from),
            _ => after(b"ab"),
        }
    }

    /// The subfields, punctuated as ISBD does where something changed: ` ;` between places,
    /// ` :` before a publisher, `,` before the date and a period at the end.
    fn written(self) -> Vec<Subfield> {
        let next: Vec<Option<u8>> = self
            .0
            .iter()
            .skip(1)
            .map(|part| Some(part.code))
            .chain([None])
            .collect();
        self.0
            .into_iter()
            .zip(next)
            .map(|(part, next)| {
                let Part {
                    code,
                    text,
                    written,
                } = part;
                let value = match written {
                    // What another module or nobody edits stays as written.
                    Some((value, _)) if !CODES.contains(&code) => value,
                    Some((value, was_next)) if was_next == next => {
                        let old = clean(&value).unwrap_or_default();
                        if old == text {
                            value
                        } else {
                            corrected(&value, &old, &text)
                                .unwrap_or_else(|| punctuated(&text, next).into_bytes())
                        }
                    }
                    _ => punctuated(&text, next).into_bytes(),
                };
                Subfield { code, value }
            })
            .collect()
    }
}

/// `text` with the punctuation that the value it corrects had after it.
fn corrected(value: &[u8], old: &str, text: &str) -> Option<Vec<u8>> {
    let end = std::str::from_utf8(value).ok()?.trim_start();
    let end = end.strip_prefix(old)?;
    if end.starts_with('.') {
        return Some(closed(text).into_bytes());
    }
    Some(format!("{text}{end}").into_bytes())
}

fn punctuated(text: &str, next: Option<u8>) -> String {
    match next {
        Some(b'a') => format!("{text} ;"),
        Some(b'b') => format!("{text} :"),
        Some(b'c') => format!("{text},"),
        _ => closed(text),
    }
}
