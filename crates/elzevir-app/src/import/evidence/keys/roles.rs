// SPDX-License-Identifier: GPL-3.0-or-later
//! Review associations witnessed by two complete references on the same rows.
use super::{Assessment, Column, Error, Pair, composite};
use crate::import::evidence::{Classification, Inventory, Records};
use serde::Serialize;

const MAX_JUNCTIONS: usize = 256;

/// Structural and semantic evidence for the selected table.
#[derive(Serialize)]
pub struct Report {
    /// Version of the junction rules.
    pub version: u8,
    /// Independent classification in manifest order.
    pub members: Vec<Member>,
    /// Every direct comparison from the selected table.
    pub pairs: Vec<Pair>,
    /// Every pair of candidate references reaching different tables.
    pub junctions: Vec<Junction>,
}

/// Whole-table evidence with bounded, value-free locations.
#[derive(Serialize)]
pub struct Member {
    /// One-based manifest position.
    pub member: usize,
    /// Logical data rows.
    pub rows: u64,
    /// Bibliographic records projected across all cells.
    pub catalog: u64,
    /// Independent authority records projected across all cells.
    pub authorities: u64,
    /// Class and row coverage, including unresolved probes.
    pub records: Records,
    #[serde(skip)]
    pub(super) binding: Option<super::mapping::Binding>,
}

impl Member {
    fn new(member: usize, profile: Inventory, header: &[Box<str>]) -> Self {
        Self {
            binding: super::mapping::Binding::new(header, &profile),
            member,
            rows: profile.rows,
            catalog: profile.columns.iter().map(|c| c.embedded.catalog).sum(),
            authorities: profile.columns.iter().map(|c| c.embedded.authorities).sum(),
            records: profile.records,
        }
    }

    fn has_probes(&self) -> bool {
        self.records.rows.neither != self.rows
    }

    pub(super) fn conflicting(&self) -> bool {
        self.has_probes()
            && (self.catalog + self.authorities != self.rows
                || matches!(
                    self.records.classification,
                    Classification::Mixed | Classification::Undetermined
                ))
    }
}

/// A possible junction. The endpoints refer to comparisons in the same report.
#[derive(Serialize)]
pub struct Junction {
    /// One-based positions in the ordered comparison list.
    pub comparisons: [usize; 2],
    /// Left parent, junction and right parent logical rows, including headers.
    pub rows: [u64; 3],
    /// Different exact associations on the source rows.
    pub distinct: u64,
    /// Additional rows carrying an already observed association.
    pub repeated: u64,
    /// First additional occurrence.
    pub first_repeat: Option<u64>,
    /// All reasons for withholding a proposal.
    pub issues: Vec<Issue>,
    /// Review decision with no effect on catalog links.
    pub assessment: Decision,
}

/// Support for a junction, independent of any BIBFRAME predicate.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Further interpretation is required.
    Ambiguous,
    /// Many-to-many evidence only.
    Structural,
    /// References to descriptions and authorities without assigning their roles.
    CatalogAuthority,
}

/// Independent vetoes, in decision order.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    /// Several combinations of references are possible.
    Alternatives,
    /// The two references use at least one common column.
    SharedColumn,
    /// At least one association repeats and may carry a discriminator.
    Repeated,
    /// One side always determines the other.
    NoBranching,
    /// The possible junction has record evidence of its own.
    JunctionRecords,
    /// Incomplete, mixed or multiple record payloads in an endpoint.
    ParentRecords,
}

pub(super) fn columns(field: Column) -> impl Iterator<Item = usize> {
    std::iter::once(field.column).chain(field.second)
}

fn examine(
    search: &mut composite::Search,
    profiles: &[Member],
    i: usize,
    j: usize,
    alternatives: bool,
) -> Result<Junction, Error> {
    let member = |n: usize| profiles.get(n - 1).ok_or(Error::Selection);
    let get = |index: usize| search.pairs.get(index).ok_or(Error::Selection);
    let (left, right) = (get(i)?, get(j)?);
    let (first_key, second_key) = (left.child, right.child);
    let (first_parent, second_parent) = (member(left.parent.member)?, member(right.parent.member)?);
    // Complete candidate references both start on the first data row.
    let (start, first_row) = left.first_match.ok_or(Error::Selection)?;
    let (other, second_row) = right.first_match.ok_or(Error::Selection)?;
    if start != other {
        return Err(Error::Selection);
    }
    let (distinct, first_repeat) = search.associations(first_key, second_key)?;
    let mut issues = Vec::new();
    if alternatives {
        issues.push(Issue::Alternatives);
    }
    if columns(first_key).any(|key| columns(second_key).any(|other| key == other)) {
        issues.push(Issue::SharedColumn);
    }
    if first_repeat.is_some() {
        issues.push(Issue::Repeated);
    }
    if distinct <= first_key.distinct.max(second_key.distinct) {
        issues.push(Issue::NoBranching);
    }
    if member(first_key.member)?.has_probes() {
        issues.push(Issue::JunctionRecords);
    }
    if first_parent.conflicting() || second_parent.conflicting() {
        issues.push(Issue::ParentRecords);
    }
    let assessment = if !issues.is_empty() {
        Decision::Ambiguous
    } else if matches!(
        (
            &first_parent.records.classification,
            &second_parent.records.classification
        ),
        (Classification::Catalog, Classification::Authorities)
            | (Classification::Authorities, Classification::Catalog)
    ) {
        Decision::CatalogAuthority
    } else {
        Decision::Structural
    };
    Ok(Junction {
        comparisons: [i + 1, j + 1],
        rows: [first_row, start, second_row],
        distinct,
        repeated: first_key.rows - distinct,
        first_repeat,
        issues,
        assessment,
    })
}

/// Inspect a potential junction in a verified set, opening each table once.
/// # Errors
/// Reject invalid inputs and exhausted work budgets without partial results.
pub fn inspect<R, E, F>(
    child: usize,
    count: usize,
    open: impl FnMut(usize) -> Result<R, F>,
) -> Result<Report, Error>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    let mut search = composite::direct(child, count, open)?;
    let members = search.profiles(Member::new)?;
    let edges: Vec<_> = search
        .pairs
        .iter()
        .enumerate()
        .filter(|(_, p)| matches!(p.assessment, Assessment::Candidate))
        .map(|(i, p)| (i, p.parent.member))
        .collect();
    let mut junctions = Vec::new();
    for (index, &(i, left)) in edges.iter().enumerate() {
        for &(j, right) in edges.iter().skip(index + 1) {
            if left != right {
                if junctions.len() >= MAX_JUNCTIONS {
                    return Err(Error::Budget);
                }
                junctions.push(examine(&mut search, &members, i, j, edges.len() > 2)?);
            }
        }
    }
    Ok(Report {
        version: 1,
        members,
        pairs: search.pairs,
        junctions,
    })
}
