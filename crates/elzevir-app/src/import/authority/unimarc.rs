// SPDX-License-Identifier: GPL-3.0-or-later
//! UNIMARC Authorities, authorized access points (2XX), variants (4XX) and related access points (5XX).
use super::{
    ControlKey, MAX_BYTES, MAX_RECORDS, Prepared, Reference, Transport, Unit, with_unfollowed,
};
use crate::{
    catalog::{NamePart, NewSubject},
    import::marc_input,
};
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{NamePartKind, SubjectKind};
use elzevir_marc::{Field, Record, Subfield};
use std::io::BufRead;

fn text(value: &[u8]) -> Result<&str, &'static str> {
    std::str::from_utf8(value)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or("invalid or empty authority value")
}

/// What the target of a `5XX` is to its record, by its tracing control (`$5`): `g` for a
/// broader term and `h` for a narrower one, when it says nothing else.
fn direction(subfields: &[Subfield]) -> Option<AuthorityRelation> {
    let mut controls = subfields.iter().filter(|s| s.code == b'5');
    let (Some(control), None) = (controls.next(), controls.next()) else {
        return None;
    };
    match control.value.trim_ascii() {
        b"g" => Some(AuthorityRelation::Broader),
        b"h" => Some(AuthorityRelation::Narrower),
        _ => None,
    }
}

fn form(
    tag: [u8; 3],
    indicators: [u8; 2],
    fields: &[Subfield],
    directed: bool,
) -> Result<(NewSubject, bool), &'static str> {
    let kind = match (tag[1], tag[2]) {
        (b'0', b'0') => SubjectKind::Person,
        (b'1', b'0') => match indicators[0] {
            b'0' => SubjectKind::Organization,
            b'1' => SubjectKind::Meeting,
            _ => return Err("ambiguous corporate or meeting heading"),
        },
        (b'1', b'5') => SubjectKind::Place,
        (b'2', b'0') => SubjectKind::Family,
        (b'3', b'0') => SubjectKind::Title,
        (b'5', b'0') => SubjectKind::Topic,
        _ => return Err("unsupported UNIMARC authority access point"),
    };
    let mut names = fields.iter().filter(|s| s.code == b'a');
    let mut heading = text(&names.next().ok_or("missing entry element")?.value)?.to_owned();
    if names.next().is_some() {
        return Err("repeated entry element");
    }
    let mut parts = Vec::new();
    let mut subdivisions = Vec::new();
    let mut additional = false;
    for field in fields.iter().filter(|s| s.code != b'a') {
        if heading.len() > 4 * crate::authorities::MAX_HEADING {
            return Err("authority heading exceeds native limit");
        }
        let part = match (kind, field.code) {
            (SubjectKind::Person, b'b') if subdivisions.is_empty() => {
                heading.push_str(", ");
                heading.push_str(text(&field.value)?);
                continue;
            }
            (SubjectKind::Person, b'c') => Some(NamePartKind::TermsOfAddress),
            (SubjectKind::Person, b'd') => Some(NamePartKind::Numeration),
            (SubjectKind::Person, b'f') => Some(NamePartKind::Date),
            (SubjectKind::Person, b'g') => Some(NamePartKind::FullerForm),
            (SubjectKind::Organization | SubjectKind::Meeting, b'b') => {
                Some(NamePartKind::Subordinate)
            }
            _ => None,
        };
        if let Some(kind) = part {
            if !subdivisions.is_empty() {
                return Err("name element follows a subdivision");
            }
            heading.push(' ');
            parts.push(NamePart {
                kind,
                start: heading.chars().count(),
            });
            heading.push_str(text(&field.value)?);
        } else {
            let sub = match field.code {
                b'x' => SubjectKind::Topic,
                b'y' => SubjectKind::Place,
                b'z' => SubjectKind::Temporal,
                b'j' => SubjectKind::GenreForm,
                b'3' if tag[0] == b'5' => continue,
                b'5' if directed => continue,
                _ => {
                    additional = true;
                    continue;
                }
            };
            subdivisions.push(sub);
            heading.push_str(" -- ");
            heading.push_str(text(&field.value)?);
        }
    }
    Ok((
        NewSubject {
            kind,
            heading,
            thesaurus: None,
            uncontrolled: false,
            subdivisions,
            name_parts: parts,
            identifiers: Vec::new(),
            authority: None,
        },
        additional,
    ))
}

