// SPDX-License-Identifier: GPL-3.0-or-later
//! Paths of version 3: one analysis per member, witnesses by reading again.
//!
//! The child is analyzed once, then each direct candidate parent once, with
//! the same scratch storage. A path joins a candidate from the child to a
//! middle member with a candidate from that member onward. A candidate has
//! no blank child key and no orphan, so its witness is the first match of
//! the first comparison, read again from the middle and third members one
//! row at a time, never by holding a whole member.
use super::{
    Assessment, Column, Coverage, Error, Inventory, Pair, Path,
    pass::{Limits, analyze_with},
};
use crate::import::scratch::Scratch;
use std::collections::{BTreeMap, BTreeSet};

/// Paths a report may hold, as in version 2.
const MAX_PATHS: usize = 256;

/// Discover references from `child`, each candidate parent's references and
/// the paths between them, as version 3 (ADR 0014).
/// # Errors
/// As [`super::pass::analyze`], and more than 256 paths refuse.
pub fn discover<R, E, F, S: Scratch + ?Sized>(
    child: usize,
    members: usize,
    open: impl FnMut(usize) -> Result<R, F>,
    scratch: &mut S,
    spill_limit: u64,
) -> Result<Inventory, Error>
where
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    discover_with(
        child,
        members,
        open,
        scratch,
        spill_limit,
        Limits::default(),
    )
}

/// [`discover`] with other budgets.
/// # Errors
/// As [`discover`].
pub fn discover_with<R, E, F, S: Scratch + ?Sized>(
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
    let root = analyze_with(child, members, &mut open, scratch, spill_limit, limits)?;
    let mut pairs = root.pairs;
    let mut coverage = root.coverage.ok_or(Error::Selection)?;
    let direct = pairs.len();
    let parents: BTreeSet<usize> = pairs
        .iter()
        .filter(|p| matches!(p.assessment, Assessment::Candidate))
        .map(|p| p.parent.member)
        .collect();
    for parent in parents {
        let hop = analyze_with(parent, members, &mut open, scratch, spill_limit, limits)?;
        merge(&mut coverage, hop.coverage.ok_or(Error::Selection)?);
        pairs.extend(hop.pairs);
    }
    let paths = if coverage.complete {
        let routes = routes(child, &pairs, direct);
        Reader { open: &mut open }.witnesses(&pairs, &routes)?
    } else {
        // A left-out member could have competed with any comparison.
        for pair in &mut pairs {
            if matches!(pair.assessment, Assessment::Candidate) {
                pair.assessment = Assessment::Ambiguous;
            }
        }
        Vec::new()
    };
    Ok(Inventory {
        version: 3,
        pairs,
        paths: Some(paths),
        coverage: Some(coverage),
    })
}

/// Fold one analysis's coverage into the report's.
fn merge(coverage: &mut Coverage, other: Coverage) {
    coverage.complete &= other.complete;
    for dropped in other.dropped {
        if !coverage.dropped.contains(&dropped) {
            coverage.dropped.push(dropped);
        }
    }
}

/// Positions in `pairs` of each candidate from the child and each candidate
/// from its parent onward to a third member, in that order.
fn routes(child: usize, pairs: &[Pair], direct: usize) -> Vec<(usize, usize)> {
    let candidate = |p: &Pair| matches!(p.assessment, Assessment::Candidate);
    let mut routes = Vec::new();
    for (i, first) in pairs.iter().enumerate().take(direct) {
        if !candidate(first) {
            continue;
        }
        for (j, next) in pairs.iter().enumerate().skip(direct) {
            if next.child.member == first.parent.member
                && next.parent.member != child
                && candidate(next)
            {
                routes.push((i, j));
            }
        }
    }
    routes
}

/// The key of a column or tuple in one row, or `None` when any component
/// is blank: a blank never equals anything.
pub(super) fn key(column: &Column, row: &[String]) -> Result<Option<Vec<String>>, Error> {
    let mut values = Vec::new();
    for position in column.components() {
        let value = position
            .checked_sub(1)
            .and_then(|i| row.get(i))
            .ok_or(Error::Table(column.member, 1))?;
        if value.trim().is_empty() {
            return Ok(None);
        }
        values.push(value.clone());
    }
    Ok(Some(values))
}

/// Reads members again to find witness rows.
struct Reader<'o, O> {
    open: &'o mut O,
}

