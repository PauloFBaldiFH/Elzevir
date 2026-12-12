// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared review evidence for native import classes.
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{self, Read};

/// Local references in previously imported Works, including those also carrying typed links.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LocalReferenceReview {
    /// References resolved by this approval.
    pub linked: usize,
    /// References already pointing to the selected native record.
    pub already_linked: usize,
    /// References without a record in this selection.
    pub missing: usize,
}

/// Effect of an authority selection on identified occurrences already in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Reconciliation {
    /// Contributions linked by this approval.
    pub linked_contributions: usize,
    /// Subjects linked by this approval.
    pub linked_subjects: usize,
    /// Contributions from the same installation still awaiting an authority.
    pub pending_contributions: usize,
    /// Subjects from the same installation still awaiting an authority.
    pub pending_subjects: usize,
    /// Independent breakdown when a local key column was selected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_references: Option<LocalReferenceReview>,
}

/// Value-free snapshot shown for confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Review {
    /// New entities.
    pub create: usize,
    /// Existing entities with matching data and native versions.
    pub unchanged: usize,
    /// Bibliographic occurrences linked to a scoped authority.
    pub linked: usize,
    /// Breakdown for authority selections only, excluding newly submitted Works.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reconciliation: Option<Box<Reconciliation>>,
    /// Source fields retained in the authority document with incomplete semantic projection.
    pub unprojected_fields: usize,
    /// Digest binding the private row projections and native observations.
    pub stamp: String,
}

/// Review of a joint native registration transaction.
#[derive(Serialize)]
pub struct CombinedReview {
    /// Patron projection and native observations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patrons: Option<Review>,
    /// Authority projection and native observations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authorities: Option<Review>,
    /// Bibliographic records and items selected alongside registrations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog: Option<super::joint_catalog::Review>,
    /// Confirmation bound to both plans, observations and the staged revision.
    pub stamp: String,
}

/// Hash the complete stream while a bounded source reader consumes it through EOF.
pub(super) struct HashReader<R> {
    input: R,
    hash: Sha256,
}

impl<R> HashReader<R> {
    pub(super) fn new(input: R) -> Self {
        Self {
            input,
            hash: Sha256::new(),
        }
    }

    pub(super) fn verify(self, expected: &str) -> Result<(), String> {
        if format!("{:x}", self.hash.finalize()) != expected {
            return Err("source digest changed".into());
        }
        Ok(())
    }
}

impl<R: Read> Read for HashReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.input.read(buf)?;
        self.hash.update(
            buf.get(..n)
                .ok_or_else(|| io::Error::other("invalid read count"))?,
        );
        Ok(n)
    }
}

/// Hash exact original bytes.
#[must_use]
pub fn source_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Hash a typed, versioned private observation without putting its content in a report.
/// # Errors
/// Serialization failure.
pub fn fingerprint(value: &impl Serialize) -> Result<String, serde_json::Error> {
    stamp(&[], value)
}

/// Bind a class-specific catalog observation to source evidence.
/// # Errors
/// Reports serialization failure.
pub fn stamp(source: &[u8], observations: &impl Serialize) -> Result<String, serde_json::Error> {
    let mut hash = Sha256::new();
    hash.update(source);
    serde_json::to_writer(&mut hash, observations)?;
    Ok(format!("{:x}", hash.finalize()))
}

use super::{authority, patron};

/// The entity class selected by the operator before reading private source fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// Native patron registrations.
    Patrons,
    /// Semantic authorities.
    Authorities,
}

/// A verified recipe for exactly one independent class.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Plan {
    /// A private registration mapping.
    Patrons(patron::Plan),
    /// An authority source and mapping.
    Authorities(authority::Plan),
}

impl Class {
    /// Read a recipe for the selected class.
    /// # Errors
    /// Refuses invalid versions, columns or source bindings.
    pub fn parse(self, bytes: &[u8]) -> Result<Plan, String> {
        match self {
            Self::Patrons => patron::Plan::parse(bytes).map(Plan::Patrons),
            Self::Authorities => authority::Plan::parse(bytes).map(Plan::Authorities),
        }
    }
}

impl Plan {
    /// Whether the source can contain several classes and private administrative tables.
    #[must_use]
    pub fn is_mixed_source(&self) -> bool {
        match self {
            Self::Patrons(p) => p.is_mixed_source(),
            Self::Authorities(a) => a.is_mixed_source(),
        }
    }
    /// Digest identifying the sole member that can be processed by this recipe.
    #[must_use]
    pub fn digest(&self) -> &str {
        match self {
            Self::Patrons(p) => &p.source_sha256,
            Self::Authorities(p) => &p.source_sha256,
        }
    }
}

