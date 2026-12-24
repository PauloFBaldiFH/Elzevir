// SPDX-License-Identifier: GPL-3.0-or-later
//! Key discovery in one grouping pass over bucketed values (ADR 0014).
//!
//! Each member is read once. Every nonblank cell goes, with its member,
//! column and row, into one of [`BUCKETS`] buckets chosen by the SHA-256 of
//! its bytes. Buckets are grouped one at a time, so memory holds one bucket
//! and the counters, never a whole member. Buckets keep the value bytes, so
//! grouping is exact and the hash only routes.
pub use super::paths::{discover, discover_with};
use super::{
    Assessment, Budget, Column, Coverage, Dropped, Error, Inventory, MAX_PAIRS, Nulls, ORPHANS,
    Pair, WEIGHTS, assess_by_coverage, earliest, integer, tuples, value_weight,
};
use crate::import::{
    scratch::Scratch,
    table::{MAX_TABLE_COLUMNS, MAX_TABLE_ROWS},
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Version of the one-pass key inventory this module writes (ADR 0014).
pub const VERSION: u8 = 3;

/// Buckets per inspection, chosen by the first byte of the value's SHA-256.
pub const BUCKETS: usize = 256;
/// Memory for grouping one bucket. A larger bucket is read back in chunks,
/// keeping one entry per value and column, and split again by a later byte
/// of the hash when those entries still pass this budget.
pub const BUCKET_BYTES: usize = 64 * 1024 * 1024;
/// Most classes a bucket is split into, chosen by the hash's second byte.
pub(super) const MAX_CLASSES: usize = 256;
/// Bytes counted for one grouped value and column besides the value itself.
pub(super) const GROUP_BYTES: usize = 64;
/// Bytes read back from a large bucket at a time.
const CHUNK_BYTES: usize = 1024 * 1024;
/// Buffered bytes per bucket before they go to the scratch port.
const FLUSH_BYTES: usize = 64 * 1024;
/// Member, column, row and length before the value bytes.
const HEADER_BYTES: usize = 2 + 2 + 8 + 4;

/// Compare one child against every other table, reading each member once.
///
/// For every input that [`super::analyze`] accepts, the pairs are the same:
/// counts, first rows and assessments. The inventory is version 3: blanks
/// never equal anything, and a member that would pass `spill_limit` (the
/// most bytes this inspection may write to `scratch`) or the pair budget is
/// left out whole, so every reported count stays exact. Every member is
/// still read to the end and validated. When a member is left out, the
/// result is incomplete and no pair is a candidate. If the child is left
/// out, nothing is compared.
/// # Errors
/// Refuses an invalid selection, incomplete or ragged input, a failing
/// scratch port and a bucket whose values pass [`BUCKET_BYTES`] even when
/// split into its most classes.
pub fn analyze<R, E, F, S: Scratch + ?Sized>(
    child: usize,
    members: usize,
    open: impl FnMut(usize) -> Result<R, F>,
    scratch: &mut S,
    spill_limit: u64,
) -> Result<Inventory, Error>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    analyze_with(
        child,
        members,
        open,
        scratch,
        spill_limit,
        Limits::default(),
    )
}

/// Memory and work budgets of one inspection. Tests lower them to reach
/// each budget with small inputs.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Memory for grouping or numbering one bucket.
    pub bucket_bytes: usize,
    /// Memory for the value numbers of tuple columns.
    pub tuple_bytes: u64,
    /// Rows visited to build tuple indexes.
    pub tuple_visits: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            bucket_bytes: BUCKET_BYTES,
            tuple_bytes: tuples::TUPLE_BYTES,
            tuple_visits: tuples::MAX_VISITS,
        }
    }
}

