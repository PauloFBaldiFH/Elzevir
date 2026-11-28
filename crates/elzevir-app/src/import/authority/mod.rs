// SPDX-License-Identifier: GPL-3.0-or-later
//! Private, source-independent authority candidates and reconciliation evidence.
use crate::catalog::NewSubject;
use crate::marc_mapping::authority_import;
use elzevir_marc::{
    Limits, MarcReader, MarcTextReader, MarcXmlReader, MrkLimits, Record, XmlLimits,
};
use serde::{Deserialize, Serialize};
mod document;
mod table;
pub use document::{Command, Document, Plan, digest, document};
use std::{collections::BTreeMap, io::BufRead};

/// Maximum input bytes per independent review. Includes markup and record separators.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Maximum authority records per independent review.
pub const MAX_RECORDS: usize = 8192;

/// A control number within its agency. The enclosing source set supplies the installation.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct ControlKey {
    /// Issuing agency.
    pub agency: String,
    /// Local record number, retaining leading zeroes.
    pub number: String,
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
    /// One-based positions with additional unprojected information.
    pub unprojected: Vec<usize>,
    /// Original byte position.
    pub offset: u64,
    /// Exact original record, before normalization or decoding.
    pub original: Vec<u8>,
    /// Encoding selected by the reader.
    pub decoded: String,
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

/// MARC21 transport explicitly chosen for this member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// MARCXML, UTF-8.
    Xml,
    /// ISO 2709, with per-record decoding.
    Iso,
    /// `MarcEdit` mnemonic text, UTF-8.
    Mnemonic,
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
    match transport {
        Transport::Xml => {
            let mut reader = MarcXmlReader::new(
                input,
                XmlLimits {
                    authorities: true,
                    max_input_bytes: MAX_BYTES,
                    max_records: MAX_RECORDS,
                    ..XmlLimits::default()
                },
            );
            while let Some(record) = reader.next() {
                append(
                    record.map_err(|e| e.to_string())?,
                    reader.take_record_bytes(),
                    reader.record_offset(),
                    "UTF-8".into(),
                )?;
            }
        }
        Transport::Mnemonic => {
            let mut reader = MarcTextReader::new(
                input,
                MrkLimits {
                    max_input_bytes: MAX_BYTES,
                    max_records: MAX_RECORDS,
                    ..MrkLimits::default()
                },
            )
            .with_authorities();
            while let Some(record) = reader.next() {
                append(
                    record.map_err(|e| e.to_string())?,
                    reader.take_record_bytes(),
                    reader.record_offset(),
                    "UTF-8".into(),
                )?;
            }
        }
        Transport::Iso => {
            let mut input = input.take(MAX_BYTES as u64 + 1);
            let mut reader = MarcReader::new(&mut input, Limits::default());
            loop {
                let offset = reader.offset();
                let Some(result) = reader.next_record() else {
                    break;
                };
                let raw =
                    result.map_err(|_| format!("invalid authority ISO record at byte {offset}"))?;
                let mut record = Record::from_ref(&raw);
                let encoding = record.marc21_to_utf8();
                append(
                    record,
                    raw.as_bytes().to_vec(),
                    offset,
                    format!("{encoding:?}"),
                )?;
            }
            if input.limit() == 0 {
                return Err("authority input limit exceeded".into());
            }
        }
    }
    Ok(batch)
}
