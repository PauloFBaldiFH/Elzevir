// SPDX-License-Identifier: GPL-3.0-or-later
//! Portable junction proposals. Supplied positions never drive source reads.
use super::{MAX_TABLE_COLUMNS, roles};
use crate::import::{
    batches::MAX_SOURCE_MEMBERS,
    evidence::{Classification, Inventory},
    table::Delimiter,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const VERSION: u8 = 2;
const MAX_PLAN_BYTES: usize = 16 * 1024;

fn fingerprint(domain: &[u8], parts: &[impl AsRef<str>]) -> String {
    let mut hash = Sha256::new();
    hash.update(domain);
    for part in parts {
        let bytes = part.as_ref().as_bytes();
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
    format!("{:x}", hash.finalize())
}

fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
enum Records {
    Plain,
    Catalog(usize),
    Authorities(usize),
}

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    header_sha256: String,
    width: usize,
    records: Records,
}

impl Binding {
    pub(super) fn new(header: &[Box<str>], profile: &Inventory) -> Option<Self> {
        let mut labels = BTreeSet::new();
        if header
            .iter()
            .any(|s| s.trim().is_empty() || !labels.insert(s))
        {
            return None;
        }
        let mut probes = profile.columns.iter().filter(|c| !c.embedded.is_empty());
        let records = match (
            probes.next(),
            probes.next(),
            &profile.records.classification,
        ) {
            (None, None, _) => Records::Plain,
            (Some(c), None, Classification::Catalog) => Records::Catalog(c.position),
            (Some(c), None, Classification::Authorities) => Records::Authorities(c.position),
            _ => return None,
        };
        Some(Self {
            header_sha256: fingerprint(b"junction/header/v1", header),
            width: header.len(),
            records,
        })
    }

    fn valid(&self) -> bool {
        digest(&self.header_sha256)
            && (1..=MAX_TABLE_COLUMNS).contains(&self.width)
            && match self.records {
                Records::Plain => true,
                Records::Catalog(n) | Records::Authorities(n) => (1..=self.width).contains(&n),
            }
    }
}

#[derive(Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Reference {
    foreign: Vec<usize>,
    parent_slot: usize,
    key: Vec<usize>,
}

/// Canonical description of two references, scoped to a single declared origin.
#[derive(Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    version: u8,
    origin_sha256: String,
    delimiter: Delimiter,
    layout: Vec<Binding>,
    junction_slot: usize,
    references: [Reference; 2],
}

impl Plan {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_PLAN_BYTES {
            return Err("junction plan exceeds its byte limit".into());
        }
        serde_json::from_slice::<Self>(bytes)
            .ok()
            .filter(Self::valid)
            .ok_or_else(|| "invalid junction plan".into())
    }

    /// Separator the plan was reviewed with.
    pub(crate) const fn delimiter(&self) -> Delimiter {
        self.delimiter
    }

    /// Column count of each table slot, in slot order.
    pub(crate) fn widths(&self) -> impl Iterator<Item = usize> + '_ {
        self.layout.iter().map(|binding| binding.width)
    }

    /// 1-based slot of the junction table.
    pub(crate) const fn junction_slot(&self) -> usize {
        self.junction_slot
    }

    /// Both references as foreign columns, parent slot and key columns.
    pub(crate) fn references(&self) -> impl Iterator<Item = (&[usize], usize, &[usize])> {
        self.references
            .iter()
            .map(|r| (r.foreign.as_slice(), r.parent_slot, r.key.as_slice()))
    }

    fn valid(&self) -> bool {
        let table = |n: usize| self.layout.get(n.checked_sub(1)?);
        let Some(child) = table(self.junction_slot) else {
            return false;
        };
        let [left, right] = &self.references;
        let mut used = BTreeSet::new();
        self.version == VERSION
            && digest(&self.origin_sha256)
            && self.layout.len() <= MAX_SOURCE_MEMBERS
            && self.layout.is_sorted_by(|a, b| a < b)
            && self.layout.iter().all(Binding::valid)
            && child.records == Records::Plain
            && left.foreign < right.foreign
            && left.parent_slot != right.parent_slot
            && self.references.iter().all(|r| {
                r.parent_slot != self.junction_slot
                    && (1..=2).contains(&r.foreign.len())
                    && r.key.len() == r.foreign.len()
                    && r.foreign
                        .iter()
                        .all(|&i| (1..=child.width).contains(&i) && used.insert(i))
                    && r.key.iter().collect::<BTreeSet<_>>().len() == r.key.len()
                    && table(r.parent_slot)
                        .is_some_and(|p| r.key.iter().all(|i| (1..=p.width).contains(i)))
            })
    }
}