/// [`analyze`] with other budgets.
/// # Errors
/// As [`analyze`].
pub fn analyze_with<R, E, F, S: Scratch + ?Sized>(
    child: usize,
    members: usize,
    mut open: impl FnMut(usize) -> Result<R, F>,
    scratch: &mut S,
    spill_limit: u64,
    limits: Limits,
) -> Result<Inventory, Error>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    let bucket_bytes = limits.bucket_bytes;
    if members < 2 || !(1..=members).contains(&child) {
        return Err(Error::Selection);
    }
    let mut spill = Spill::new(scratch, spill_limit);
    let mut layout = Layout::new(child, members);
    let mut dropped: Vec<Dropped> = Vec::new();
    for member in std::iter::once(child).chain((1..=members).filter(|n| *n != child)) {
        let rows = open(member).map_err(|_| Error::Table(member, 1))?;
        // Without the child there is nothing to compare a peer against.
        let child_out = dropped.first().is_some_and(|d| d.member == child);
        let admit = |width| {
            if child_out {
                Some(Budget::Spill)
            } else {
                layout.fits(width)
            }
        };
        let (profiles, budget) = spill.member(member, rows, admit)?;
        match budget {
            // A left-out member keeps no profile, so the records it already
            // spilled match no column when the buckets are grouped.
            Some(budget) => dropped.push(Dropped {
                member,
                columns: profiles.len(),
                budget,
            }),
            None => layout.add(member, profiles)?,
        }
    }
    spill.flush()?;
    let mut counters = Counters::new(&layout);
    // Buckets stay until the tuples have numbered their values.
    for (bucket, size) in spill.sizes.iter().copied().enumerate() {
        match usize::try_from(size) {
            Ok(0) => {}
            Ok(size) if size <= bucket_bytes => {
                let bytes = spill
                    .scratch
                    .read(bucket, 0, size)
                    .map_err(|_| Error::Scratch)?;
                counters.bucket(&mut layout, &bytes)?;
            }
            _ => {
                let mut large = Large {
                    scratch: &mut *spill.scratch,
                    bucket,
                    budget: bucket_bytes,
                };
                large.group(&mut counters, &mut layout, 1, 0)?;
            }
        }
    }
    let mut pairs = counters.pairs(&layout);
    let buckets = spill.sizes.iter().map(|size| *size > 0);
    let filled: Vec<usize> = (0..)
        .zip(buckets)
        .filter_map(|(b, f)| f.then_some(b))
        .collect();
    dropped.extend(tuples::extend(
        &mut pairs,
        &mut *spill.scratch,
        &filled,
        limits,
    )?);
    for bucket in filled {
        spill.scratch.remove(bucket).map_err(|_| Error::Scratch)?;
    }
    assess_by_coverage(&mut pairs);
    if !dropped.is_empty() {
        // A left-out column could have competed with any of them.
        for pair in &mut pairs {
            if matches!(
                pair.assessment,
                Assessment::Candidate | Assessment::CandidateWithOrphans
            ) {
                pair.assessment = Assessment::Ambiguous;
            }
        }
    }
    Ok(Inventory {
        version: VERSION,
        pairs,
        paths: None,
        coverage: Some(Coverage {
            complete: dropped.is_empty(),
            dropped,
            nulls: Nulls::NeverEqual,
            weights: WEIGHTS,
            orphans: ORPHANS,
        }),
    })
}

/// Buffers emissions per bucket and hands them to the scratch port.
struct Spill<'s, S: ?Sized> {
    scratch: &'s mut S,
    buffers: Vec<Vec<u8>>,
    /// Bytes of each bucket, buffered or written.
    sizes: Vec<u64>,
    written: u64,
    limit: u64,
}

impl<'s, S: Scratch + ?Sized> Spill<'s, S> {
    fn new(scratch: &'s mut S, limit: u64) -> Self {
        Self {
            scratch,
            buffers: vec![Vec::new(); BUCKETS],
            sizes: vec![0; BUCKETS],
            written: 0,
            limit,
        }
    }

