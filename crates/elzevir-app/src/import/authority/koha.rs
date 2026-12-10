// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's standalone authorities (`auth_header`) as independent authority records, for
//! the switch (docs/specs/catalog/authority-merge.md, items 36 to 43).

use super::{ControlKey, Transport, Unit, document::forms_valid};
use crate::catalog::{AuthorityLink, NewSubject};
use crate::marc_mapping::authority_import;
use elzevir_domain::catalog::AuthorityLinkKind;
use elzevir_marc::{Field, Record, Subfield};
use std::collections::{BTreeMap, BTreeSet};

/// Most `auth_header` rows the switch reads (item 43).
pub const MAX_ROWS: usize = 200_000;
/// Most MARCXML bytes of one row (item 43).
pub const MAX_ROW_BYTES: usize = 64 * 1024;
/// Most records or see-also links in one write (item 43).
pub const BATCH: usize = 5_000;
/// The agency when neither the record's `003` nor `MARCOrgCode` names one (item 37).
pub const FALLBACK_AGENCY: &str = "Koha";

/// One row of `auth_header`, as the dump has it.
#[derive(Clone, PartialEq, Eq)]
pub struct KohaAuthorityRow {
    /// `authid`.
    pub authid: u64,
    /// `marcxml`, absent for `NULL`.
    pub xml: Option<Vec<u8>>,
}

impl std::fmt::Debug for KohaAuthorityRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The record's headings stay out of logs and panics.
        f.debug_struct("KohaAuthorityRow")
            .field("authid", &self.authid)
            .field("bytes", &self.xml.as_ref().map(Vec::len))
            .finish()
    }
}

/// Why a row stays out of the switch (item 42).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LeftOut {
    /// `marcxml` is `NULL` or empty.
    Empty,
    /// `marcxml` is larger than [`MAX_ROW_BYTES`].
    TooLarge,
    /// The MARCXML cannot be read, or holds other than one record.
    Unreadable,
    /// An earlier row has the same `authid`.
    Repeated,
    /// The record cannot be an authority: no authorized heading, a bibliographic leader,
    /// a UNIMARC record, or a heading or identifier Elzevir does not keep.
    NotAuthority(&'static str),
}

/// A `5XX` link from one record to another, by their keys (item 38).
#[derive(Clone, PartialEq, Eq)]
pub struct SeeAlso {
    /// The record the field belongs to.
    pub source: ControlKey,
    /// The field's one-based position in the source record.
    pub field: usize,
    /// The record the field names by `$9`.
    pub target: ControlKey,
    /// The field's heading.
    pub form: Option<NewSubject>,
}

/// The records the switch brings, their see-also links and what stays out.
#[derive(Default)]
pub struct KohaAuthorities {
    /// The records, in `authid` order, each with its key.
    pub units: Vec<Unit>,
    /// The `5XX` links whose `$9` names a record that moves.
    pub see_also: Vec<SeeAlso>,
    /// The `5XX` fields that name no record that moves, or need a review (item 38).
    pub see_also_left: usize,
    /// Identifiers another record claimed first, kept only in the original.
    pub identifiers_left: usize,
    /// The rows that stay out, by `authid`.
    pub left: Vec<(u64, LeftOut)>,
}

impl KohaAuthorities {
    /// Each record's key by `authid`, for following a catalog `$9` (item 39).
    #[must_use]
    pub fn keys(&self) -> BTreeMap<u64, &Unit> {
        self.units
            .iter()
            .filter_map(|unit| Some((unit.key.as_ref()?.number.parse().ok()?, unit)))
            .collect()
    }
}

/// One write of the switch's authorities, command `catalog.migrate_koha_authorities`
/// (item 43): the records first, then their see-also links, so a link may name a
/// record of a later batch.
#[derive(Clone, PartialEq, Eq)]
pub enum KohaAuthorityBatch {
    /// Up to [`BATCH`] records, each with its key.
    Records {
        /// The catalog's origin, so its `$9` links find these records (item 36).
        origin: String,
        /// The records.
        units: Vec<Unit>,
    },
    /// Up to [`BATCH`] see-also links between records already written.
    SeeAlso {
        /// The records' origin.
        origin: String,
        /// The links.
        links: Vec<SeeAlso>,
    },
}