impl std::str::FromStr for Class {
    type Err = &'static str;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "patrons" => Ok(Self::Patrons),
            "authorities" => Ok(Self::Authorities),
            _ => Err("expected patrons or authorities"),
        }
    }
}
impl Class {
    /// Native permission required to load and change entities of this class.
    #[must_use]
    pub const fn permission(self) -> crate::staff::Permission {
        match self {
            Self::Patrons => crate::staff::Permission::Patrons,
            Self::Authorities => crate::staff::Permission::Cataloguing,
        }
    }
}
impl Plan {
    /// Selected independent entity class.
    #[must_use]
    pub const fn class(&self) -> Class {
        match self {
            Self::Patrons(_) => Class::Patrons,
            Self::Authorities(_) => Class::Authorities,
        }
    }
}

/// Bibliographic selection bound to the staged member and optional SQL mapping.
#[derive(Serialize)]
#[serde(untagged)]
pub enum CatalogMember {
    /// Standalone bibliographic member.
    Direct(String),
    /// Explicit relational catalog mapping of one VALUES dump.
    MariaDb {
        /// Digest of the staged dump.
        source_sha256: String,
        /// Selected description and item columns.
        mariadb: Box<super::joint_catalog::MariaDbMapping>,
    },
    /// MARCXML cells in a text COPY table.
    Copy {
        /// Digest of the entire dump.
        source_sha256: String,
        /// Operator-selected record column.
        copy: super::postgres::RecordColumn,
    },
}

impl CatalogMember {
    /// Bind an optional mapping to the selected source.
    /// # Errors
    /// Rejects incomplete selections and invalid column mappings.
    pub fn select(digest: Option<String>, mapping: Option<&[u8]>) -> Result<Option<Self>, String> {
        Ok(match (digest, mapping) {
            (Some(source_sha256), Some(bytes)) => {
                #[derive(serde::Deserialize)]
                #[serde(untagged, deny_unknown_fields)]
                enum Mapping {
                    Values {
                        mariadb: Box<super::joint_catalog::MariaDbMapping>,
                    },
                    Copy(super::postgres::RecordColumn),
                }
                if bytes.len() > 4096 {
                    return Err("catalog mapping too large".into());
                }
                Some(
                    match serde_json::from_slice(bytes).map_err(|_| "invalid catalog mapping")? {
                        Mapping::Values { mariadb } => Self::MariaDb {
                            source_sha256,
                            mariadb,
                        },
                        Mapping::Copy(copy) => {
                            copy.validate()?;
                            Self::Copy {
                                source_sha256,
                                copy,
                            }
                        }
                    },
                )
            }
            (Some(sha), None) => Some(Self::Direct(sha)),
            (None, None) => None,
            (None, Some(_)) => return Err("catalog mapping requires a source".into()),
        })
    }

    /// Digest of the staged member.
    #[must_use]
    pub fn digest(&self) -> &str {
        match self {
            Self::Direct(sha)
            | Self::MariaDb {
                source_sha256: sha, ..
            }
            | Self::Copy {
                source_sha256: sha, ..
            } => sha,
        }
    }

    /// Physical binding for native projection.
    #[must_use]
    pub fn binding(&self) -> super::joint_catalog::Binding<'_> {
        use super::joint_catalog::Binding;
        match self {
            Self::Direct(_) => Binding::Direct,
            Self::Copy { copy, .. } => Binding::Copy(copy),
            Self::MariaDb { mariadb, .. } => Binding::MariaDb(mariadb),
        }
    }
}

/// Independent native mappings and an optional bibliographic member.
#[derive(Serialize)]
pub struct RegistrationPlans {
    /// Verified patron recipe.
    pub patrons: Option<patron::Plan>,
    /// Verified authority recipe.
    pub authorities: Option<authority::Plan>,
    /// Bibliographic member and optional record binding.
    pub catalog: Option<CatalogMember>,
}

impl RegistrationPlans {
    /// Bind the approved class selection and observations to the immutable source set.
    /// # Errors
    /// Returns a serialization error if the evidence cannot be fingerprinted.
    pub fn stamp(
        &self,
        batch: &str,
        revision: u64,
        manifest: &str,
        patrons: Option<&Review>,
        authorities: Option<&Review>,
        catalog: Option<&super::joint_catalog::Command>,
    ) -> Result<String, serde_json::Error> {
        let stamp = fingerprint(&(
            "registrations-v1",
            batch,
            revision,
            manifest,
            (&self.patrons, &self.authorities),
            patrons.map(|r| &r.stamp),
            authorities.map(|r| &r.stamp),
        ))?;
        match catalog {
            Some(c) => fingerprint(&("joint-catalog-v1", stamp, &self.catalog, &c.stamp)),
            None => Ok(stamp),
        }
    }
}

/// All native writes authorized by the joint review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrationCommand {
    /// Installation shared by all selected members.
    pub origin: String,
    /// Private enrolment candidates.
    pub patrons: Option<patron::Command>,
    /// Independent semantic authority candidates.
    pub authorities: Option<authority::Command>,
    /// Optional bibliographic units to write after authority creation.
    pub catalog: Option<super::joint_catalog::Command>,
}
