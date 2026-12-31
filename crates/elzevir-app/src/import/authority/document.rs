// SPDX-License-Identifier: GPL-3.0-or-later
//! Class-specific mapping bound to an immutable complete original.
use super::{MAX_BYTES, Prepared, Transport, Unit};
pub use crate::import::independent::source_digest as digest;
use crate::import::table::{Delimiter, Encoding};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalReferences {
    marc21_9: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reader", rename_all = "snake_case", deny_unknown_fields)]
enum Reader {
    Marcxml,
    CopyMarcxml {
        copy: crate::import::postgres::RecordColumn,
    },
    MariadbMarcxml {
        mariadb: crate::import::inspection::MariaDbColumn,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        local_references: Option<LocalReferences>,
    },
    Iso,
    Mrk,
    Unimarc {
        transport: Transport,
        agency: String,
    },
    Table {
        delimiter: Delimiter,
        encoding: Encoding,
        columns: Vec<super::table::Column>,
    },
}

/// Reproducible plan bound to a single preserved source member.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    version: u8,
    /// Digest of the complete source, including markup and header.
    pub source_sha256: String,
    #[serde(flatten)]
    reader: Reader,
}

impl Plan {
    /// Reading a SQL container requires mixed-source permissions.
    #[must_use]
    pub fn is_mixed_source(&self) -> bool {
        matches!(
            self.reader,
            Reader::CopyMarcxml { .. } | Reader::MariadbMarcxml { .. }
        )
    }

    /// Decode the versioned mapping. Diagnostics omit all source values.
    /// # Errors
    /// Unknown versions, invalid bindings and malformed plans.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 65536 {
            return Err("authority plan too large".into());
        }
        let plan: Self = serde_json::from_slice(bytes).map_err(|e| {
            format!(
                "invalid authority plan at line {}, column {}",
                e.line(),
                e.column()
            )
        })?;
        if plan.version != 1
            || plan.source_sha256.len() != 64
            || !plan
                .source_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("invalid authority plan version or digest".into());
        }
        if let Reader::CopyMarcxml { copy } = &plan.reader {
            copy.validate()?;
        }
        if let Reader::MariadbMarcxml {
            mariadb,
            local_references,
        } = &plan.reader
        {
            mariadb.validate()?;
            if let Some(binding) = local_references {
                mariadb.validate_key(&binding.marc21_9)?;
            }
        }
        if let Reader::Table { columns, .. } = &plan.reader {
            super::table::check(columns)?;
        }
        if let Reader::Unimarc { agency, .. } = &plan.reader
            && (agency.trim().is_empty()
                || agency.trim() != agency
                || agency.len() > 256
                || agency.contains(['(', ')'])
                || agency.chars().any(char::is_control))
        {
            return Err("invalid UNIMARC authority agency".into());
        }
        Ok(plan)
    }
}

/// Verified authority source, shared by review and native persistence.
#[derive(Clone, PartialEq, Eq)]
pub struct Document {
    /// Typed mapping.
    plan: Plan,
    /// Exact authority evidence for this reader.
    original: Arc<[u8]>,
    /// Ordered native candidates and locations.
    prepared: Prepared,
    pub(crate) local_keys: Option<BTreeMap<String, usize>>,
}

impl Document {
    /// Mapping and source binding used for this review.
    #[must_use]
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
    /// Exact authority member, or length-prefixed XML cells followed by any bound keys for a mixed SQL source.
    #[must_use]
    pub fn original(&self) -> &[u8] {
        &self.original
    }
    /// Immutable ordered projection from the verified bytes.
    #[must_use]
    pub fn prepared(&self) -> &Prepared {
        &self.prepared
    }
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthorityDocument")
            .field("records", &self.prepared.units.len())
            .finish_non_exhaustive()
    }
}

/// Audit-redacted in-process authority confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// Source installation.
    pub origin: String,
    /// Private authority evidence and projections.
    pub document: Document,
    /// Approved catalog observation.
    pub stamp: String,
}

/// Prepare all records before starting a write transaction.
/// # Errors
/// Digest mismatch, size, wrong record class or structural/semantic error.
pub fn document(bytes: Vec<u8>, plan: Plan) -> Result<Document, String> {
    if !matches!(plan.reader, Reader::MariadbMarcxml { .. })
        && (bytes.len() > MAX_BYTES || digest(&bytes) != plan.source_sha256)
    {
        return Err("authority source size or digest changed".into());
    }
    let mut bytes = bytes;
    let prepared = match &plan.reader {
        Reader::MariadbMarcxml {
            mariadb,
            local_references,
        } => {
            return maria_document(bytes.as_slice(), mariadb, local_references.as_ref(), &plan);
        }
        Reader::CopyMarcxml { copy } => {
            let (archive, prepared) =
                sql_authorities(copy.read(bytes.as_slice(), super::MAX_RECORDS)?)?;
            bytes = archive;
            prepared
        }
        Reader::Table {
            delimiter,
            encoding,
            columns,
        } => super::table::read(bytes.as_slice(), *delimiter, *encoding, columns)?,
        Reader::Unimarc { transport, agency } => {
            super::unimarc::read(bytes.as_slice(), *transport, agency)?
        }
        Reader::Marcxml => super::read(bytes.as_slice(), Transport::Xml)?,
        Reader::Mrk => super::read(bytes.as_slice(), Transport::Mnemonic)?,
        Reader::Iso => super::read(bytes.as_slice(), Transport::Iso)?,
    };
    finish(bytes, prepared, plan)
}

