// SPDX-License-Identifier: GPL-3.0-or-later
//! Structural evidence over decoded rows from one source set. No role binding.
use super::{MAX_TABLE_COLUMNS, MAX_TABLE_ROWS};
use crate::import::relations::Cardinality;
use serde::Serialize;
use std::collections::{BTreeMap, btree_map::Entry};

mod composite;
pub mod mapping;
pub mod pass;
pub mod roles;
mod tuples;
pub use composite::{Path, discover};

const MAX_PAIRS: usize = 2_048;
const MAX_LOOKUPS: usize = 4_000_000;
const MAX_LOOKUP_BYTES: usize = 256 * 1024 * 1024;

/// Every comparison, including those with no common values.
#[derive(Serialize)]
pub struct Inventory {
    /// Structural rules and budgets.
    pub version: u8,
    /// Ordered by child column, parent member and parent column.
    pub pairs: Vec<Pair>,
    /// Two-step witnesses in version 2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<Path>>,
    /// What version 3 covered and how it treats blanks.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Coverage>,
}

/// Coverage of a version 3 inventory (ADR 0014, decisions 4 and 5).
#[derive(Serialize)]
pub struct Coverage {
    /// Every member was compared. When false, no pair is a `candidate`.
    pub complete: bool,
    /// Members left out, in reading order, with the budget that left them out.
    pub dropped: Vec<Dropped>,
    /// How missing or whitespace-only cells compare.
    pub nulls: Nulls,
}

/// One member that a budget left out of the comparison.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Dropped {
    /// One-based member in the same manifest.
    pub member: usize,
    /// Columns of that member, none of which was compared.
    pub columns: usize,
    /// The budget that was reached.
    pub budget: Budget,
}

/// A named budget of one-pass key discovery.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Budget {
    /// Bytes this inspection may spill to scratch storage.
    Spill,
    /// Child and parent column pairs compared.
    Pairs,
    /// Memory, row visits and comparisons for composite keys. Only the
    /// member's tuples are left out; its single columns stand.
    Tuples,
}

/// Null semantics of an inventory.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Nulls {
    /// A blank cell equals nothing, another blank included.
    NeverEqual,
}

/// Column coordinates and coverage without its label or values.
#[derive(Clone, Copy, Serialize)]
pub struct Column {
    /// One-based member in the same manifest.
    pub member: usize,
    /// One-based column.
    pub column: usize,
    /// Second position for a tuple, in comparison order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second: Option<usize>,
    /// Third position for a tuple of three or four columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub third: Option<usize>,
    /// Fourth position for a tuple of four columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fourth: Option<usize>,
    /// Logical data rows.
    pub rows: u64,
    /// Missing or whitespace-only cells.
    pub blank: u64,
    /// Blank tuples with some but not all components missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial: Option<u64>,
    /// Different nonblank spellings.
    pub distinct: u64,
    /// All nonblank values look like numeric IDs.
    pub numeric_only: bool,
}

/// Structural support only. No outcome authorizes a write.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Assessment {
    /// No overlapping values.
    Unmapped,
    /// The proposed key or reference fails a constraint.
    Incompatible,
    /// Too little evidence, a possible coincidence or competing parents.
    Ambiguous,
    /// Consistent many-to-one pattern for manual review.
    Candidate,
}

/// Child rows partition into blanks, unique matches, orphans and multiple matches.
#[derive(Serialize)]
pub struct Pair {
    /// Potential foreign key.
    pub child: Column,
    /// Potential referenced key.
    pub parent: Column,
    /// Rows referencing exactly one parent.
    pub matched: u64,
    /// Rows with no parent for their nonblank value.
    pub orphans: u64,
    /// Rows referencing multiple parents.
    pub multiple: u64,
    /// First matching logical row numbers (child, parent), counting headers as one.
    pub first_match: Option<(u64, u64)>,
    /// First orphan child row.
    pub first_orphan: Option<u64>,
    /// First child row with an ambiguous parent.
    pub first_multiple: Option<u64>,
    /// Observed multiplicity for references to a complete, unique parent key.
    pub cardinality: Option<Cardinality>,
    /// Another column also contains every nonblank child value.
    pub competing: bool,
    /// Decision after considering the entire set.
    pub assessment: Assessment,
}

/// Value-free failures invalidate the entire comparison.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Unknown child or no peers.
    #[error("select a child in a set of at least two tables")]
    Selection,
    /// The table could not be read completely at its original width.
    #[error("invalid table at member {0}, row {1}")]
    Table(usize, u64),
    /// The analysis exceeded a fixed resource limit.
    #[error("key comparison budget exceeded")]
    Budget,
    /// Temporary bucket storage failed or returned unreadable bytes.
    #[error("key comparison scratch storage failed")]
    Scratch,
}

struct Occurrences {
    first: u64,
    count: u64,
}

impl Column {
    fn new(member: usize, column: usize, second: Option<usize>) -> Self {
        Self {
            member,
            column,
            second,
            third: None,
            fourth: None,
            rows: 0,
            blank: 0,
            partial: second.map(|_| 0),
            distinct: 0,
            numeric_only: true,
        }
    }

    /// One-based positions of every component, in comparison order.
    pub fn components(&self) -> impl Iterator<Item = usize> {
        [Some(self.column), self.second, self.third, self.fourth]
            .into_iter()
            .flatten()
    }

    fn positions(&self) -> (usize, Option<usize>, Option<usize>, Option<usize>) {
        (self.column, self.second, self.third, self.fourth)
    }
}

fn integer(value: &str) -> bool {
    let text = value.trim();
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    !digits.is_empty() && digits.chars().all(char::is_numeric)
}