    /// Reads one member completely, emitting every nonblank cell until a
    /// budget leaves the member out; `admit` decides from its width.
    fn member<E>(
        &mut self,
        member: usize,
        rows: impl IntoIterator<Item = Result<Vec<String>, E>>,
        admit: impl FnOnce(usize) -> Option<Budget>,
    ) -> Result<(Vec<Column>, Option<Budget>), Error> {
        let mut rows = rows.into_iter();
        let Some(Ok(header)) = rows.next() else {
            return Err(Error::Table(member, 1));
        };
        let width = header.len();
        if width == 0 || width > MAX_TABLE_COLUMNS {
            return Err(Error::Table(member, 1));
        }
        let mut budget = admit(width);
        let mut profiles: Vec<_> = (1..=width)
            .map(|column| Column::new(member, column, None))
            .collect();
        for (number, row) in (2..).zip(rows) {
            let row = row.map_err(|_| Error::Table(member, number))?;
            if number > MAX_TABLE_ROWS || row.len() != width {
                return Err(Error::Table(member, number));
            }
            for (profile, value) in profiles.iter_mut().zip(row) {
                profile.rows += 1;
                if value.trim().is_empty() {
                    profile.blank += 1;
                } else if budget.is_none() && !self.emit(member, profile.column, number, &value)? {
                    budget = Some(Budget::Spill);
                }
            }
        }
        Ok((profiles, budget))
    }

    /// Spills one cell, or returns false when it would pass the spill budget.
    fn emit(&mut self, member: usize, column: usize, row: u64, value: &str) -> Result<bool, Error> {
        let digest = Sha256::digest(value.as_bytes());
        let bucket = usize::from(digest.as_slice().first().copied().unwrap_or_default());
        let member = u16::try_from(member).map_err(|_| Error::Selection)?;
        let column = u16::try_from(column).map_err(|_| Error::Table(member.into(), 1))?;
        let length = u32::try_from(value.len()).map_err(|_| Error::Budget)?;
        let record = u64::try_from(HEADER_BYTES + value.len()).map_err(|_| Error::Budget)?;
        let written = self.written.saturating_add(record);
        if written > self.limit {
            return Ok(false);
        }
        self.written = written;
        if let Some(size) = self.sizes.get_mut(bucket) {
            *size += record;
        }
        // The bucket comes from one byte, and there are 256 buffers.
        let buffer = self.buffers.get_mut(bucket).ok_or(Error::Budget)?;
        buffer.extend_from_slice(&member.to_le_bytes());
        buffer.extend_from_slice(&column.to_le_bytes());
        buffer.extend_from_slice(&row.to_le_bytes());
        buffer.extend_from_slice(&length.to_le_bytes());
        buffer.extend_from_slice(value.as_bytes());
        if buffer.len() >= FLUSH_BYTES {
            self.scratch
                .append(bucket, buffer)
                .map_err(|_| Error::Scratch)?;
            buffer.clear();
        }
        Ok(true)
    }

    fn flush(&mut self) -> Result<(), Error> {
        for (bucket, buffer) in self.buffers.iter_mut().enumerate() {
            if !buffer.is_empty() {
                self.scratch
                    .append(bucket, buffer)
                    .map_err(|_| Error::Scratch)?;
            }
            *buffer = Vec::new();
        }
        Ok(())
    }
}

/// Column profiles and where each parent column sits among all parents.
struct Layout {
    child: usize,
    /// Profiles by member, one-based member minus one.
    profiles: Vec<Vec<Column>>,
    /// First parent position of each member; `None` for the child.
    offsets: Vec<Option<usize>>,
    /// Parent columns seen so far.
    parents: usize,
}

impl Layout {
    fn new(child: usize, members: usize) -> Self {
        Self {
            child,
            profiles: vec![Vec::new(); members],
            offsets: vec![None; members],
            parents: 0,
        }
    }

    fn add(&mut self, member: usize, profiles: Vec<Column>) -> Result<(), Error> {
        let index = member.checked_sub(1).ok_or(Error::Selection)?;
        if member != self.child {
            *self.offsets.get_mut(index).ok_or(Error::Selection)? = Some(self.parents);
            self.parents += profiles.len();
        }
        *self.profiles.get_mut(index).ok_or(Error::Selection)? = profiles;
        Ok(())
    }

    /// Whether a peer of `width` columns keeps the pairs within budget. The
    /// child comes first, when no parent column exists yet.
    fn fits(&self, width: usize) -> Option<Budget> {
        let pairs = self
            .child_width()
            .saturating_mul(self.parents.saturating_add(width));
        (pairs > MAX_PAIRS).then_some(Budget::Pairs)
    }

