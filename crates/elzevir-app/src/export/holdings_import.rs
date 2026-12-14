// SPDX-License-Identifier: GPL-3.0-or-later
//! The summary holdings an imported record brings, as the staff's MARC21 exports write
//! them (docs/specs/serials/history-and-alerts.md, item 32): an `852` and an `866` linked
//! by `$8`, which the import attaches to a subscription of the same branch and Instance.

use elzevir_marc::{Field, Record, Subfield};

/// One `852`/`866` pair of a record, as the export writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedSummary {
    /// The link number, `852 $8`.
    pub link: u32,
    /// The branch's name (`852 $b`).
    pub branch: String,
    /// The shelving place's name (`852 $c`).
    pub shelving: Option<String>,
    /// The call number (`852 $h`).
    pub call_number: Option<String>,
    /// The received list (`866 $a`).
    pub received: String,
    /// The public note (`866 $z`).
    pub public_note: Option<String>,
    /// The staff note (`866 $x`).
    pub staff_note: Option<String>,
}

/// The pairs of `record` that say no more than a subscription's summary holdings, in
/// record order: an `852` with a whole link number, a `$b` and nothing but `$c` and `$h`
/// besides, and one other holdings field (`863` to `868`) of that link, an `866` with an
/// `$a` and nothing but `$z` and `$x` besides. Each subfield at most once. Any other
/// holdings field is the record's own and stays where it is.
#[must_use]
pub fn recorded_summaries(record: &Record) -> Vec<RecordedSummary> {
    record
        .fields
        .iter()
        .filter_map(location)
        .filter_map(|(link, location)| {
            let linked = record
                .fields
                .iter()
                .filter(|field| link_of(field).is_some_and(|(number, _)| number == link))
                .collect::<Vec<_>>();
            // This `852` and one other field: a second `852` is no `866`.
            let [first, second] = linked.as_slice() else {
                return None;
            };
            let textual = if first.tag().as_bytes() == b"852" {
                second
            } else {
                first
            };
            let textual = codes(textual, *b"866", b"8azx")?;
            let (_, part) = link_of_codes(&textual)?;
            part.is_some().then_some(())?;
            Some(RecordedSummary {
                link,
                branch: value(&location, b'b')?,
                shelving: value(&location, b'c'),
                call_number: value(&location, b'h'),
                received: value(&textual, b'a')?,
                public_note: value(&textual, b'z'),
                staff_note: value(&textual, b'x'),
            })
        })
        .collect()
}

/// `record` without the holdings fields (`852` and `863` to `868`) of the link numbers
/// `links`.
pub fn remove_summaries(record: &mut Record, links: &[u32]) {
    record
        .fields
        .retain(|field| link_of(field).is_none_or(|(number, _)| !links.contains(&number)));
}

/// The link number and subfields of an `852` that holds only `$8` (a whole number), `$b`,
/// `$c` and `$h`.
fn location(field: &Field) -> Option<(u32, Vec<(u8, String)>)> {
    let subfields = codes(field, *b"852", b"8bch")?;
    match link_of_codes(&subfields)? {
        (link, None) => Some((link, subfields)),
        (_, Some(_)) => None,
    }
}

/// The subfields of `field` when it is a data field of `tag` whose subfields are each of
/// `allowed`, each at most once, and all UTF-8.
fn codes(field: &Field, tag: [u8; 3], allowed: &[u8]) -> Option<Vec<(u8, String)>> {
    let Field::Data {
        tag: present,
        subfields,
        ..
    } = field
    else {
        return None;
    };
    if *present.as_bytes() != tag {
        return None;
    }
    let mut seen = Vec::with_capacity(subfields.len());
    for Subfield { code, value } in subfields {
        if !allowed.contains(code) || seen.iter().any(|(known, _)| known == code) {
            return None;
        }
        seen.push((*code, String::from_utf8(value.clone()).ok()?));
    }
    Some(seen)
}

/// The link number of a holdings field (`852` or `863` to `868`) and the part after the
/// `.` of its `$8`, when it has one `$8` that starts with a whole number.
fn link_of(field: &Field) -> Option<(u32, Option<String>)> {
    let Field::Data { tag, subfields, .. } = field else {
        return None;
    };
    let tag = *tag.as_bytes();
    if !(tag == *b"852" || (*b"863"..=*b"868").contains(&tag)) {
        return None;
    }
    let mut links = subfields.iter().filter(|subfield| subfield.code == b'8');
    let (Some(link), None) = (links.next(), links.next()) else {
        return None;
    };
    split_link(std::str::from_utf8(&link.value).ok()?)
}

fn link_of_codes(subfields: &[(u8, String)]) -> Option<(u32, Option<String>)> {
    split_link(&value(subfields, b'8')?)
}