/// The record a reference names in `$3`, and whether it names another besides.
fn linked(
    subfields: &[Subfield],
    agency: &str,
) -> Result<(Option<ControlKey>, bool), &'static str> {
    let mut ids = subfields.iter().filter(|s| s.code == b'3');
    let target = ids
        .next()
        .map(|s| text(&s.value))
        .transpose()?
        .map(|number| ControlKey {
            agency: agency.into(),
            number: number.into(),
        });
    Ok((target, ids.next().is_some()))
}

fn project(
    record: &Record,
    agency: &str,
    original: Vec<u8>,
    offset: u64,
    decoded: String,
) -> Result<Unit, &'static str> {
    if record.leader[6] != b'x' {
        return Err("expected UNIMARC authority entry leader");
    }
    let mut key = None;
    let mut authorized = None;
    let mut variants = Vec::new();
    let mut relations = Vec::new();
    let mut sources = Vec::new();
    let mut unprojected = Vec::new();
    for (field, position) in record.fields.iter().zip(1..) {
        let tag = field.tag();
        let t = tag.as_bytes();
        match field {
            Field::Control { value, .. } if t == b"001" => {
                let id = text(value)?;
                if id.chars().any(char::is_control)
                    || id.len() > 256
                    || key
                        .replace(ControlKey {
                            agency: agency.into(),
                            number: id.into(),
                        })
                        .is_some()
                {
                    return Err("invalid UNIMARC control");
                }
            }
            Field::Data {
                indicators,
                subfields,
                ..
            } if matches!(t[0], b'2' | b'4' | b'5') => {
                let relation = direction(subfields).filter(|_| t[0] == b'5');
                let (value, additional) = form(*t, *indicators, subfields, relation.is_some())?;
                if additional || indicators.iter().any(|i| *i != b' ') {
                    unprojected.push(position);
                }
                match t[0] {
                    b'2' => {
                        if authorized.replace(value).is_some() {
                            return Err("multiple preferred access points");
                        }
                    }
                    b'4' => variants.push(value),
                    _ => {
                        let (target, several) = linked(subfields, agency)?;
                        relations.push(Reference {
                            form: Some(value),
                            target,
                            field: position,
                            needs_review: additional || several,
                            relation: relation.unwrap_or_default(),
                        });
                    }
                }
            }
            Field::Data { subfields, .. } if t == b"810" => {
                for sf in subfields.iter().filter(|s| s.code == b'a') {
                    sources.push(text(&sf.value)?.into());
                }
                if subfields.is_empty() || subfields.iter().any(|s| s.code != b'a') {
                    unprojected.push(position);
                }
            }
            Field::Data {
                indicators,
                subfields,
                ..
            } if t == b"801" && indicators[1] == b'0' => {
                for sf in subfields.iter().filter(|s| s.code == b'b') {
                    if text(&sf.value)? != agency {
                        return Err("issuing agency differs from approved scope");
                    }
                }
                unprojected.push(position);
            }
            _ => unprojected.push(position),
        }
    }
    let authorized = authorized.ok_or("missing authorized access point")?;
    Ok(Unit {
        key,
        compound: !authorized.subdivisions.is_empty(),
        authorized,
        variants,
        identifiers: Vec::new(),
        heading_use: None,
        facts: Vec::new(),
        notes: Vec::new(),
        unprojected: with_unfollowed(unprojected, &relations),
        relations,
        sources,
        original,
        offset,
        decoded,
    })
}

pub(super) fn read(
    input: impl BufRead,
    transport: Transport,
    agency: &str,
) -> Result<Prepared, String> {
    let mut batch = Prepared::default();
    marc_input::visit(
        input,
        transport,
        MAX_BYTES,
        MAX_RECORDS,
        true,
        |r, original, offset, decoded| {
            if batch.units.len() >= MAX_RECORDS {
                return Err("authority record limit exceeded".into());
            }
            batch.units.push(
                project(&r, agency, original, offset, decoded).map_err(|e| {
                    format!("record {} at byte {offset}: {e}", batch.units.len() + 1)
                })?,
            );
            Ok(())
        },
    )?;
    Ok(batch)
}