struct Index<K = Box<str>> {
    profile: Column,
    values: BTreeMap<K, Occurrences>,
    bytes: usize,
}

fn index<E>(
    member: usize,
    rows: impl IntoIterator<Item = Result<Vec<String>, E>>,
) -> Result<Vec<Index>, Error> {
    let mut rows = rows.into_iter();
    let Some(Ok(header)) = rows.next() else {
        return Err(Error::Table(member, 1));
    };
    let width = header.len();
    if width == 0 || width > MAX_TABLE_COLUMNS {
        return Err(Error::Table(member, 1));
    }
    let mut fields: Vec<_> = (1..=width)
        .map(|column| Index {
            profile: Column::new(member, column, None),
            values: BTreeMap::new(),
            bytes: 0,
        })
        .collect();
    let (mut entries, mut bytes) = (0, 0);
    for (number, row) in (2..).zip(rows) {
        let row = row.map_err(|_| Error::Table(member, number))?;
        if number > MAX_TABLE_ROWS || row.len() != width {
            return Err(Error::Table(member, number));
        }
        for (field, value) in fields.iter_mut().zip(row) {
            let profile = &mut field.profile;
            profile.rows += 1;
            if value.trim().is_empty() {
                profile.blank += 1;
                continue;
            }
            match field.values.entry(value.into_boxed_str()) {
                Entry::Occupied(mut entry) => entry.get_mut().count += 1,
                Entry::Vacant(entry) => {
                    entries += 1;
                    bytes += entry.key().len();
                    if entries > 400_000 || bytes > 48 * 1024 * 1024 {
                        return Err(Error::Budget);
                    }
                    field.bytes += entry.key().len();
                    profile.distinct += 1;
                    profile.numeric_only &= integer(entry.key());
                    entry.insert(Occurrences {
                        first: number,
                        count: 1,
                    });
                }
            }
        }
    }
    Ok(fields)
}

fn earliest<T: Ord>(slot: &mut Option<T>, value: T) {
    if slot.as_ref().is_none_or(|old| &value < old) {
        *slot = Some(value);
    }
}

impl Pair {
    fn compare<K: Ord>(child: &Index<K>, parent: &Index<K>) -> Self {
        let mut pair = Self {
            child: child.profile,
            parent: parent.profile,
            matched: 0,
            orphans: 0,
            multiple: 0,
            first_match: None,
            first_orphan: None,
            first_multiple: None,
            cardinality: None,
            competing: false,
            assessment: Assessment::Unmapped,
        };
        for (key, rows) in &child.values {
            match parent.values.get(key) {
                None => {
                    pair.orphans += rows.count;
                    earliest(&mut pair.first_orphan, rows.first);
                }
                Some(target) if target.count == 1 => {
                    pair.matched += rows.count;
                    earliest(&mut pair.first_match, (rows.first, target.first));
                }
                Some(_) => {
                    pair.multiple += rows.count;
                    earliest(&mut pair.first_multiple, rows.first);
                }
            }
        }
        pair
    }

    fn covers(&self) -> bool {
        self.orphans == 0 && self.child.distinct > 0
    }

    fn assess(&mut self, alternatives: usize) {
        if self.matched + self.multiple == 0 {
            return;
        }
        self.competing = self.covers() && alternatives > 1;
        if self.orphans != 0 || self.parent.distinct != self.parent.rows {
            self.assessment = Assessment::Incompatible;
            return;
        }
        let repeated = self.child.distinct < self.matched;
        self.cardinality = Some(if repeated {
            Cardinality::ManyToOne
        } else {
            Cardinality::OneToOne
        });
        self.assessment = if self.competing
            || !repeated
            || self.child.blank > 0
            || self.child.distinct < 3
            || self.child.numeric_only
        {
            Assessment::Ambiguous
        } else {
            Assessment::Candidate
        };
    }
}

/// Compare one child against every other table, opening each member once.
/// The adapter bounds decoded cells and bytes and verifies the source set.
/// # Errors
/// Refuses an invalid selection, incomplete or ragged input and exhausted budgets.
pub fn analyze<R, E, F>(
    child: usize,
    members: usize,
    mut open: impl FnMut(usize) -> Result<R, F>,
) -> Result<Inventory, Error>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    if members < 2 || !(1..=members).contains(&child) {
        return Err(Error::Selection);
    }
    let mut read = |n| index(n, open(n).map_err(|_| Error::Table(n, 1))?);
    let fields = read(child)?;
    let mut pairs = Vec::new();
    let (mut lookups, mut bytes) = (0, 0);
    for member in (1..=members).filter(|n| *n != child) {
        let parents = read(member)?;
        for field in &fields {
            for parent in &parents {
                lookups += field.values.len();
                bytes += field.bytes;
                if pairs.len() >= MAX_PAIRS || lookups > MAX_LOOKUPS || bytes > MAX_LOOKUP_BYTES {
                    return Err(Error::Budget);
                }
                pairs.push(Pair::compare(field, parent));
            }
        }
    }
    assess(&mut pairs);
    Ok(Inventory {
        version: 1,
        pairs,
        paths: None,
        coverage: None,
    })
}

fn assess(pairs: &mut [Pair]) {
    // A late alternative can veto the first pair, even on a different table.
    pairs.sort_by_key(|p| p.child.positions());
    for group in pairs.chunk_by_mut(|a, b| a.child.positions() == b.child.positions()) {
        let alternatives = group.iter().filter(|p| p.covers()).count();
        for pair in group {
            pair.assess(alternatives);
        }
    }
}
