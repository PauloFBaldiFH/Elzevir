// SPDX-License-Identifier: GPL-3.0-or-later
//! Review associations witnessed by two complete references on the same rows.
use super::{Assessment, Column, Coverage, Error, Pair, composite, pass};
use crate::import::{
    evidence::{self, Classification, Inventory, Records},
    scratch::Scratch,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const MAX_JUNCTIONS: usize = 256;
/// Bytes buffered per association bucket before they go to the scratch port.
const FLUSH_BYTES: usize = 64 * 1024;
/// Bytes read back from an association bucket at a time.
const CHUNK_BYTES: usize = 1024 * 1024;
/// Bytes counted for one distinct association besides its own bytes.
const ENTRY_BYTES: usize = 64;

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
    /// What version 2 covered and how it treats blanks (ADR 0014).
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Coverage>,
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
    pairs: &[Pair],
    associations: &mut impl FnMut(Column, Column) -> Result<(u64, Option<u64>), Error>,
    profiles: &[Member],
    i: usize,
    j: usize,
    alternatives: bool,
) -> Result<Junction, Error> {
    let member = |n: usize| profiles.get(n - 1).ok_or(Error::Selection);
    let get = |index: usize| pairs.get(index).ok_or(Error::Selection);
    let (left, right) = (get(i)?, get(j)?);
    let (first_key, second_key) = (left.child, right.child);
    let (first_parent, second_parent) = (member(left.parent.member)?, member(right.parent.member)?);
    // Complete candidate references both start on the first data row.
    let (start, first_row) = left.first_match.ok_or(Error::Selection)?;
    let (other, second_row) = right.first_match.ok_or(Error::Selection)?;
    if start != other {
        return Err(Error::Selection);
    }
    let (distinct, first_repeat) = associations(first_key, second_key)?;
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

/// Inspect a potential junction in a verified set, opening each table once
/// (version 1, in memory). Kept to prove version 2 against it.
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
    let pairs = std::mem::take(&mut search.pairs);
    let junctions = junctions(&pairs, &members, |l, r| search.associations(l, r))?;
    Ok(Report {
        version: 1,
        members,
        pairs,
        junctions,
        coverage: None,
    })
}

/// Inspect a potential junction with one-pass key discovery (version 2 of
/// the junction rules, ADR 0014). No member is held in memory: each is read
/// once by the analysis, once for its profile and once per association count.
/// # Errors
/// Reject invalid inputs, a failing scratch port and a bucket of distinct
/// associations over its memory budget, without partial results.
pub fn inspect_with<R, E, F, S: Scratch + ?Sized>(
    child: usize,
    count: usize,
    mut open: impl FnMut(usize) -> Result<R, F>,
    scratch: &mut S,
    spill_limit: u64,
) -> Result<Report, Error>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    let inventory = pass::analyze(child, count, &mut open, scratch, spill_limit)?;
    let mut members = Vec::new();
    for member in 1..=count {
        let rows = open(member).map_err(|_| Error::Table(member, 1))?;
        members.push(profile(member, rows)?);
    }
    let mut counter = Associations {
        open: &mut open,
        scratch,
        spill_limit,
        bucket_bytes: pass::BUCKET_BYTES,
    };
    let junctions = junctions(&inventory.pairs, &members, |l, r| counter.count(l, r))?;
    Ok(Report {
        version: 2,
        members,
        pairs: inventory.pairs,
        junctions,
        coverage: inventory.coverage,
    })
}

/// Every pair of candidate references from the junction to different parents.
fn junctions(
    pairs: &[Pair],
    members: &[Member],
    mut associations: impl FnMut(Column, Column) -> Result<(u64, Option<u64>), Error>,
) -> Result<Vec<Junction>, Error> {
    let edges: Vec<_> = pairs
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
                let alternatives = edges.len() > 2;
                junctions.push(examine(
                    pairs,
                    &mut associations,
                    members,
                    i,
                    j,
                    alternatives,
                )?);
            }
        }
    }
    Ok(junctions)
}

/// Profile one member from a single read, keeping its header for bindings.
fn profile<R, E>(member: usize, rows: R) -> Result<Member, Error>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    let mut header: Option<Vec<Box<str>>> = None;
    let rows = rows.into_iter().inspect(|row| {
        if header.is_none()
            && let Ok(cells) = row
        {
            header = Some(cells.iter().map(|c| c.as_str().into()).collect());
        }
    });
    let inventory =
        evidence::analyze_rows::<String, _>(rows).map_err(|_| Error::Table(member, 1))?;
    let header = header.ok_or(Error::Table(member, 1))?;
    Ok(Member::new(member, inventory, &header))
}

/// Counts distinct associations of two keys through the scratch port.
struct Associations<'a, O, S: ?Sized> {
    open: &'a mut O,
    scratch: &'a mut S,
    spill_limit: u64,
    bucket_bytes: usize,
}