/// `n` or `n.part` as the number `n` and the part.
fn split_link(text: &str) -> Option<(u32, Option<String>)> {
    match text.split_once('.') {
        Some((number, part)) => Some((number.parse().ok()?, Some(part.to_owned()))),
        None => Some((text.parse().ok()?, None)),
    }
}

/// The text of subfield `code`, none when absent or blank.
fn value(subfields: &[(u8, String)], code: u8) -> Option<String> {
    subfields
        .iter()
        .find(|(present, _)| *present == code)
        .map(|(_, text)| text.trim())
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use elzevir_marc::Tag;

    use super::*;

    fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
        Field::Data {
            tag: Tag::new(tag),
            indicators: *b"  ",
            subfields: subfields
                .iter()
                .map(|(code, value)| Subfield {
                    code: *code,
                    value: value.as_bytes().to_vec(),
                })
                .collect(),
        }
    }

    fn record(fields: Vec<Field>) -> Record {
        Record {
            leader: *b"00000nas a2200000 a 4500",
            fields,
        }
    }

    #[test]
    fn a_pair_written_by_the_export_is_read_back() {
        let record = record(vec![
            data(*b"245", &[(b'a', "Revista")]),
            data(
                *b"852",
                &[
                    (b'8', "1"),
                    (b'b', "Central"),
                    (b'c', "Hemeroteca"),
                    (b'h', "050"),
                ],
            ),
            data(*b"852", &[(b'8', "2"), (b'b', "Bairro")]),
            data(
                *b"866",
                &[
                    (b'8', "1.1"),
                    (b'a', "No. 1"),
                    (b'z', "Falta"),
                    (b'x', "Doacao"),
                ],
            ),
            data(*b"866", &[(b'8', "2.1"), (b'a', "v. 1")]),
        ]);
        assert_eq!(
            recorded_summaries(&record),
            [
                RecordedSummary {
                    link: 1,
                    branch: "Central".to_owned(),
                    shelving: Some("Hemeroteca".to_owned()),
                    call_number: Some("050".to_owned()),
                    received: "No. 1".to_owned(),
                    public_note: Some("Falta".to_owned()),
                    staff_note: Some("Doacao".to_owned()),
                },
                RecordedSummary {
                    link: 2,
                    branch: "Bairro".to_owned(),
                    shelving: None,
                    call_number: None,
                    received: "v. 1".to_owned(),
                    public_note: None,
                    staff_note: None,
                },
            ]
        );
    }

    #[test]
    fn holdings_that_say_more_than_a_summary_are_the_record_s_own() {
        let record = record(vec![
            // Another subfield in the 852.
            data(*b"852", &[(b'8', "1"), (b'b', "Central"), (b'j', "123")]),
            data(*b"866", &[(b'8', "1.1"), (b'a', "No. 1")]),
            // Two textual fields for one link.
            data(*b"852", &[(b'8', "2"), (b'b', "Central")]),
            data(*b"866", &[(b'8', "2.1"), (b'a', "No. 1")]),
            data(*b"866", &[(b'8', "2.2"), (b'a', "No. 2")]),
            // A captions field, not a textual one.
            data(*b"852", &[(b'8', "3"), (b'b', "Central")]),
            data(*b"863", &[(b'8', "3.1"), (b'a', "1")]),
            // No branch, no received list, no link.
            data(*b"852", &[(b'8', "4")]),
            data(*b"866", &[(b'8', "4.1"), (b'a', "No. 1")]),
            data(*b"852", &[(b'8', "5"), (b'b', "Central")]),
            data(*b"866", &[(b'8', "5.1"), (b'z', "Nota")]),
            data(*b"852", &[(b'b', "Central")]),
            data(*b"866", &[(b'a', "No. 1")]),
            // A repeated subfield.
            data(*b"852", &[(b'8', "6"), (b'b', "Central"), (b'b', "Anexo")]),
            data(*b"866", &[(b'8', "6.1"), (b'a', "No. 1")]),
        ]);
        assert_eq!(recorded_summaries(&record), []);
    }

    #[test]
    fn removing_a_link_leaves_the_other_fields() {
        let mut record = record(vec![
            data(*b"852", &[(b'8', "1"), (b'b', "Central")]),
            data(*b"852", &[(b'8', "2"), (b'b', "Bairro")]),
            data(*b"856", &[(b'u', "https://example.org")]),
            data(*b"866", &[(b'8', "1.1"), (b'a', "No. 1")]),
            data(*b"866", &[(b'8', "2.1"), (b'a', "v. 1")]),
        ]);
        remove_summaries(&mut record, &[1]);
        let left: Vec<_> = record
            .fields
            .iter()
            .map(|field| link_of(field).map(|(number, _)| number))
            .collect();
        assert_eq!(left, [Some(2), None, Some(2)]);
    }
}