impl KohaAuthorityBatch {
    /// How many records or links the batch writes, the only thing its audit entry keeps.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Records { units, .. } => units.len(),
            Self::SeeAlso { links, .. } => links.len(),
        }
    }

    /// Whether the batch writes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl std::fmt::Debug for KohaAuthorityBatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Headings stay out of logs: only the size.
        let name = match self {
            Self::Records { .. } => "Records",
            Self::SeeAlso { .. } => "SeeAlso",
        };
        f.debug_struct(name).field("len", &self.len()).finish()
    }
}

struct Parsed {
    authid: u64,
    record: Record,
    original: Vec<u8>,
    decoded: String,
}

/// Reads the rows into records keyed by `authid` and the agency of item 37, with their
/// `5XX` see-also links followed by `$9` (item 38).
#[must_use]
pub fn koha_authorities(rows: &[KohaAuthorityRow], org_code: Option<&str>) -> KohaAuthorities {
    let mut plan = KohaAuthorities::default();
    let default_agency = org_code
        .map(str::trim)
        .filter(|code| valid_agency(code))
        .unwrap_or(FALLBACK_AGENCY);
    let mut parsed = Vec::new();
    let mut seen = BTreeSet::new();
    let mut sorted: Vec<&KohaAuthorityRow> = rows.iter().collect();
    sorted.sort_by_key(|row| row.authid);
    for row in sorted {
        match parse(row, &mut seen) {
            Ok(record) => parsed.push(record),
            Err(why) => plan.left.push((row.authid, why)),
        }
    }
    let agencies: BTreeMap<u64, String> = parsed
        .iter()
        .map(|p| {
            (
                p.authid,
                agency(&p.record).unwrap_or(default_agency).to_owned(),
            )
        })
        .collect();
    let mut claimed = BTreeSet::new();
    for mut record in parsed {
        follow_see_also(&mut record.record, &agencies);
        let key = ControlKey {
            agency: agencies.get(&record.authid).cloned().unwrap_or_default(),
            number: record.authid.to_string(),
        };
        // Koha writes `authid` into `001`; `003` and `001` of the record are its key.
        let projected =
            authority_import::project(&record.record, record.original, 0, record.decoded);
        let mut unit = match projected {
            Ok(unit) => unit,
            Err(why) => {
                plan.left.push((record.authid, LeftOut::NotAuthority(why)));
                continue;
            }
        };
        unit.key = Some(key);
        if !forms_valid(&unit) {
            plan.left.push((
                record.authid,
                LeftOut::NotAuthority("invalid heading or identifier"),
            ));
            continue;
        }
        plan.identifiers_left += keep_unclaimed(&mut unit, &mut claimed);
        plan.units.push(unit);
    }
    let kinds: BTreeMap<ControlKey, _> = plan
        .units
        .iter()
        .filter_map(|unit| Some((unit.key.clone()?, unit.authorized.kind)))
        .collect();
    for unit in &mut plan.units {
        let Some(source) = unit.key.clone() else {
            continue;
        };
        for reference in std::mem::take(&mut unit.relations) {
            let target = reference.target.as_ref().filter(|target| {
                !reference.needs_review
                    && kinds.get(*target).is_some_and(|kind| {
                        reference
                            .form
                            .as_ref()
                            .is_none_or(|form| form.kind == *kind)
                    })
            });
            if let Some(target) = target {
                plan.see_also.push(SeeAlso {
                    source: source.clone(),
                    field: reference.field,
                    target: target.clone(),
                    form: reference.form.clone(),
                });
                unit.relations.push(reference);
            } else {
                plan.see_also_left += 1;
                unit.unprojected.push(reference.field);
            }
        }
        unit.unprojected.sort_unstable();
        unit.unprojected.dedup();
    }
    plan.left.sort_by_key(|(authid, _)| *authid);
    plan
}

