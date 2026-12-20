// SPDX-License-Identifier: GPL-3.0-or-later
//! Composite keys of two to four columns in one-pass key discovery (ADR 0014,
//! decision 6).
//!
//! After the single columns are counted, a second read of the buckets gives
//! each distinct value of a needed column a number, exact on the value bytes.
//! A vector of those numbers by row is the column's position list index, so
//! a tuple compares numbers in place of values.
use super::{
    Band, Budget, Column, Dropped, Error, Index, MAX_PAIRS, Occurrences, Pair, integer,
    pass::{GROUP_BYTES, Large, Limits, MAX_CLASSES, class_of},
};
use crate::import::scratch::Scratch;
use std::collections::{BTreeMap, BTreeSet};

/// Most columns in a composite key.
const MAX_ARITY: usize = 4;
/// Memory for the value numbers of every needed column, 4 bytes per row.
pub(super) const TUPLE_BYTES: u64 = 256 * 1024 * 1024;
/// Rows visited to build tuple indexes, across the inspection.
pub(super) const MAX_VISITS: u64 = 64_000_000;
/// The bit marking a value number whose value is an integer.
const NUMERIC: u32 = 1 << 31;

type Key = [u32; MAX_ARITY];

/// One child and one parent column whose values meet: the child position
/// and the parent position.
type Link = (usize, usize);

/// Compares the tuples of every peer that has two linked columns and
/// appends them to `pairs`, which holds the single-column comparisons.
/// Returns the peers whose tuples a budget left out.
/// # Errors
/// Refuses failing scratch storage and a bucket whose numbering passes the
/// bucket budget even split into its most classes.
pub(super) fn extend<S: Scratch + ?Sized>(
    pairs: &mut Vec<Pair>,
    scratch: &mut S,
    buckets: &[usize],
    limits: Limits,
) -> Result<Vec<Dropped>, Error> {
    let peers = peers(pairs);
    let mut dropped = Vec::new();
    let mut store = Store {
        limit: limits.tuple_bytes,
        ..Store::default()
    };
    let mut planned = Vec::new();
    for peer in peers {
        if dropped.is_empty() && store.fits(&peer) {
            store.reserve(&peer);
            planned.push(peer);
        } else {
            dropped.push(peer.dropped());
        }
    }
    if planned.is_empty() {
        return Ok(dropped);
    }
    for &bucket in buckets {
        let mut large = Large {
            scratch: &mut *scratch,
            bucket,
            budget: limits.bucket_bytes,
        };
        store.number(&mut large, 1, 0)?;
    }
    let mut visits = Visits {
        done: 0,
        limit: limits.tuple_visits,
    };
    let mut planned = planned.into_iter();
    for peer in planned.by_ref() {
        let start = pairs.len();
        if peer.compare(&store, pairs, &mut visits).is_none() {
            pairs.truncate(start);
            dropped.push(peer.dropped());
            break;
        }
    }
    dropped.extend(planned.map(|peer| peer.dropped()));
    Ok(dropped)
}

/// The linked columns of one parent member, in comparison order.
struct Peer {
    child: usize,
    member: usize,
    child_rows: u64,
    rows: u64,
    links: Vec<Link>,
    /// Frequency weight of each link, which tuples add up.
    weights: BTreeMap<Link, u64>,
    /// Orphan band of each link's single-column pair (ADR 0022).
    bands: BTreeMap<Link, Band>,
}

/// Peers in order, each with the single-column pairs that may start a tuple:
/// the values meet and the parent column is not a complete unique key.
fn peers(pairs: &[Pair]) -> Vec<Peer> {
    let mut peers: Vec<Peer> = Vec::new();
    for pair in pairs {
        let fresh = peers.last().is_none_or(|p| p.member != pair.parent.member);
        if fresh {
            peers.push(Peer {
                child: pair.child.member,
                member: pair.parent.member,
                child_rows: pair.child.rows,
                rows: pair.parent.rows,
                links: Vec::new(),
                weights: BTreeMap::new(),
                bands: BTreeMap::new(),
            });
        }
        if pair.matched + pair.multiple > 0
            && pair.parent.distinct < pair.parent.rows
            && let Some(peer) = peers.last_mut()
        {
            let link = (pair.child.column, pair.parent.column);
            peer.links.push(link);
            peer.weights.insert(link, pair.weight.unwrap_or_default());
            peer.bands.insert(link, pair.band());
        }
    }
    peers.retain(|p| p.pairs_of_two().next().is_some());
    peers
}

