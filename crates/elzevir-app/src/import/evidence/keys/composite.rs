// SPDX-License-Identifier: GPL-3.0-or-later
//! Tuple comparisons and witnesses across three tables in a single verified set.
use super::{
    Assessment, Column, Error, Index, Inventory, MAX_LOOKUP_BYTES, MAX_LOOKUPS, MAX_PAIRS,
    MAX_TABLE_COLUMNS, MAX_TABLE_ROWS, Occurrences, Pair, assess, integer,
};
use crate::import::{batches::MAX_SOURCE_MEMBERS, evidence};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const MAX_CELLS: usize = 2_000_000;
const MAX_BYTES: usize = 48 * 1024 * 1024;
const MAX_PATHS: usize = 256;

/// One observed route through two independently supported comparisons.
#[derive(Serialize)]
pub struct Path {
    /// One-based comparison from the selected child.
    pub first: usize,
    /// One-based comparison from the intermediate table.
    pub next: usize,
    /// Logical rows in the selected, intermediate and final tables (header is one).
    pub rows: [u64; 3],
}

struct Table {
    header: Vec<Box<str>>,
    rows: Vec<Vec<Box<str>>>,
}

#[derive(Default)]
struct Budget {
    cells: usize,
    bytes: usize,
    visits: usize,
    components: usize,
}

impl Budget {
    fn table<E>(
        &mut self,
        member: usize,
        input: impl IntoIterator<Item = Result<Vec<String>, E>>,
    ) -> Result<Table, Error> {
        let mut input = input.into_iter();
        let Some(Ok(header)) = input.next() else {
            return Err(Error::Table(member, 1));
        };
        let width = header.len();
        if !(1..=MAX_TABLE_COLUMNS).contains(&width) {
            return Err(Error::Table(member, 1));
        }
        self.charge(&header)?;
        let mut rows = Vec::new();
        for (number, row) in (2..).zip(input) {
            let row = row.map_err(|_| Error::Table(member, number))?;
            if number > MAX_TABLE_ROWS || row.len() != width {
                return Err(Error::Table(member, number));
            }
            self.charge(&row)?;
            rows.push(row.into_iter().map(String::into_boxed_str).collect());
        }
        Ok(Table {
            header: header.into_iter().map(String::into_boxed_str).collect(),
            rows,
        })
    }

    fn visit(&mut self, (a, b): Key<'_>) -> Result<usize, Error> {
        let size = a.len() + b.map_or(0, str::len);
        self.visits += 1;
        self.components += size;
        if self.visits > MAX_LOOKUPS || self.components > MAX_LOOKUP_BYTES {
            return Err(Error::Budget);
        }
        Ok(size)
    }

    fn charge(&mut self, row: &[String]) -> Result<(), Error> {
        self.cells += row.len();
        self.bytes += row.iter().map(String::len).sum::<usize>();
        if self.cells > MAX_CELLS || self.bytes > MAX_BYTES {
            return Err(Error::Budget);
        }
        Ok(())
    }
}

// Keep the original components separate, even for empty or delimited text.
type Key<'a> = (&'a str, Option<&'a str>);

impl Column {
    fn key<'a>(&self, row: &'a [Box<str>]) -> Result<Key<'a>, Error> {
        let get = |n: usize| row.get(n - 1).map(AsRef::as_ref).ok_or(Error::Selection);
        Ok((get(self.column)?, self.second.map(get).transpose()?))
    }

    fn index<'a>(&self, tables: &'a [Table], budget: &mut Budget) -> Result<Index<Key<'a>>, Error> {
        let table = tables.get(self.member - 1).ok_or(Error::Selection)?;
        let mut profile = Self::new(self.member, self.column, self.second);
        let mut values = BTreeMap::new();
        let mut bytes = 0;
        for (number, row) in (2..).zip(&table.rows) {
            let (a, b) = self.key(row)?;
            bytes += budget.visit((a, b))?;
            profile.rows += 1;
            let missing = a.trim().is_empty();
            let other_missing = b.is_some_and(|v| v.trim().is_empty());
            if missing || other_missing {
                profile.blank += 1;
                if let Some(partial) = &mut profile.partial {
                    *partial += u64::from(missing != other_missing);
                }
                continue;
            }
            profile.numeric_only &= integer(a) && b.is_none_or(integer);
            values
                .entry((a, b))
                .or_insert(Occurrences {
                    first: number,
                    count: 0,
                })
                .count += 1;
        }
        profile.distinct = values.len() as u64;
        Ok(Index {
            profile,
            values,
            bytes,
        })
    }
}

pub(super) struct Search {
    tables: Vec<Table>,
    budget: Budget,
    pub(super) pairs: Vec<Pair>,
}

impl Search {
    pub(super) fn profiles<T>(
        &self,
        project: impl Fn(usize, evidence::Inventory, &[Box<str>]) -> T,
    ) -> Result<Vec<T>, Error> {
        self.tables
            .iter()
            .enumerate()
            .map(|(i, table)| {
                let rows = std::iter::once(&table.header).chain(&table.rows);
                evidence::analyze_rows::<Box<str>, _>(rows.map(Ok::<_, ()>))
                    .map(|profile| project(i + 1, profile, &table.header))
                    .map_err(|_| Error::Table(i + 1, 1))
            })
            .collect()
    }