fn parse(row: &KohaAuthorityRow, seen: &mut BTreeSet<u64>) -> Result<Parsed, LeftOut> {
    let xml = row
        .xml
        .as_deref()
        .filter(|xml| !xml.iter().all(u8::is_ascii_whitespace))
        .ok_or(LeftOut::Empty)?;
    if xml.len() > MAX_ROW_BYTES {
        return Err(LeftOut::TooLarge);
    }
    if !seen.insert(row.authid) {
        return Err(LeftOut::Repeated);
    }
    let mut records = Vec::new();
    let filled = filled_leader(xml);
    super::super::marc_input::visit(
        filled.as_ref(),
        Transport::Xml,
        MAX_ROW_BYTES,
        2,
        false,
        |record, original, _, decoded| {
            records.push((record, original, decoded));
            Ok(())
        },
    )
    .map_err(|_| LeftOut::Unreadable)?;
    let [(record, _, decoded)] = <[_; 1]>::try_from(records).map_err(|_| LeftOut::Unreadable)?;
    Ok(Parsed {
        authid: row.authid,
        record,
        // The evidence is the row as Koha stored it, leader included.
        original: xml.to_vec(),
        decoded,
    })
}

/// Koha writes a record without a leader with spaces where the lengths go
/// (`C4::AuthoritiesMarc::AddAuthority`: `'     nz  a22     o  4500'`), which a MARCXML
/// reader refuses; the lengths are recomputed when a record is written, so zeros stand in
/// for them while it is read.
fn filled_leader(xml: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    const OPEN: &[u8] = b"<leader>";
    let Some(start) = xml
        .windows(OPEN.len())
        .position(|w| w == OPEN)
        .map(|at| at + OPEN.len())
    else {
        return xml.into();
    };
    let closed = xml.get(start + 24..start + 26) == Some(b"</".as_slice());
    let Some(leader) = xml.get(start..start + 24).filter(|_| closed) else {
        return xml.into();
    };
    let blank = |range: std::ops::Range<usize>| {
        leader
            .get(range)
            .is_some_and(|part| part.iter().all(|b| *b == b' '))
    };
    if !blank(0..5) && !blank(12..17) {
        return xml.into();
    }
    let mut filled = xml.to_vec();
    for position in (0..5).chain(12..17) {
        if let Some(byte) = filled.get_mut(start + position)
            && *byte == b' '
        {
            *byte = b'0';
        }
    }
    filled.into()
}

fn valid_agency(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 256
        && !code.contains(['(', ')'])
        && !code.chars().any(char::is_control)
}

/// The record's `003`, when it is one Elzevir can key a record with.
fn agency(record: &Record) -> Option<&str> {
    record.fields.iter().find_map(|field| match field {
        Field::Control { tag, value } if tag.as_bytes() == b"003" => std::str::from_utf8(value)
            .ok()
            .map(str::trim)
            .filter(|code| valid_agency(code)),
        _ => None,
    })
}

/// Turns each `5XX` `$9` that names a record read into the `$0` the authority import
/// follows, and drops the other `$9`s, which only Koha reads (item 38).
fn follow_see_also(record: &mut Record, agencies: &BTreeMap<u64, String>) {
    for field in &mut record.fields {
        let Field::Data { tag, subfields, .. } = field else {
            continue;
        };
        if tag.as_bytes().first() != Some(&b'5') || !subfields.iter().any(|s| s.code == b'9') {
            continue;
        }
        let targets: Vec<u64> = subfields
            .iter()
            .filter(|s| s.code == b'9')
            .filter_map(|s| std::str::from_utf8(&s.value).ok()?.trim().parse().ok())
            .collect();
        subfields.retain(|s| s.code != b'9');
        if let ([target], false) = (targets.as_slice(), subfields.iter().any(|s| s.code == b'0'))
            && let Some(agency) = agencies.get(target)
        {
            subfields.push(Subfield {
                code: b'0',
                value: format!("({agency}){target}").into_bytes(),
            });
        }
    }
}

/// Drops from the authorized form the identifiers an earlier record claimed, so one
/// identifier names one record (`authority_identifiers`); the original keeps them.
fn keep_unclaimed(unit: &mut Unit, claimed: &mut BTreeSet<(AuthorityLinkKind, String)>) -> usize {
    let before = unit.authorized.identifiers.len();
    let own = unit.key.as_ref().map(|key| AuthorityLink {
        kind: AuthorityLinkKind::AuthorityRecord,
        value: format!("({}){}", key.agency, key.number),
    });
    unit.authorized
        .identifiers
        .retain(|link| claimed.insert((link.kind, link.value.clone())));
    if let Some(own) = own {
        claimed.insert((own.kind, own.value));
    }
    before - unit.authorized.identifiers.len()
}

#[cfg(test)]
#[path = "koha_tests.rs"]
mod tests;
