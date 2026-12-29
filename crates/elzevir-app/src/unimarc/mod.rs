// SPDX-License-Identifier: GPL-3.0-or-later
//! UNIMARC at the edge (docs/specs/catalog/unimarc.md). A bibliographic UNIMARC record is
//! read and written through its MARC21 projection, so that one mapping, MARC21 to
//! BIBFRAME, describes the model, and one table per field says how the two families
//! correspond.

mod charset;
mod coded;
mod fields;
mod links;
#[cfg(test)]
mod tests;

pub use charset::UnimarcCharset;
pub(crate) use charset::{declare_utf8, decode, decode_as, recognizes};
use elzevir_marc::{Field, Limits, Record, RecordRef};

/// Control fields both families share: the record number and the last change.
const SHARED_CONTROL: [&[u8; 3]; 2] = [b"001", b"005"];

/// The MARC21 projection of a UTF-8 UNIMARC record.
#[must_use]
pub fn to_marc21(record: &Record) -> Record {
    let coded = coded::marc21_fields(record);
    let mut fields: Vec<Field> = shared_control(record);
    fields.extend(coded.fields);
    for field in &record.fields {
        if let Field::Data {
            tag,
            indicators,
            subfields,
        } = field
            && let Some(field) = fields::to_marc21(*tag, *indicators, subfields)
        {
            fields.push(field);
        }
    }
    fields.sort_by_key(|field| *field.tag().as_bytes());
    Record {
        leader: coded::marc21_leader(&record.leader, coded.aacr),
        fields,
    }
}

/// `projection`, the MARC21 projection kept with a UNIMARC record, with the linking entries
/// of `original` that the version that made it did not read
/// (docs/specs/catalog/linking-entries.md, item 11); `None` when there is none to add. A
/// `464` and a `488` are left out: they were already read, as a `740`.
#[must_use]
pub fn with_links(projection: &[u8], original: &[u8]) -> Option<Vec<u8>> {
    let read = |bytes: &[u8]| {
        let parsed = RecordRef::parse(bytes, &Limits::default()).ok()?;
        Some(Record::from_ref(&parsed))
    };
    let mut original = read(original)?;
    decode(&mut original).ok()?;
    let mut projection = read(projection)?;
    let links: Vec<Field> = to_marc21(&original)
        .fields
        .into_iter()
        .filter(|field| {
            let tag = *field.tag().as_bytes();
            links::is_link(tag)
                && !matches!(&tag, b"774" | b"787")
                && !projection.fields.contains(field)
        })
        .collect();
    if links.is_empty() {
        return None;
    }
    projection.fields.extend(links);
    projection
        .fields
        .sort_by_key(|field| *field.tag().as_bytes());
    let mut out = Vec::new();
    projection.write_iso2709(&mut out).ok()?;
    Some(out)
}

/// `record`, a UTF-8 MARC21 record, as UNIMARC; fields UNIMARC has no place for are left
/// out (item 14).
#[must_use]
pub fn from_marc21(record: &Record) -> Record {
    let mut fields: Vec<Field> = shared_control(record);
    fields.extend(coded::unimarc_fields(record));
    for field in &record.fields {
        if let Field::Data {
            tag,
            indicators,
            subfields,
        } = field
            && let Some(field) = fields::to_unimarc(*tag, *indicators, subfields)
        {
            fields.push(field);
        }
    }
    fields.sort_by_key(|field| *field.tag().as_bytes());
    Record {
        leader: coded::unimarc_leader(&record.leader),
        fields,
    }
}

/// Coded fields the projection reads besides the data fields of the table.
const CODED: [&[u8; 3]; 6] = [b"100", b"101", b"102", b"105", b"106", b"801"];

/// Fields the table came to read after records had been brought without them (audit of rules,
/// BIB-11).
const READ_LATER: [&[u8; 3]; 15] = [
    b"013", b"016", b"017", b"071", b"072", b"073", b"322", b"323", b"328", b"333", b"336", b"337",
    b"461", b"462", b"463",
];

/// Adds to `out` the fields of `original`, a UTF-8 UNIMARC record, that the projection
/// does not read, so that they leave as they came (item 19). `stored` is the projection kept
/// with the record: a field that the version that made it did not read is one of them too.
pub(crate) fn keep_unread(out: &mut Record, original: &Record, stored: Option<&Record>) {
    let unread = original.fields.iter().filter(|field| match field {
        Field::Control { tag, .. } => !SHARED_CONTROL.contains(&tag.as_bytes()),
        Field::Data {
            tag,
            indicators,
            subfields,
        } => {
            !CODED.contains(&tag.as_bytes())
                && fields::to_marc21(*tag, *indicators, subfields).is_none_or(|read| {
                    READ_LATER.contains(&tag.as_bytes())
                        && stored.is_some_and(|stored| !stored.fields.contains(&read))
                })
        }
    });
    out.fields.extend(unread.cloned());
    out.fields.sort_by_key(|field| *field.tag().as_bytes());
}

fn shared_control(record: &Record) -> Vec<Field> {
    record
        .fields
        .iter()
        .filter(|field| SHARED_CONTROL.contains(&field.tag().as_bytes()))
        .cloned()
        .collect()
}
