// SPDX-License-Identifier: GPL-3.0-or-later
//! Small edits on an owned record, used by the export.

use elzevir_marc::{Field, Record, Subfield, Tag};

/// A data field from `(code, value)` pairs.
pub(super) fn data_field(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// Index of the first field with `tag`.
pub(super) fn first_index(record: &Record, tag: [u8; 3]) -> Option<usize> {
    record
        .fields
        .iter()
        .position(|field| *field.tag().as_bytes() == tag)
}

/// Inserts each of `fields` before the first field with a greater tag, so a group that
/// spans tags (`100` and `700`, `600` and `651`) still lands in tag order; fields of the same
/// tag keep their order.
pub(crate) fn insert_in_tag_order(record: &mut Record, fields: Vec<Field>) {
    for field in fields {
        let tag = field.tag();
        let at = record
            .fields
            .iter()
            .position(|present| present.tag().as_bytes() > tag.as_bytes())
            .unwrap_or(record.fields.len());
        record.fields.insert(at, field);
    }
}

/// Puts `bytes` in `008` from position `start`, padding the field to its 40 positions; a
/// record without `008` gets one, blank elsewhere.
pub(super) fn set_008(record: &mut Record, start: usize, bytes: &[u8]) {
    let end = start + bytes.len();
    for field in &mut record.fields {
        if let Field::Control { tag, value } = field
            && tag.as_bytes() == b"008"
        {
            if value.len() < 40.max(end) {
                value.resize(40.max(end), b' ');
            }
            value.splice(start..end, bytes.iter().copied());
            return;
        }
    }
    let mut value = vec![b' '; 40.max(end)];
    value.splice(start..end, bytes.iter().copied());
    insert_in_tag_order(
        record,
        vec![Field::Control {
            tag: Tag::new(*b"008"),
            value,
        }],
    );
}

/// Writes `value` as the indicator `at` (0 or 1) of the first `tag` field, if there is one.
pub(super) fn set_indicator(record: &mut Record, tag: [u8; 3], at: usize, value: u8) {
    if let Some(index) = first_index(record, tag)
        && let Some(Field::Data { indicators, .. }) = record.fields.get_mut(index)
        && let Some(indicator) = indicators.get_mut(at)
    {
        *indicator = value;
    }
}

/// Sets `$code` of the first `tag` field to `value`, replacing every `$code` there.
///
/// `None` removes `$code`; a field left without subfields is removed. A missing field is
/// created with `indicators`, in tag order, only when there is a value to write.
pub(super) fn set_subfield(
    record: &mut Record,
    tag: [u8; 3],
    indicators: [u8; 2],
    code: u8,
    value: Option<&str>,
) {
    set_subfield_where(record, tag, indicators, (code, value), |_| true);
}

/// [`set_subfield`] on the first `tag` field whose indicators pass `of`.
pub(super) fn set_subfield_where(
    record: &mut Record,
    tag: [u8; 3],
    indicators: [u8; 2],
    (code, value): (u8, Option<&str>),
    of: impl Fn([u8; 2]) -> bool,
) {
    let index = record.fields.iter().position(|field| {
        *field.tag().as_bytes() == tag
            && match field {
                Field::Data { indicators, .. } => of(*indicators),
                Field::Control { .. } => true,
            }
    });
    let Some(index) = index else {
        if let Some(value) = value {
            insert_in_tag_order(record, vec![data_field(tag, indicators, &[(code, value)])]);
        }
        return;
    };
    let Some(Field::Data { subfields, .. }) = record.fields.get_mut(index) else {
        return;
    };
    let position = subfields.iter().position(|subfield| subfield.code == code);
    subfields.retain(|subfield| subfield.code != code);
    if let Some(value) = value {
        let subfield = Subfield {
            code,
            value: value.as_bytes().to_vec(),
        };
        let at = position.unwrap_or(subfields.len()).min(subfields.len());
        subfields.insert(at, subfield);
    }
    if subfields.is_empty() {
        record.fields.remove(index);
    }
}