/// Prepare a staged source while retaining only the bounded authority evidence.
/// # Errors
/// Invalid source, digest, budget or native projection.
pub fn document_from_reader(input: impl std::io::Read, plan: Plan) -> Result<Document, String> {
    use std::io::Read;
    if let Reader::MariadbMarcxml {
        mariadb,
        local_references,
    } = &plan.reader
    {
        return maria_document(input, mariadb, local_references.as_ref(), &plan);
    }
    let mut bytes = Vec::new();
    input
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "authority source unavailable")?;
    document(bytes, plan)
}

/// Reads one MARC21 record, in MARCXML, as an authority source would: what refuses it here
/// refuses the whole source there.
///
/// # Errors
/// Not one usable authority record.
pub fn single(marcxml: &[u8]) -> Result<Unit, String> {
    let prepared = super::read(marcxml, Transport::Xml)?;
    let [unit] = <[Unit; 1]>::try_from(prepared.units)
        .map_err(|_| "expected one authority record".to_owned())?;
    if !forms_valid(&unit) {
        return Err("invalid native authority form or identifier".into());
    }
    Ok(unit)
}

fn maria_document(
    input: impl std::io::Read,
    binding: &crate::import::inspection::MariaDbColumn,
    references: Option<&LocalReferences>,
    plan: &Plan,
) -> Result<Document, String> {
    let cells = binding.read(
        input,
        &plan.source_sha256,
        super::MAX_RECORDS,
        MAX_BYTES,
        references.map(|r| r.marc21_9.as_str()),
    )?;
    let (mut archive, prepared) = sql_authorities(cells.values)?;
    let mut index = BTreeMap::new();
    for (position, key) in cells.keys.into_iter().enumerate() {
        let length = u32::try_from(key.len()).map_err(|_| "authority key too large")?;
        archive.extend_from_slice(&length.to_be_bytes());
        archive.extend_from_slice(key.as_bytes());
        if index.insert(key, position).is_some() {
            return Err(format!(
                "duplicate local authority key at row {}",
                position + 1
            ));
        }
    }
    let mut doc = finish(archive, prepared, plan.clone())?;
    doc.local_keys = references.map(|_| index);
    Ok(doc)
}

fn finish(bytes: Vec<u8>, prepared: Prepared, plan: Plan) -> Result<Document, String> {
    for (position, unit) in prepared.units.iter().enumerate() {
        if !forms_valid(unit) {
            return Err(format!(
                "record {}: invalid native authority form or identifier",
                position + 1
            ));
        }
    }
    Ok(Document {
        plan,
        original: bytes.into(),
        local_keys: None,
        prepared,
    })
}

/// Whether every form of `unit` has a usable heading and identifiers: not empty, within
/// [`crate::authorities::MAX_HEADING`], without control characters, and a real-world
/// object link that is an IRI.
pub(super) fn forms_valid(unit: &Unit) -> bool {
    let forms = std::iter::once(&unit.authorized)
        .chain(&unit.variants)
        .chain(unit.relations.iter().filter_map(|r| r.form.as_ref()));
    forms.into_iter().all(|form| {
        !(form.heading.trim().is_empty()
            || form.heading.chars().count() > crate::authorities::MAX_HEADING
            || form.heading.chars().any(char::is_control)
            || form.identifiers.iter().any(|link| {
                link.value.trim().is_empty()
                    || link.value.chars().any(char::is_control)
                    || link.kind == elzevir_domain::catalog::AuthorityLinkKind::RealWorldObject
                        && oxrdf::NamedNode::new(&*link.value).is_err()
            }))
    })
}

/// Frame exact decoded XML cells so every evidence offset addresses the retained bytes.
/// The parent dump digest and the SQL binding remain in the authority plan.
fn sql_authorities(cells: Vec<Vec<u8>>) -> Result<(Vec<u8>, Prepared), String> {
    let mut archive = Vec::new();
    let mut prepared = Prepared::default();
    for (index, cell) in cells.into_iter().enumerate() {
        let row = index + 1;
        let records = super::read(cell.as_slice(), Transport::Xml)
            .map_err(|e| format!("authority SQL row {row}: {e}"))?;
        let [mut unit] = records
            .units
            .try_into()
            .map_err(|_| format!("expected one authority record at SQL row {row}"))?;
        let length = u32::try_from(cell.len()).map_err(|_| "SQL record too large")?;
        archive.extend_from_slice(&length.to_be_bytes());
        unit.offset += archive.len() as u64;
        archive.extend_from_slice(&cell);
        prepared.units.push(unit);
    }
    Ok((archive, prepared))
}