    fn child_width(&self) -> usize {
        self.child
            .checked_sub(1)
            .and_then(|index| self.profiles.get(index))
            .map_or(0, Vec::len)
    }

    fn profile(&mut self, member: usize, column: usize) -> Option<&mut Column> {
        self.profiles
            .get_mut(member.checked_sub(1)?)?
            .get_mut(column.checked_sub(1)?)
    }

    fn parent(&self, member: usize, column: usize) -> Option<usize> {
        let offset = (*self.offsets.get(member.checked_sub(1)?)?)?;
        Some(offset + column.checked_sub(1)?)
    }
}

/// Rows of one value in one column.
#[derive(Clone, Copy)]
struct Occurrence {
    count: u64,
    first: u64,
}

/// Counters for one child column and one parent column.
#[derive(Clone, Copy, Default)]
struct Counter {
    matched: u64,
    multiple: u64,
    first_match: Option<(u64, u64)>,
    first_multiple: Option<u64>,
    first_orphan: Option<u64>,
    /// Distinct child values the parent column does not hold.
    orphan_values: u64,
    weight: u64,
}

/// Every child and parent column pair, filled one value at a time.
struct Counters {
    parents: usize,
    pairs: Vec<Counter>,
    present: Vec<bool>,
    /// Nonblank cells of every kept column.
    cells: u64,
    /// Nonblank cells of each child column, then of each parent position.
    child_cells: Vec<u64>,
    parent_cells: Vec<u64>,
}

type Holder = (u16, u16, Occurrence);

impl Counters {
    fn new(layout: &Layout) -> Self {
        let nonblank = |c: &Column| c.rows.saturating_sub(c.blank);
        let mut child_cells = Vec::new();
        let mut parent_cells = vec![0; layout.parents];
        for (member, columns) in (1..).zip(&layout.profiles) {
            for column in columns {
                if member == layout.child {
                    child_cells.push(nonblank(column));
                } else if let Some(slot) = layout
                    .parent(member, column.column)
                    .and_then(|p| parent_cells.get_mut(p))
                {
                    *slot = nonblank(column);
                }
            }
        }
        Self {
            parents: layout.parents,
            pairs: vec![Counter::default(); layout.child_width() * layout.parents],
            present: vec![false; layout.parents],
            cells: child_cells.iter().chain(&parent_cells).sum(),
            child_cells,
            parent_cells,
        }
    }

