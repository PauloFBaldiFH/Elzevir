// SPDX-License-Identifier: GPL-3.0-or-later
//! Private, source-independent authority candidates and reconciliation evidence.
use crate::author_facts::Fact;
use crate::catalog::{AuthorityLink, NewSubject};
use crate::marc_mapping::authority_import;
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::AuthorityLinkKind;
use elzevir_domain::heading_use::HeadingUse;
use elzevir_marc::Record;
use serde::Serialize;
mod document;
pub mod koha;
pub mod koha_headings;
mod table;
mod unimarc;
pub use document::{Command, Document, Plan, digest, document, document_from_reader, single};
use std::{collections::BTreeMap, io::BufRead};

/// Maximum input bytes per independent review. Includes markup and record separators.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Maximum authority records per independent review.
pub const MAX_RECORDS: usize = 8192;

/// A control number within its agency. The enclosing source set supplies the installation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct ControlKey {
    /// Issuing agency.
    pub agency: String,
    /// Local record number, retaining leading zeroes.
    pub number: String,
}

impl ControlKey {
    /// `(agency)number`, as a `$0` names a record.
    #[must_use]
    pub fn qualified(&self) -> String {
        format!("({}){}", self.agency, self.number)
    }
}

/// A directed reference. Control information with unqualified semantics requires review.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Reference {
    /// Target heading, type and ordered identifiers observed in the original.
    pub form: Option<NewSubject>,
    /// Qualified target record when the source identifies exactly one.
    pub target: Option<ControlKey>,
    /// One-based field position in the preserved record.
    pub field: usize,
    /// The source encodes additional semantics requiring separate review.
    pub needs_review: bool,
    /// What the target is to the record. Not part of what is serialized: the fingerprint
    /// of a record is that of before it was read ([`Reference::as_first_read`]).
    #[serde(skip)]
    pub relation: AuthorityRelation,
}

/// An identifier a record gives its authority in a field of its own (`024`, `035`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identified {
    /// One-based field position in the preserved record.
    pub field: usize,
    /// The identifier.
    pub link: AuthorityLink,
}

/// An authority candidate with its native semantic forms and a private original.
#[derive(Clone, PartialEq, Eq)]
pub struct Unit {
    /// Unique control key when present.
    pub key: Option<ControlKey>,
    /// Authorized form with native components and typed identifiers.
    pub authorized: NewSubject,
    /// The authorized access point includes subject subdivisions or a name-title combination.
    pub compound: bool,
    /// All variant forms in source order.
    pub variants: Vec<NewSubject>,
    /// Directed links including unresolved ones.
    pub relations: Vec<Reference>,
    /// Source citations in order, private during review.
    pub sources: Vec<String>,
    /// The identifiers of its `024` and `035` fields, in source order
    /// (docs/specs/catalog/authority-export.md, items 31 to 35).
    pub identifiers: Vec<Identified>,
    /// The uses its heading is appropriate for, when the record says
    /// (docs/specs/catalog/authorities.md, item 81).
    pub heading_use: Option<HeadingUse>,
    /// What it says of a person or an organization, each with the one-based position of its
    /// field (item 85 of the same).
    pub facts: Vec<(usize, Fact)>,
    /// Its notes, each with the one-based position of its field (item 116 of the same).
    pub notes: Vec<(usize, crate::authority_page::AuthorityNote)>,
    /// One-based positions with additional unprojected information.
    pub unprojected: Vec<usize>,
    /// Original byte position.
    pub offset: u64,
    /// Exact original record, before normalization or decoding.
    pub original: Vec<u8>,
    /// Encoding selected by the reader.
    pub decoded: String,
}

impl Unit {
    /// The identifiers its fields add to those of its authorized form, each once and
    /// without the key that already names the record.
    #[must_use]
    pub fn further_identifiers(&self) -> Vec<&AuthorityLink> {
        let own = self.key.as_ref().map(ControlKey::qualified);
        let mut further: Vec<&AuthorityLink> = Vec::new();
        for Identified { link, .. } in &self.identifiers {
            let key = link.kind == AuthorityLinkKind::AuthorityRecord
                && own.as_deref() == Some(link.value.as_str());
            if !key && !self.authorized.identifiers.contains(link) && !further.contains(&link) {
                further.push(link);
            }
        }
        further
    }
}

impl Reference {
    /// The reference as it was before broader and narrower were told apart: a relation with
    /// a qualifier, for review. A record imported then is still recognized as unchanged.
    #[must_use]
    pub fn as_first_read(&self) -> Self {
        Self {
            needs_review: self.needs_review || self.relation != AuthorityRelation::Related,
            ..self.clone()
        }
    }

    /// The record this reference leads to, when the source names exactly one and says
    /// nothing about the relation that Elzevir does not interpret. The others stay in the
    /// original only (docs/specs/catalog/authority-export.md, item 16).
    #[must_use]
    pub fn followed(&self) -> Option<&ControlKey> {
        self.target.as_ref().filter(|_| !self.needs_review)
    }
}

/// The fields not projected with the "see also" references that are not followed, which
/// stay in the original only (docs/specs/catalog/authority-export.md, item 16).
pub(crate) fn with_unfollowed(mut unprojected: Vec<usize>, links: &[Reference]) -> Vec<usize> {
    let left = links.iter().filter(|link| link.followed().is_none());
    unprojected.extend(left.map(|link| link.field));
    unprojected.sort_unstable();
    unprojected.dedup();
    unprojected
}

/// A bounded, private review. Only the counts can be serialized for reporting.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Prepared {
    /// Candidates in original order.
    pub units: Vec<Unit>,
}