impl<O, R, E, F, S> Associations<'_, O, S>
where
    O: FnMut(usize) -> Result<R, F>,
    R: IntoIterator<Item = Result<Vec<String>, E>>,
    S: Scratch + ?Sized,
{
    /// Distinct associations on the junction's rows and the first row that
    /// repeats one, exact: buckets route by hash and group the bytes.
    fn count(&mut self, left: Column, right: Column) -> Result<(u64, Option<u64>), Error> {
        let member = left.member;
        let mut rows = (self.open)(member)
            .map_err(|_| Error::Table(member, 1))?
            .into_iter();
        rows.next()
            .ok_or(Error::Table(member, 1))?
            .map_err(|_| Error::Table(member, 1))?;
        let mut buffers = vec![Vec::new(); pass::BUCKETS];
        let mut sizes = vec![0_u64; pass::BUCKETS];
        let mut spilled = 0_u64;
        for (number, row) in (2_u64..).zip(rows) {
            let row = row.map_err(|_| Error::Table(member, number))?;
            // A candidate has no blank key, so every row has both.
            let first = super::paths::key(&left, &row)?.ok_or(Error::Selection)?;
            let second = super::paths::key(&right, &row)?.ok_or(Error::Selection)?;
            let association = encode(&first, &second)?;
            let bucket = usize::from(Sha256::digest(&association).first().copied().unwrap_or(0));
            let length = u32::try_from(association.len()).map_err(|_| Error::Budget)?;
            let (Some(buffer), Some(size)) = (buffers.get_mut(bucket), sizes.get_mut(bucket))
            else {
                return Err(Error::Selection);
            };
            buffer.extend_from_slice(&number.to_le_bytes());
            buffer.extend_from_slice(&length.to_le_bytes());
            buffer.extend_from_slice(&association);
            let record = 12 + association.len() as u64;
            *size += record;
            spilled += record;
            if spilled > self.spill_limit {
                self.discard(&sizes)?;
                return Err(Error::Budget);
            }
            if buffer.len() >= FLUSH_BYTES {
                self.scratch
                    .append(bucket, buffer)
                    .map_err(|_| Error::Scratch)?;
                buffer.clear();
            }
        }
        for (bucket, buffer) in buffers.iter().enumerate() {
            if !buffer.is_empty() {
                self.scratch
                    .append(bucket, buffer)
                    .map_err(|_| Error::Scratch)?;
            }
        }
        let mut distinct = 0_u64;
        let mut first_repeat: Option<u64> = None;
        for (bucket, size) in sizes.iter().copied().enumerate() {
            if size == 0 {
                continue;
            }
            let grouped = self.group(bucket, size);
            self.scratch.remove(bucket).map_err(|_| Error::Scratch)?;
            let (count, repeat) = match grouped {
                Ok(found) => found,
                Err(error) => {
                    self.discard(&sizes)?;
                    return Err(error);
                }
            };
            distinct += count;
            if let Some(repeat) = repeat {
                first_repeat = Some(first_repeat.map_or(repeat, |r| r.min(repeat)));
            }
        }
        Ok((distinct, first_repeat))
    }

    /// Distinct associations in one bucket and its first repeated row.
    /// Records are in row order, so the first repeat found is the earliest.
    fn group(&mut self, bucket: usize, size: u64) -> Result<(u64, Option<u64>), Error> {
        let mut seen: BTreeSet<Vec<u8>> = BTreeSet::new();
        let (mut bytes, mut repeat) = (0_usize, None);
        let mut carry: Vec<u8> = Vec::new();
        let mut offset = 0_u64;
        while offset < size {
            let chunk = self
                .scratch
                .read(bucket, offset, CHUNK_BYTES)
                .map_err(|_| Error::Scratch)?;
            if chunk.is_empty() {
                return Err(Error::Scratch);
            }
            offset += chunk.len() as u64;
            carry.extend_from_slice(&chunk);
            let mut rest = carry.as_slice();
            while let Some((number, association, tail)) = decode(rest) {
                rest = tail;
                if seen.contains(association) {
                    repeat = repeat.or(Some(number));
                } else {
                    bytes += ENTRY_BYTES + association.len();
                    if bytes > self.bucket_bytes {
                        return Err(Error::Budget);
                    }
                    seen.insert(association.to_vec());
                }
            }
            carry = rest.to_vec();
        }
        if !carry.is_empty() {
            return Err(Error::Scratch);
        }
        Ok((seen.len() as u64, repeat))
    }

    /// Remove every bucket of a refused count.
    fn discard(&mut self, sizes: &[u64]) -> Result<(), Error> {
        for (bucket, size) in sizes.iter().enumerate() {
            if *size > 0 {
                self.scratch.remove(bucket).map_err(|_| Error::Scratch)?;
            }
        }
        Ok(())
    }
}

/// Both keys, every component length-prefixed, so boundaries survive.
fn encode(first: &[String], second: &[String]) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    for part in [first, second] {
        let count = u8::try_from(part.len()).map_err(|_| Error::Selection)?;
        bytes.push(count);
        for value in part {
            let length = u32::try_from(value.len()).map_err(|_| Error::Budget)?;
            bytes.extend_from_slice(&length.to_le_bytes());
            bytes.extend_from_slice(value.as_bytes());
        }
    }
    Ok(bytes)
}

/// One record: row number, association length and bytes.
fn decode(bytes: &[u8]) -> Option<(u64, &[u8], &[u8])> {
    let (number, rest) = bytes.split_first_chunk::<8>()?;
    let (length, rest) = rest.split_first_chunk::<4>()?;
    let length = usize::try_from(u32::from_le_bytes(*length)).ok()?;
    let (association, rest) = rest.split_at_checked(length)?;
    Some((u64::from_le_bytes(*number), association, rest))
}