    /// Groups one bucket by value and counts each value once.
    fn bucket(&mut self, layout: &mut Layout, bytes: &[u8]) -> Result<(), Error> {
        let mut groups: BTreeMap<(&[u8], u16, u16), Occurrence> = BTreeMap::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let (record, tail) = decode(rest).ok_or(Error::Scratch)?;
            rest = tail;
            let (value, member, column, row) = record;
            groups
                .entry((value, member, column))
                .and_modify(|o| {
                    o.count += 1;
                    o.first = o.first.min(row);
                })
                .or_insert(Occurrence {
                    count: 1,
                    first: row,
                });
        }
        self.groups(layout, groups);
        Ok(())
    }

    /// Counts sorted groups, one value at a time.
    fn groups<'v>(
        &mut self,
        layout: &mut Layout,
        groups: impl IntoIterator<Item = ((&'v [u8], u16, u16), Occurrence)>,
    ) {
        let mut holders: Vec<Holder> = Vec::new();
        let mut current: Option<&[u8]> = None;
        for ((value, member, column), occurrence) in groups {
            if current.is_some_and(|c| c != value) {
                self.value(layout, current.unwrap_or_default(), &holders);
                holders.clear();
            }
            current = Some(value);
            holders.push((member, column, occurrence));
        }
        if let Some(value) = current {
            self.value(layout, value, &holders);
        }
    }

    /// Updates profiles and every pair for one distinct value.
    fn value(&mut self, layout: &mut Layout, value: &[u8], holders: &[Holder]) {
        let numeric = std::str::from_utf8(value).is_ok_and(integer);
        for &(member, column, _) in holders {
            if let Some(profile) = layout.profile(member.into(), column.into()) {
                profile.distinct += 1;
                profile.numeric_only &= numeric;
            }
        }
        let parents: Vec<_> = holders
            .iter()
            .filter_map(|&(member, column, o)| {
                Some((layout.parent(member.into(), column.into())?, o))
            })
            .collect();
        for &(parent, _) in &parents {
            if let Some(slot) = self.present.get_mut(parent) {
                *slot = true;
            }
        }
        // Cells holding the value in kept columns; a left-out member's
        // records match no profile and do not count.
        let holding: u64 = holders
            .iter()
            .filter(|&&(member, column, _)| {
                usize::from(member) == layout.child
                    || layout.parent(member.into(), column.into()).is_some()
            })
            .map(|(.., o)| o.count)
            .sum();
        let child = holders
            .iter()
            .filter(|(member, ..)| usize::from(*member) == layout.child);
        for &(_, column, rows) in child {
            let Some(index) = usize::from(column).checked_sub(1) else {
                continue;
            };
            let start = index * self.parents;
            let child_cells = self.child_cells.get(index).copied().unwrap_or_default();
            let Some(row) = self.pairs.get_mut(start..start + self.parents) else {
                continue;
            };
            for &(parent, target) in &parents {
                let Some(counter) = row.get_mut(parent) else {
                    continue;
                };
                let parent_cells = self.parent_cells.get(parent).copied().unwrap_or_default();
                let others = self.cells.saturating_sub(child_cells + parent_cells);
                let elsewhere = holding.saturating_sub(rows.count + target.count);
                counter.weight += value_weight(others, elsewhere);
                if target.count == 1 {
                    counter.matched += rows.count;
                    earliest(&mut counter.first_match, (rows.first, target.first));
                } else {
                    counter.multiple += rows.count;
                    earliest(&mut counter.first_multiple, rows.first);
                }
            }
            for (counter, present) in row.iter_mut().zip(&self.present) {
                if !present {
                    counter.orphan_values += 1;
                    earliest(&mut counter.first_orphan, rows.first);
                }
            }
        }
        for &(parent, _) in &parents {
            if let Some(slot) = self.present.get_mut(parent) {
                *slot = false;
            }
        }
    }

    /// Pairs in the pairwise engine's order: each peer, child column, parent column.
    fn pairs(&self, layout: &Layout) -> Vec<Pair> {
        let empty = Vec::new();
        let child = layout
            .child
            .checked_sub(1)
            .and_then(|index| layout.profiles.get(index))
            .unwrap_or(&empty);
        let mut pairs = Vec::new();
        for (member, columns) in (1..).zip(&layout.profiles) {
            if member == layout.child {
                continue;
            }
            for (index, child) in child.iter().enumerate() {
                for parent in columns {
                    let Some(position) = layout.parent(member, parent.column) else {
                        continue;
                    };
                    let counter = self
                        .pairs
                        .get(index * self.parents + position)
                        .copied()
                        .unwrap_or_default();
                    pairs.push(pair(*child, *parent, counter));
                }
            }
        }
        pairs
    }
}

fn pair(child: Column, parent: Column, counter: Counter) -> Pair {
    let nonblank = child.rows.saturating_sub(child.blank);
    Pair {
        child,
        parent,
        matched: counter.matched,
        orphans: nonblank.saturating_sub(counter.matched + counter.multiple),
        orphan_values: counter.orphan_values,
        multiple: counter.multiple,
        first_match: counter.first_match,
        first_orphan: counter.first_orphan,
        first_multiple: counter.first_multiple,
        cardinality: None,
        weight: Some(counter.weight),
        competing: false,
        share: None,
        assessment: Assessment::Unmapped,
        shorter_outside_review: false,
    }
}

/// A bucket over its memory budget, read back in chunks.
pub(super) struct Large<'s, S: ?Sized> {
    pub(super) scratch: &'s mut S,
    pub(super) bucket: usize,
    pub(super) budget: usize,
}

/// One entry per value, member and column, owning the value.
type Owned = BTreeMap<(Vec<u8>, u16, u16), Occurrence>;