/// Outcome after independently reading all current evidence.
#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// A new suggestion for review.
    Proposed,
    /// The supplied plan matches the freshly derived one.
    Compatible,
    /// The declared installation changed.
    OriginChanged,
    /// The selected separator changed.
    DelimiterChanged,
    /// The current evidence cannot support a single junction.
    NoCandidate,
    /// Header or record evidence cannot identify stable slots.
    AmbiguousLayout,
    /// At least one schema or record column changed.
    LayoutChanged,
    /// The selected junction or a key assignment changed.
    MappingChanged,
}

/// Only a supported proposal includes reusable positions.
#[derive(Serialize)]
pub struct Review {
    /// Explicit decision, including reasons for another review.
    pub status: Status,
    /// Fresh suggestion with no instance-specific coordinates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<Plan>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    /// Manifest positions in canonical plan order for this inspection only.
    pub members_by_slot: Vec<usize>,
}

pub(crate) fn review(
    report: &roles::Report,
    origin: &str,
    delimiter: Delimiter,
    prior: Option<&Plan>,
) -> Review {
    match derive(report, origin, delimiter, prior) {
        Ok((plan, members_by_slot)) => Review {
            status: if prior.is_some() {
                Status::Compatible
            } else {
                Status::Proposed
            },
            plan: Some(plan),
            members_by_slot,
        },
        Err(status) => Review {
            status,
            plan: None,
            members_by_slot: Vec::new(),
        },
    }
}

fn derive(
    report: &roles::Report,
    origin: &str,
    delimiter: Delimiter,
    prior: Option<&Plan>,
) -> Result<(Plan, Vec<usize>), Status> {
    let origin_sha256 = fingerprint(b"junction/origin/v1", &[origin]);
    if let Some(old) = prior {
        if old.origin_sha256 != origin_sha256 {
            return Err(Status::OriginChanged);
        }
        if old.delimiter != delimiter {
            return Err(Status::DelimiterChanged);
        }
    }
    let [junction] = report.junctions.as_slice() else {
        return Err(Status::NoCandidate);
    };
    if !junction.issues.is_empty() {
        return Err(Status::NoCandidate);
    }
    let mut slots = Vec::new();
    for m in &report.members {
        if m.conflicting() {
            return Err(Status::AmbiguousLayout);
        }
        slots.push((m.binding.clone().ok_or(Status::AmbiguousLayout)?, m.member));
    }
    slots.sort_unstable();
    let (layout, members): (Vec<_>, Vec<_>) = slots.into_iter().unzip();
    let slot = |member| {
        members
            .iter()
            .position(|&n| n == member)
            .map(|i| i + 1)
            .ok_or(Status::NoCandidate)
    };
    let [first, second] = junction.comparisons;
    let pair = |i: usize| report.pairs.get(i - 1).ok_or(Status::NoCandidate);
    let reference = |i| {
        let p = pair(i)?;
        Ok(Reference {
            foreign: roles::columns(p.child).collect(),
            parent_slot: slot(p.parent.member)?,
            key: roles::columns(p.parent).collect(),
        })
    };
    let mut references = [reference(first)?, reference(second)?];
    references.sort_unstable_by(|a, b| a.foreign.cmp(&b.foreign));
    let plan = Plan {
        version: VERSION,
        origin_sha256,
        delimiter,
        layout,
        junction_slot: slot(pair(first)?.child.member)?,
        references,
    };
    if !plan.valid() {
        return Err(Status::AmbiguousLayout);
    }
    if let Some(old) = prior {
        if old.layout != plan.layout {
            return Err(Status::LayoutChanged);
        }
        if old != &plan {
            return Err(Status::MappingChanged);
        }
    }
    Ok((plan, members))
}
