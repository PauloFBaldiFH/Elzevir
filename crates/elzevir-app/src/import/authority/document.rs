// SPDX-License-Identifier: GPL-3.0-or-later
//! Class-specific mapping bound to an immutable complete original.
use super::{MAX_BYTES, Prepared, Transport};
use crate::import::table::{Delimiter, Encoding};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reader", rename_all = "snake_case", deny_unknown_fields)]
enum Reader {
    Marcxml,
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
    /// Exact complete bytes.
    original: Arc<[u8]>,
    /// Ordered native candidates and locations.
    prepared: Prepared,
}

impl Document {
    /// Mapping and source binding used for this review.
    #[must_use]
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
    /// Complete, unmodified source.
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
    /// Complete private source and projections.
    pub document: Document,
    /// Approved catalog observation.
    pub stamp: String,
}

/// Hash exact original bytes.
#[must_use]
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Prepare all records before starting a write transaction.
/// # Errors
/// Digest mismatch, size, wrong record class or structural/semantic error.
pub fn document(bytes: Vec<u8>, plan: Plan) -> Result<Document, String> {
    if bytes.len() > MAX_BYTES || digest(&bytes) != plan.source_sha256 {
        return Err("authority source size or digest changed".into());
    }
    let prepared = match &plan.reader {
        Reader::Table {
            delimiter,
            encoding,
            columns,
        } => super::table::read(&bytes, *delimiter, *encoding, columns)?,
        Reader::Unimarc { transport, agency } => {
            super::unimarc::read(bytes.as_slice(), *transport, agency)?
        }
        Reader::Marcxml => super::read(bytes.as_slice(), Transport::Xml)?,
        Reader::Mrk => super::read(bytes.as_slice(), Transport::Mnemonic)?,
        Reader::Iso => super::read(bytes.as_slice(), Transport::Iso)?,
    };
    for (position, unit) in prepared.units.iter().enumerate() {
        let forms = std::iter::once(&unit.authorized)
            .chain(&unit.variants)
            .chain(unit.relations.iter().filter_map(|r| r.form.as_ref()));
        for form in forms {
            if form.heading.trim().is_empty()
                || form.heading.chars().count() > crate::authorities::MAX_HEADING
                || form.heading.chars().any(char::is_control)
                || form.identifiers.iter().any(|link| {
                    link.value.trim().is_empty()
                        || link.value.chars().any(char::is_control)
                        || link.kind == elzevir_domain::catalog::AuthorityLinkKind::RealWorldObject
                            && oxrdf::NamedNode::new(&*link.value).is_err()
                })
            {
                return Err(format!(
                    "record {}: invalid native authority form or identifier",
                    position + 1
                ));
            }
        }
    }
    Ok(Document {
        plan,
        original: bytes.into(),
        prepared,
    })
}