impl<S: Scratch + ?Sized> Large<'_, S> {
    /// Groups the values whose class, the hash's second byte modulo
    /// `classes`, is `class`; splits the class in two when its entries pass
    /// the budget. Every value falls in exactly one class, so counting the
    /// classes one after another counts every value once.
    fn group(
        &mut self,
        counters: &mut Counters,
        layout: &mut Layout,
        classes: usize,
        class: usize,
    ) -> Result<(), Error> {
        if let Some(groups) = self.collect(classes, class)? {
            counters.groups(
                layout,
                groups
                    .iter()
                    .map(|((value, member, column), o)| ((value.as_slice(), *member, *column), *o)),
            );
            return Ok(());
        }
        if classes >= MAX_CLASSES {
            return Err(Error::Budget);
        }
        self.group(counters, layout, classes * 2, class)?;
        self.group(counters, layout, classes * 2, class + classes)
    }

    /// Entries of one class, or `None` once they pass the budget.
    fn collect(&mut self, classes: usize, class: usize) -> Result<Option<Owned>, Error> {
        let mut groups = Owned::new();
        let mut cost = 0_usize;
        let budget = self.budget;
        let complete = self.each(|(value, member, column, row)| {
            if class_of(value, classes) != class {
                return true;
            }
            match groups.entry((value.to_vec(), member, column)) {
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    let o = entry.get_mut();
                    o.count += 1;
                    o.first = o.first.min(row);
                }
                std::collections::btree_map::Entry::Vacant(entry) => {
                    cost = cost.saturating_add(value.len() + GROUP_BYTES);
                    entry.insert(Occurrence {
                        count: 1,
                        first: row,
                    });
                }
            }
            cost <= budget
        })?;
        Ok(complete.then_some(groups))
    }

    /// Visits every record in order until `visit` returns false; returns
    /// whether every record was visited.
    pub(super) fn each(
        &mut self,
        mut visit: impl FnMut(Record<'_>) -> bool,
    ) -> Result<bool, Error> {
        let mut carry: Vec<u8> = Vec::new();
        let mut offset = 0_u64;
        loop {
            let chunk = self
                .scratch
                .read(self.bucket, offset, CHUNK_BYTES)
                .map_err(|_| Error::Scratch)?;
            if chunk.is_empty() {
                break;
            }
            offset += u64::try_from(chunk.len()).map_err(|_| Error::Scratch)?;
            carry.extend_from_slice(&chunk);
            let mut rest = carry.as_slice();
            while let Some((record, tail)) = decode(rest) {
                rest = tail;
                if !visit(record) {
                    return Ok(false);
                }
            }
            carry = rest.to_vec();
        }
        // A record cut short means the scratch storage lost bytes.
        if carry.is_empty() {
            Ok(true)
        } else {
            Err(Error::Scratch)
        }
    }
}

/// Class of a value among `classes`, a power of two up to [`MAX_CLASSES`].
pub(super) fn class_of(value: &[u8], classes: usize) -> usize {
    if classes == 1 {
        return 0;
    }
    let digest = Sha256::digest(value);
    usize::from(digest.as_slice().get(1).copied().unwrap_or_default()) % classes
}

/// Value bytes, member, column and row of one emitted cell.
pub(super) type Record<'a> = (&'a [u8], u16, u16, u64);

/// One record, then the rest.
fn decode(bytes: &[u8]) -> Option<(Record<'_>, &[u8])> {
    let (member, rest) = bytes.split_first_chunk::<2>()?;
    let (column, rest) = rest.split_first_chunk::<2>()?;
    let (row, rest) = rest.split_first_chunk::<8>()?;
    let (length, rest) = rest.split_first_chunk::<4>()?;
    let length = usize::try_from(u32::from_le_bytes(*length)).ok()?;
    let value = rest.get(..length)?;
    let rest = rest.get(length..)?;
    let record = (
        value,
        u16::from_le_bytes(*member),
        u16::from_le_bytes(*column),
        u64::from_le_bytes(*row),
    );
    Some((record, rest))
}