/// Reconciled counts. No names, control numbers, notes or source values.
#[derive(Default, Serialize)]
pub struct Inventory {
    /// Total records.
    pub records: usize,
    /// Records missing a qualified control key.
    pub unqualified: usize,
    /// Records claiming a duplicate key, including the first claim.
    pub conflicting_records: usize,
    /// All variants, including repeated forms.
    pub variants: usize,
    /// Directed references with a unique source and target and compatible types.
    pub resolved: usize,
    /// Directed references requiring review.
    pub pending: usize,
    /// Fields with content awaiting projection.
    pub unprojected_fields: usize,
}

impl Prepared {
    /// Resolve only unique, class-compatible references within this installation.
    #[must_use]
    pub fn inventory(&self) -> Inventory {
        let mut claims = BTreeMap::new();
        for unit in &self.units {
            if let Some(key) = &unit.key {
                claims
                    .entry(key)
                    .and_modify(|target| *target = None)
                    .or_insert(Some(unit));
            }
        }
        let mut inventory = Inventory {
            records: self.units.len(),
            ..Inventory::default()
        };
        for unit in &self.units {
            let source = unit
                .key
                .as_ref()
                .and_then(|k| claims.get(k))
                .copied()
                .flatten();
            if unit.key.is_none() {
                inventory.unqualified += 1;
            } else if source.is_none() {
                inventory.conflicting_records += 1;
            }
            inventory.variants += unit.variants.len();
            inventory.unprojected_fields += unit.unprojected.len();
            for link in &unit.relations {
                let target = link
                    .target
                    .as_ref()
                    .and_then(|k| claims.get(k))
                    .copied()
                    .flatten();
                if source.is_some()
                    && !link.needs_review
                    && target.is_some_and(|t| {
                        link.form
                            .as_ref()
                            .is_none_or(|form| t.authorized.kind == form.kind)
                    })
                {
                    inventory.resolved += 1;
                } else {
                    inventory.pending += 1;
                }
            }
        }
        inventory
    }
}

pub use super::marc_input::Transport;

/// The MARC21 record of a stored original, decoded to UTF-8, read as `mapping` (the plan
/// its evidence keeps) says it was; `None` when it came from UNIMARC or a table
/// (docs/specs/catalog/authority-export.md, items 11 and 13).
/// # Errors
/// An unknown mapping, or bytes that do not hold exactly one record.
pub fn original_record(mapping: &str, original: &[u8]) -> Result<Option<Record>, String> {
    #[derive(serde::Deserialize)]
    struct Mapping {
        reader: String,
    }
    let mapping: Mapping =
        serde_json::from_str(mapping).map_err(|_| "unknown authority mapping")?;
    let framed;
    let (transport, bytes) = match mapping.reader.as_str() {
        "unimarc" | "table" => return Ok(None),
        "iso" => (Transport::Iso, original),
        "mrk" => (Transport::Mnemonic, original),
        "marcxml" | "copy_marcxml" | "mariadb_marcxml" | "koha_auth_header" => {
            framed = with_namespace(original);
            (Transport::Xml, framed.as_slice())
        }
        _ => return Err("unknown authority mapping".into()),
    };
    let mut found = Vec::new();
    super::marc_input::visit(bytes, transport, MAX_BYTES, 2, false, |record, _, _, _| {
        found.push(record);
        Ok(())
    })?;
    let [record] = <[Record; 1]>::try_from(found).map_err(|_| "expected one authority record")?;
    Ok(Some(record))
}

/// A `<record>` cut from its collection declares no namespace of its own: put it in a
/// collection that declares MARC21's under the prefix the element has. A whole document,
/// with its declaration, is read as it is.
fn with_namespace(original: &[u8]) -> Vec<u8> {
    let start = original.trim_ascii_start();
    if start.starts_with(b"<?") || !start.starts_with(b"<") {
        return original.to_vec();
    }
    let name: Vec<u8> = start
        .iter()
        .skip(1)
        .take_while(|b| !b.is_ascii_whitespace() && !matches!(b, b'>' | b'/'))
        .copied()
        .collect();
    let prefix = name
        .iter()
        .position(|b| *b == b':')
        .and_then(|at| name.get(..at))
        .and_then(|prefix| std::str::from_utf8(prefix).ok());
    let namespace = "http://www.loc.gov/MARC21/slim";
    let (open, close) = match prefix {
        Some(prefix) => (
            format!("<{prefix}:collection xmlns:{prefix}=\"{namespace}\">"),
            format!("</{prefix}:collection>"),
        ),
        None => (
            format!("<collection xmlns=\"{namespace}\">"),
            "</collection>".to_owned(),
        ),
    };
    [open.as_bytes(), original, close.as_bytes()].concat()
}
/// Read a complete authority member. Partial reads never yield a prepared result.
/// # Errors
/// Refuses records of the wrong class, ambiguous families, structural failures and limits.
pub fn read(input: impl BufRead, transport: Transport) -> Result<Prepared, String> {
    let mut batch = Prepared::default();
    let mut append = |record: Record, original: Vec<u8>, offset: u64, decoded: String| {
        if batch.units.len() >= MAX_RECORDS {
            return Err("authority record limit exceeded".to_owned());
        }
        batch.units.push(
            authority_import::project(&record, original, offset, decoded).map_err(|why| {
                format!(
                    "authority record {} at byte {offset}: {why}",
                    batch.units.len() + 1
                )
            })?,
        );
        Ok(())
    };
    super::marc_input::visit(input, transport, MAX_BYTES, MAX_RECORDS, false, &mut append)?;
    Ok(batch)
}
