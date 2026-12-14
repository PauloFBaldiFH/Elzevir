// SPDX-License-Identifier: GPL-3.0-or-later
//! The summary holdings of an Instance's subscriptions as the staff's MARC21 exports write
//! them, derived at the boundary and never stored in the record
//! (docs/specs/serials/history-and-alerts.md, item 32): one `852` and one `866` per
//! subscription with a received list, linked by `$8`.

use elzevir_domain::catalog::BranchId;
use elzevir_marc::{Field, Record, Subfield, Tag};

use crate::subscriptions::SubscriptionId;

/// What one subscription holds, as its `852` and `866` say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldingsSummary {
    /// The subscription, which names the summary's `bf:Item` in the RDF export.
    pub subscription: SubscriptionId,
    /// The subscription's branch, the RDF export's `bf:heldBy`.
    pub branch_id: BranchId,
    /// The branch's name (`852 $b`).
    pub branch: String,
    /// The shelving place's name (`852 $c`).
    pub shelving: Option<String>,
    /// The call number (`852 $h`).
    pub call_number: Option<String>,
    /// The received list, never empty (`866 $a`).
    pub received: String,
    /// The history's public note (`866 $z`).
    pub public_note: Option<String>,
    /// The history's staff note (`866 $x`).
    pub staff_note: Option<String>,
}

const LOCATION: [u8; 3] = *b"852";
const TEXTUAL: [u8; 3] = *b"866";

/// Puts one `852` and one `866` per summary in `record`, each after the fields of its tag
/// already there, linked by `$8`: `852 $8 n` and `866 $8 n.1`. The numbers go on after the
/// highest link number the record's holdings fields already use (`852` and `863` to
/// `868`), so a record that keeps holdings of its own never shares one.
pub(super) fn place_holdings(record: &mut Record, summaries: &[HoldingsSummary]) {
    let mut link = highest_link(record);
    for summary in summaries {
        link = link.saturating_add(1);
        let mut location = vec![
            subfield(b'8', &link.to_string()),
            subfield(b'b', &summary.branch),
        ];
        location.extend(summary.shelving.as_deref().map(|name| subfield(b'c', name)));
        location.extend(
            summary
                .call_number
                .as_deref()
                .map(|call| subfield(b'h', call)),
        );
        insert(record, LOCATION, *b"  ", location);
        let mut textual = vec![
            subfield(b'8', &format!("{link}.1")),
            subfield(b'a', &summary.received),
        ];
        textual.extend(
            summary
                .public_note
                .as_deref()
                .map(|note| subfield(b'z', note)),
        );
        textual.extend(
            summary
                .staff_note
                .as_deref()
                .map(|note| subfield(b'x', note)),
        );
        insert(record, TEXTUAL, *b" 0", textual);
    }
}

/// The highest link number (the digits before the first `.` of `$8`) of the record's
/// `852` and `863` to `868` fields; 0 when none has one.
fn highest_link(record: &Record) -> u32 {
    record
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data { tag, subfields, .. } if is_holdings(*tag.as_bytes()) => Some(subfields),
            _ => None,
        })
        .flatten()
        .filter(|subfield| subfield.code == b'8')
        .filter_map(|subfield| {
            let value = std::str::from_utf8(&subfield.value).ok()?;
            value.split('.').next()?.parse::<u32>().ok()
        })
        .max()
        .unwrap_or(0)
}

fn is_holdings(tag: [u8; 3]) -> bool {
    tag == LOCATION || (tag >= *b"863" && tag <= *b"868")
}

/// `subfields` as a field of `tag`, after the fields of `tag` and before the first of a
/// higher tag.
fn insert(record: &mut Record, tag: [u8; 3], indicators: [u8; 2], subfields: Vec<Subfield>) {
    let at = record
        .fields
        .iter()
        .position(|present| *present.tag().as_bytes() > tag)
        .unwrap_or(record.fields.len());
    record.fields.insert(
        at,
        Field::Data {
            tag: Tag::new(tag),
            indicators,
            subfields,
        },
    );
}

fn subfield(code: u8, value: &str) -> Subfield {
    Subfield {
        code,
        value: value.as_bytes().to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
        Field::Data {
            tag: Tag::new(tag),
            indicators,
            subfields: subfields
                .iter()
                .map(|(code, value)| subfield(*code, value))
                .collect(),
        }
    }

    fn summary(branch: &str, received: &str) -> HoldingsSummary {
        HoldingsSummary {
            subscription: SubscriptionId(1),
            branch_id: BranchId(1),
            branch: branch.to_owned(),
            shelving: None,
            call_number: None,
            received: received.to_owned(),
            public_note: None,
            staff_note: None,
        }
    }

    #[test]
    fn each_subscription_gets_a_linked_pair_in_tag_order() {
        let mut record = Record {
            leader: *b"00000nas a2200000 a 4500",
            fields: vec![
                data(*b"245", *b"00", &[(b'a', "Revista")]),
                data(*b"952", *b"  ", &[(b'p', "1")]),
            ],
        };
        let full = HoldingsSummary {
            shelving: Some("Hemeroteca".to_owned()),
            call_number: Some("050 R454".to_owned()),
            public_note: Some("Falta o n. 3".to_owned()),
            staff_note: Some("Doacao".to_owned()),
            ..summary("Central", "No. 1; No. 2")
        };
        place_holdings(&mut record, &[full, summary("Anexo", "v. 1")]);
        assert_eq!(
            record.fields,
            [
                data(*b"245", *b"00", &[(b'a', "Revista")]),
                data(
                    *b"852",
                    *b"  ",
                    &[
                        (b'8', "1"),
                        (b'b', "Central"),
                        (b'c', "Hemeroteca"),
                        (b'h', "050 R454")
                    ]
                ),
                data(*b"852", *b"  ", &[(b'8', "2"), (b'b', "Anexo")]),
                data(
                    *b"866",
                    *b" 0",
                    &[
                        (b'8', "1.1"),
                        (b'a', "No. 1; No. 2"),
                        (b'z', "Falta o n. 3"),
                        (b'x', "Doacao")
                    ]
                ),
                data(*b"866", *b" 0", &[(b'8', "2.1"), (b'a', "v. 1")]),
                data(*b"952", *b"  ", &[(b'p', "1")]),
            ]
        );
    }

    #[test]
    fn the_links_go_on_after_the_record_s_own_holdings() {
        let mut record = Record {
            leader: *b"00000nas a2200000 a 4500",
            fields: vec![
                data(*b"852", *b"  ", &[(b'8', "3"), (b'b', "Antiga")]),
                data(
                    *b"856",
                    *b"40",
                    &[(b'8', "9"), (b'u', "https://example.org")],
                ),
                data(*b"866", *b" 0", &[(b'8', "3.1"), (b'a', "1990-1999")]),
            ],
        };
        place_holdings(&mut record, &[summary("Central", "No. 1")]);
        let links: Vec<(&[u8], Vec<u8>)> = record
            .fields
            .iter()
            .filter_map(|field| match field {
                Field::Data { tag, subfields, .. } => Some((
                    &tag.as_bytes()[..],
                    subfields.first().unwrap().value.clone(),
                )),
                Field::Control { .. } => None,
            })
            .collect();
        assert_eq!(
            links,
            [
                (&b"852"[..], b"3".to_vec()),
                (&b"852"[..], b"4".to_vec()),
                (&b"856"[..], b"9".to_vec()),
                (&b"866"[..], b"3.1".to_vec()),
                (&b"866"[..], b"4.1".to_vec()),
            ]
        );
    }
}