impl Peer {
    /// Two-column tuples in version 2's order: child positions ascend, and
    /// the parent positions differ.
    fn pairs_of_two(&self) -> impl Iterator<Item = (Vec<usize>, Vec<usize>)> + '_ {
        self.links.iter().flat_map(move |&(i, j)| {
            self.links
                .iter()
                .filter(move |&&(k, l)| i < k && j != l)
                .map(move |&(k, l)| (vec![i, k], vec![j, l]))
        })
    }

    fn columns(&self) -> (BTreeSet<usize>, BTreeSet<usize>) {
        let child = self.links.iter().map(|l| l.0).collect();
        let parent = self.links.iter().map(|l| l.1).collect();
        (child, parent)
    }

    fn dropped(&self) -> Dropped {
        Dropped {
            member: self.member,
            columns: self.columns().1.len(),
            budget: Budget::Tuples,
        }
    }

    /// Compares every tuple of this peer, level by level, or `None` when a
    /// budget runs out.
    fn compare(&self, store: &Store, pairs: &mut Vec<Pair>, visits: &mut Visits) -> Option<()> {
        let mut level: Vec<(Vec<usize>, Vec<usize>)> = self.pairs_of_two().collect();
        for arity in 2..=MAX_ARITY {
            let mut grown = BTreeSet::new();
            let mut open = Vec::new();
            for (child, parent) in level {
                if pairs.len() >= MAX_PAIRS {
                    return None;
                }
                visits.done += self.child_rows + self.rows;
                if visits.done > visits.limit {
                    return None;
                }
                let left = store.index(self.child, &child)?;
                let right = store.index(self.member, &parent)?;
                let mut pair = Pair::compare(&left, &right);
                pair.weight = Some(
                    child
                        .iter()
                        .zip(&parent)
                        .map(|(c, p)| self.weights.get(&(*c, *p)).copied().unwrap_or_default())
                        .sum(),
                );
                // Every shorter tuple inside a longer one grew, so only the
                // single columns need checking (ADR 0022, composite keys).
                pair.shorter_outside_review = child.iter().zip(&parent).any(|(c, p)| {
                    !self
                        .bands
                        .get(&(*c, *p))
                        .is_some_and(|band| band.reviewable())
                });
                // A tuple grows only from one whose orphans stay in the
                // review band and whose parent tuple is not yet a complete
                // unique key.
                if pair.covers_for_review()
                    && pair.matched + pair.multiple > 0
                    && pair.parent.distinct < pair.parent.rows
                {
                    grown.insert((child.clone(), parent.clone()));
                    open.push((child, parent));
                }
                pairs.push(pair);
            }
            if arity == MAX_ARITY {
                break;
            }
            level = self.grow(&open, &grown);
        }
        Some(())
    }

    /// Tuples one column longer whose every shorter tuple inside grew.
    fn grow(
        &self,
        open: &[(Vec<usize>, Vec<usize>)],
        grown: &BTreeSet<(Vec<usize>, Vec<usize>)>,
    ) -> Vec<(Vec<usize>, Vec<usize>)> {
        let mut next = Vec::new();
        for (child, parent) in open {
            let last = child.last().copied().unwrap_or_default();
            for &(i, j) in &self.links {
                if i <= last || parent.contains(&j) {
                    continue;
                }
                let child: Vec<usize> = child.iter().copied().chain([i]).collect();
                let parent: Vec<usize> = parent.iter().copied().chain([j]).collect();
                let inside = (0..child.len()).all(|skip| {
                    let without = |v: &[usize]| -> Vec<usize> {
                        (0..)
                            .zip(v)
                            .filter(|(n, _)| *n != skip)
                            .map(|(_, p)| *p)
                            .collect()
                    };
                    grown.contains(&(without(&child), without(&parent)))
                });
                if inside {
                    next.push((child, parent));
                }
            }
        }
        next
    }
}

/// Rows visited to build tuple indexes, and the most allowed.
struct Visits {
    done: u64,
    limit: u64,
}

/// Value numbers by row for each needed column; 0 is a blank cell.
#[derive(Default)]
struct Store {
    columns: BTreeMap<(usize, usize), Vec<u32>>,
    bytes: u64,
    limit: u64,
    next: u32,
}