    pub(super) fn associations(
        &mut self,
        left: Column,
        right: Column,
    ) -> Result<(u64, Option<u64>), Error> {
        let table = self.tables.get(left.member - 1).ok_or(Error::Selection)?;
        let mut seen = BTreeSet::new();
        let mut first_repeat = None;
        for (number, row) in (2..).zip(&table.rows) {
            let keys = (left.key(row)?, right.key(row)?);
            self.budget.visit(keys.0)?;
            self.budget.visit(keys.1)?;
            if !seen.insert(keys) && first_repeat.is_none() {
                first_repeat = Some(number);
            }
        }
        Ok((seen.len() as u64, first_repeat))
    }

    fn compare(&mut self, child: Column, parent: Column) -> Result<(), Error> {
        if self.pairs.len() >= MAX_PAIRS {
            return Err(Error::Budget);
        }
        let left = child.index(&self.tables, &mut self.budget)?;
        let right = parent.index(&self.tables, &mut self.budget)?;
        self.pairs.push(Pair::compare(&left, &right));
        Ok(())
    }

    fn compare_from(&mut self, member: usize) -> Result<(), Error> {
        let start = self.pairs.len();
        let width = self
            .tables
            .get(member - 1)
            .ok_or(Error::Selection)?
            .header
            .len();
        for peer in (1..=self.tables.len()).filter(|n| *n != member) {
            let other = self
                .tables
                .get(peer - 1)
                .ok_or(Error::Selection)?
                .header
                .len();
            let base = self.pairs.len();
            for i in 1..=width {
                for j in 1..=other {
                    self.compare(Column::new(member, i, None), Column::new(peer, j, None))?;
                }
            }
            // Each component must overlap. A complete unique parent column
            // already identifies its rows without another component.
            let eligible: Vec<_> = self
                .pairs
                .iter()
                .skip(base)
                .filter(|p| p.matched + p.multiple > 0 && p.parent.distinct < p.parent.rows)
                .map(|p| (p.child.column, p.parent.column))
                .collect();
            for &(i, j) in &eligible {
                for &(k, l) in &eligible {
                    if i < k && j != l {
                        self.compare(
                            Column::new(member, i, Some(k)),
                            Column::new(peer, j, Some(l)),
                        )?;
                    }
                }
            }
        }
        assess(self.pairs.get_mut(start..).ok_or(Error::Selection)?);
        Ok(())
    }

    fn paths(&mut self, direct: usize) -> Result<Vec<Path>, Error> {
        let mut paths = Vec::new();
        for (i, first) in self.pairs.iter().take(direct).enumerate() {
            if !matches!(first.assessment, Assessment::Candidate) {
                continue;
            }
            let (start, via) = first.first_match.ok_or(Error::Selection)?;
            let offset = usize::try_from(via - 2).map_err(|_| Error::Selection)?;
            let row = self
                .tables
                .get(first.parent.member - 1)
                .and_then(|t| t.rows.get(offset))
                .ok_or(Error::Selection)?;
            for (j, next) in self.pairs.iter().enumerate().skip(direct) {
                if next.child.member != first.parent.member
                    || next.parent.member == first.child.member
                    || !matches!(next.assessment, Assessment::Candidate)
                {
                    continue;
                }
                if paths.len() >= MAX_PATHS {
                    return Err(Error::Budget);
                }
                // The next edge's first match can be on a different row.
                let key = next.child.key(row)?;
                let target = next.parent.index(&self.tables, &mut self.budget)?;
                let end = target.values.get(&key).ok_or(Error::Selection)?.first;
                paths.push(Path {
                    first: i + 1,
                    next: j + 1,
                    rows: [start, via, end],
                });
            }
        }
        Ok(paths)
    }
}

pub(super) fn direct<R, E, F>(
    child: usize,
    members: usize,
    mut open: impl FnMut(usize) -> Result<R, F>,
) -> Result<Search, Error>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    if !(2..=MAX_SOURCE_MEMBERS).contains(&members) || !(1..=members).contains(&child) {
        return Err(Error::Selection);
    }
    let mut budget = Budget::default();
    let mut tables = Vec::new();
    for n in 1..=members {
        tables.push(budget.table(n, open(n).map_err(|_| Error::Table(n, 1))?)?);
    }
    let mut search = Search {
        tables,
        budget,
        pairs: Vec::new(),
    };
    search.compare_from(child)?;
    Ok(search)
}

/// Discover single and composite references and one further hop from their parents.
/// The adapter verifies the set and supplies a decoded header and rows per member.
/// # Errors
/// Any invalid input, read failure or budget excess invalidates the entire report.
pub fn discover<R, E, F>(
    child: usize,
    members: usize,
    open: impl FnMut(usize) -> Result<R, F>,
) -> Result<Inventory, Error>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    let mut search = direct(child, members, open)?;
    let direct = search.pairs.len();
    let parents: BTreeSet<_> = search
        .pairs
        .iter()
        .filter(|p| matches!(p.assessment, Assessment::Candidate))
        .map(|p| p.parent.member)
        .collect();
    for parent in parents {
        search.compare_from(parent)?;
    }
    let paths = search.paths(direct)?;
    Ok(Inventory {
        version: 2,
        pairs: search.pairs,
        paths: Some(paths),
        coverage: None,
    })
}