impl<O, R, E, F> Reader<'_, O>
where
    O: FnMut(usize) -> Result<R, F>,
    R: IntoIterator<Item = Result<Vec<String>, E>>,
{
    /// Visit every data row of `member` with its logical number until
    /// `visit` returns `false`.
    fn each(
        &mut self,
        member: usize,
        mut visit: impl FnMut(u64, &[String]) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        let mut rows = (self.open)(member)
            .map_err(|_| Error::Table(member, 1))?
            .into_iter();
        rows.next()
            .ok_or(Error::Table(member, 1))?
            .map_err(|_| Error::Table(member, 1))?;
        for (number, row) in (2..).zip(rows) {
            let row = row.map_err(|_| Error::Table(member, number))?;
            if !visit(number, &row)? {
                break;
            }
        }
        Ok(())
    }

    /// One witness per route that has one, in route order.
    fn witnesses(&mut self, pairs: &[Pair], routes: &[(usize, usize)]) -> Result<Vec<Path>, Error> {
        let pair = |i: usize| pairs.get(i).ok_or(Error::Selection);
        // The first matched child row and its middle row, read once per
        // middle member. Every row before it is blank or matches nothing.
        let mut onward: Vec<Option<(u64, u64, Vec<String>)>> = vec![None; routes.len()];
        let mut middles: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (r, &(i, _)) in routes.iter().enumerate() {
            middles.entry(pair(i)?.parent.member).or_default().push(r);
        }
        for (middle, wanted) in middles {
            let mut by_row: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
            for &r in &wanted {
                let (i, _) = routes.get(r).copied().ok_or(Error::Selection)?;
                let (_, via) = pair(i)?.first_match.ok_or(Error::Selection)?;
                by_row.entry(via).or_default().push(r);
            }
            let last = by_row.keys().next_back().copied().unwrap_or(0);
            self.each(middle, |number, row| {
                for &r in by_row.get(&number).into_iter().flatten() {
                    let (i, j) = routes.get(r).copied().ok_or(Error::Selection)?;
                    let (start, _) = pair(i)?.first_match.ok_or(Error::Selection)?;
                    // A candidate has no blank child key, so the middle row has one.
                    let value = key(&pair(j)?.child, row)?.ok_or(Error::Selection)?;
                    if let Some(slot) = onward.get_mut(r) {
                        *slot = Some((start, number, value));
                    }
                }
                Ok(number < last)
            })?;
        }
        let ends = self.ends(pairs, routes, &onward)?;
        let mut paths = Vec::new();
        for ((&(i, j), found), end) in routes.iter().zip(&onward).zip(ends) {
            if let (Some((start, via, _)), Some(end)) = (found, end) {
                if paths.len() >= MAX_PATHS {
                    return Err(Error::Budget);
                }
                paths.push(Path {
                    first: i + 1,
                    next: j + 1,
                    rows: [*start, *via, end],
                });
            }
        }
        Ok(paths)
    }

    /// The first row of each route's third member with its onward key.
    fn ends(
        &mut self,
        pairs: &[Pair],
        routes: &[(usize, usize)],
        onward: &[Option<(u64, u64, Vec<String>)>],
    ) -> Result<Vec<Option<u64>>, Error> {
        let mut ends = vec![None; routes.len()];
        let mut targets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (r, (&(_, j), found)) in routes.iter().zip(onward).enumerate() {
            if found.is_some() {
                let target = pairs.get(j).ok_or(Error::Selection)?.parent.member;
                targets.entry(target).or_default().push(r);
            }
        }
        for (target, wanted) in targets {
            let mut open = wanted.len();
            self.each(target, |number, row| {
                for &r in &wanted {
                    let (Some(Some((_, _, value))), Some(slot)) = (onward.get(r), ends.get_mut(r))
                    else {
                        continue;
                    };
                    if slot.is_some() {
                        continue;
                    }
                    let (_, j) = routes.get(r).copied().ok_or(Error::Selection)?;
                    let parent = &pairs.get(j).ok_or(Error::Selection)?.parent;
                    if key(parent, row)?.as_ref() == Some(value) {
                        *slot = Some(number);
                        open -= 1;
                    }
                }
                Ok(open > 0)
            })?;
            if open > 0 {
                // A candidate has no orphans, so its parent must hold the key.
                return Err(Error::Selection);
            }
        }
        Ok(ends)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::evidence::keys::{Budget, Dropped, Nulls, ORPHANS, WEIGHTS};

    fn coverage(complete: bool, dropped: Vec<Dropped>) -> Coverage {
        Coverage {
            complete,
            dropped,
            nulls: Nulls::NeverEqual,
            weights: WEIGHTS,
            orphans: ORPHANS,
        }
    }

    #[test]
    fn an_incomplete_hop_makes_the_report_incomplete_and_lists_each_drop_once() {
        let spill = Dropped {
            member: 3,
            columns: 2,
            budget: Budget::Spill,
        };
        let tuples = Dropped {
            member: 4,
            columns: 1,
            budget: Budget::Tuples,
        };
        let mut report = coverage(true, Vec::new());
        merge(&mut report, coverage(true, Vec::new()));
        assert!(report.complete);
        merge(&mut report, coverage(false, vec![spill]));
        merge(&mut report, coverage(false, vec![spill, tuples]));
        assert!(!report.complete);
        assert_eq!(report.dropped, vec![spill, tuples]);
    }
}