impl Store {
    fn missing(&self, peer: &Peer) -> (Vec<(usize, usize, u64)>, u64) {
        let (child, parent) = peer.columns();
        let needed: Vec<_> = child
            .into_iter()
            .map(|c| (peer.child, c, peer.child_rows))
            .chain(parent.into_iter().map(|c| (peer.member, c, peer.rows)))
            .filter(|(m, c, _)| !self.columns.contains_key(&(*m, *c)))
            .collect();
        let bytes = needed.iter().map(|(.., rows)| rows.saturating_mul(4)).sum();
        (needed, bytes)
    }

    fn fits(&self, peer: &Peer) -> bool {
        self.bytes.saturating_add(self.missing(peer).1) <= self.limit
    }

    fn reserve(&mut self, peer: &Peer) {
        let (needed, bytes) = self.missing(peer);
        self.bytes = self.bytes.saturating_add(bytes);
        for (member, column, rows) in needed {
            let rows = usize::try_from(rows).unwrap_or_default();
            self.columns.insert((member, column), vec![0; rows]);
        }
    }

    /// Numbers the values of one class of a bucket, splitting the class in
    /// two when its distinct values pass the bucket's budget. A retry
    /// numbers every record of the class again, so no stale number stays.
    fn number<S: Scratch + ?Sized>(
        &mut self,
        large: &mut Large<'_, S>,
        classes: usize,
        class: usize,
    ) -> Result<(), Error> {
        let budget = large.budget;
        let mut seen: BTreeMap<Vec<u8>, u32> = BTreeMap::new();
        let mut cost = 0_usize;
        let mut exhausted = false;
        let complete = large.each(|(value, member, column, row)| {
            if class_of(value, classes) != class {
                return true;
            }
            let key = (usize::from(member), usize::from(column));
            let index = row.checked_sub(2).and_then(|r| usize::try_from(r).ok());
            let Some(index) = index.filter(|i| {
                self.columns
                    .get(&key)
                    .is_some_and(|numbers| *i < numbers.len())
            }) else {
                return true;
            };
            let number = if let Some(number) = seen.get(value) {
                *number
            } else {
                cost = cost.saturating_add(value.len() + GROUP_BYTES);
                let Some(number) = self.fresh(value).filter(|_| cost <= budget) else {
                    exhausted = cost <= budget;
                    return false;
                };
                seen.insert(value.to_vec(), number);
                number
            };
            if let Some(slot) = self.columns.get_mut(&key).and_then(|n| n.get_mut(index)) {
                *slot = number;
            }
            true
        })?;
        if complete {
            return Ok(());
        }
        if exhausted || classes >= MAX_CLASSES {
            return Err(Error::Budget);
        }
        self.number(large, classes * 2, class)?;
        self.number(large, classes * 2, class + classes)
    }

    /// A new value number, with [`NUMERIC`] set for an integer.
    fn fresh(&mut self, value: &[u8]) -> Option<u32> {
        self.next = self.next.checked_add(1).filter(|n| *n < NUMERIC)?;
        let numeric = std::str::from_utf8(value).is_ok_and(integer);
        Some(if numeric {
            self.next | NUMERIC
        } else {
            self.next
        })
    }

    /// The index of one tuple: a row is blank when any component is.
    fn index(&self, member: usize, positions: &[usize]) -> Option<Index<Key>> {
        let columns: Vec<&Vec<u32>> = positions
            .iter()
            .map(|p| self.columns.get(&(member, *p)))
            .collect::<Option<_>>()?;
        let mut profile = Column::new(member, *positions.first()?, positions.get(1).copied());
        profile.third = positions.get(2).copied();
        profile.fourth = positions.get(3).copied();
        let rows = columns.first().map_or(0, |c| c.len());
        let mut values: BTreeMap<Key, Occurrences> = BTreeMap::new();
        for (number, row) in (2..).zip(0..rows) {
            let mut key = [0; MAX_ARITY];
            for (slot, column) in key.iter_mut().zip(&columns) {
                *slot = column.get(row).copied().unwrap_or_default();
            }
            let parts = key.get(..positions.len()).unwrap_or_default();
            profile.rows += 1;
            let missing = parts.iter().filter(|n| **n == 0).count();
            if missing > 0 {
                profile.blank += 1;
                if let Some(partial) = &mut profile.partial {
                    *partial += u64::from(missing < parts.len());
                }
                continue;
            }
            profile.numeric_only &= parts.iter().all(|n| n & NUMERIC != 0);
            values
                .entry(key)
                .or_insert(Occurrences {
                    first: number,
                    count: 0,
                })
                .count += 1;
        }
        profile.distinct = values.len() as u64;
        Some(Index {
            profile,
            values,
            bytes: 0,
        })
    }
}
