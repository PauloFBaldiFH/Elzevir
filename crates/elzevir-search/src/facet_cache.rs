// SPDX-License-Identifier: GPL-3.0-or-later
//! The facet counts of the searches asked lately (docs/specs/catalog/facets.md, item 12a;
//! docs/performance/2026-12-otimizacao.md, step 6).
//!
//! A search repeated before the next commit has the same counts, and counting them is
//! most of what a broad search costs. The counts are kept by what was asked, up to a
//! limit in bytes; past it the search asked longest ago leaves first. All of them are
//! dropped when the index is read at a new generation.

use std::collections::{BTreeMap, HashMap};
use std::mem::size_of;
use std::sync::{Arc, Mutex, PoisonError};

use elzevir_app::field_search::FieldQuery;
use elzevir_app::search::{
    DayRange, Facet, FacetCounts, FacetValue, Filter, SearchQuery, SearchScope, YearRange,
};

/// The most bytes of counts and keys kept.
pub(crate) const LIMIT: usize = 20 << 20;

/// What a count depends on. The order of the hits does not change it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    /// The words typed, without the spaces around them.
    text: Box<str>,
    /// The advanced rows.
    rows: Option<FieldQuery>,
    /// The filters counted under, in the order asked.
    filters: Box<[Filter]>,
    /// The filters of the whole request, whose chosen values the counts keep.
    chosen: Box<[Filter]>,
    /// The years kept.
    years: Option<YearRange>,
    /// The acquisition days kept.
    acquired: Option<DayRange>,
    /// Who asks: each sees other records, and the staff its own facets.
    scope: SearchScope,
    /// The facet counted alone, or every facet.
    only: Option<Facet>,
}

impl Key {
    /// The key of the counts of `narrowed` for `scope`, of `only` or of every facet, in a
    /// request whose filters are `chosen`.
    pub(crate) fn of(
        narrowed: &SearchQuery<'_>,
        chosen: &[Filter],
        scope: SearchScope,
        only: Option<Facet>,
    ) -> Self {
        Self {
            text: narrowed.text.trim().into(),
            rows: narrowed.rows.cloned(),
            filters: narrowed.filters.into(),
            chosen: chosen.into(),
            years: narrowed.years,
            acquired: narrowed.acquired,
            scope,
            only,
        }
    }

    /// The bytes the key holds, roughly: its texts and one slot per filter and row.
    fn bytes(&self) -> usize {
        let filters = |filters: &[Filter]| {
            filters
                .iter()
                .map(|filter| size_of::<Filter>() + filter.value.len())
                .sum::<usize>()
        };
        size_of::<Self>()
            + self.text.len()
            + filters(&self.filters)
            + filters(&self.chosen)
            + self.rows.as_ref().map_or(0, rows_bytes)
    }
}

/// The bytes of advanced rows, roughly.
fn rows_bytes(rows: &FieldQuery) -> usize {
    size_of::<FieldQuery>()
        + match rows {
            FieldQuery::Term(term) => term.text.len(),
            FieldQuery::And(left, right)
            | FieldQuery::Or(left, right)
            | FieldQuery::Not(left, right) => rows_bytes(left) + rows_bytes(right),
            FieldQuery::Everything => 0,
        }
}

/// The bytes counts hold, roughly: each value's text and its slot.
fn counts_bytes(counts: &FacetCounts) -> usize {
    size_of::<FacetCounts>()
        + counts
            .facets
            .iter()
            .map(|(_, values)| {
                size_of::<(Facet, Vec<FacetValue>)>()
                    + values
                        .iter()
                        .map(|value| size_of::<FacetValue>() + value.value.len())
                        .sum::<usize>()
            })
            .sum::<usize>()
}

/// The counts kept, by what was asked.
pub(crate) struct FacetCache {
    limit: usize,
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    /// The searcher generation every entry was counted in.
    generation: u64,
    /// The bytes of the entries, as [`Key::bytes`] and [`counts_bytes`] tell them.
    bytes: usize,
    /// The turn given to the last entry read or added.
    turn: u64,
    entries: HashMap<Arc<Key>, Entry>,
    /// The entries by the turn each was last asked in: the first is the next to leave.
    asked: BTreeMap<u64, Arc<Key>>,
}

struct Entry {
    counts: Arc<FacetCounts>,
    bytes: usize,
    turn: u64,
}

impl Kept {
    /// Whether counts of `generation` belong here; a newer generation empties the table.
    fn at(&mut self, generation: u64) -> bool {
        if generation > self.generation {
            *self = Self {
                generation,
                ..Self::default()
            };
        }
        generation == self.generation
    }

    fn next_turn(&mut self) -> u64 {
        self.turn += 1;
        self.turn
    }
}

impl FacetCache {
    /// An empty cache of at most `limit` bytes.
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            limit,
            kept: Mutex::default(),
        }
    }

    /// The counts kept for `key`, counted at `generation`.
    pub(crate) fn get(&self, generation: u64, key: &Key) -> Option<Arc<FacetCounts>> {
        // A poisoned table holds whole entries only: one is added after it is complete.
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if !kept.at(generation) {
            return None;
        }
        let turn = kept.next_turn();
        let (shared, entry) = kept.entries.get_key_value(key)?;
        let (shared, counts, before) = (Arc::clone(shared), Arc::clone(&entry.counts), entry.turn);
        kept.asked.remove(&before);
        kept.asked.insert(turn, shared);
        if let Some(entry) = kept.entries.get_mut(key) {
            entry.turn = turn;
        }
        Some(counts)
    }

    /// Keeps `counts` for `key`, counted at `generation`, and lets the searches asked
    /// longest ago go until the limit holds. Counts of an older generation, and counts
    /// larger than the limit, are not kept.
    pub(crate) fn put(&self, generation: u64, key: Key, counts: &Arc<FacetCounts>) {
        let bytes = key.bytes() + counts_bytes(counts);
        if bytes > self.limit {
            return;
        }
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if !kept.at(generation) {
            return;
        }
        let turn = kept.next_turn();
        let key = Arc::new(key);
        let entry = Entry {
            counts: Arc::clone(counts),
            bytes,
            turn,
        };
        if let Some(replaced) = kept.entries.insert(Arc::clone(&key), entry) {
            kept.asked.remove(&replaced.turn);
            kept.bytes = kept.bytes.saturating_sub(replaced.bytes);
        }
        kept.asked.insert(turn, key);
        kept.bytes += bytes;
        while kept.bytes > self.limit {
            let Some((_, oldest)) = kept.asked.pop_first() else {
                break;
            };
            if let Some(left) = kept.entries.remove(&oldest) {
                kept.bytes = kept.bytes.saturating_sub(left.bytes);
            }
        }
    }

    /// The entries kept and their bytes.
    #[cfg(test)]
    fn size(&self) -> (usize, usize) {
        let kept = self.kept.lock().unwrap();
        (kept.entries.len(), kept.bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Key {
        Key {
            text: text.into(),
            rows: None,
            filters: Box::default(),
            chosen: Box::default(),
            years: None,
            acquired: None,
            scope: SearchScope::Public,
            only: None,
        }
    }

    fn counts(families: usize) -> Arc<FacetCounts> {
        Arc::new(FacetCounts {
            families,
            facets: vec![(
                Facet::Language,
                vec![FacetValue {
                    value: "por".to_owned(),
                    families,
                }],
            )],
        })
    }

    /// The bytes of one entry of these tests.
    fn entry_bytes() -> usize {
        key("a").bytes() + counts_bytes(&counts(1))
    }

    #[test]
    fn counts_kept_are_given_back_for_the_same_search_only() {
        let cache = FacetCache::new(LIMIT);
        cache.put(1, key("a"), &counts(7));
        assert_eq!(cache.get(1, &key("a")), Some(counts(7)));
        assert_eq!(cache.get(1, &key("b")), None);
        let mut staff = key("a");
        staff.scope = SearchScope::Staff;
        assert_eq!(cache.get(1, &staff), None);
        let mut alone = key("a");
        alone.only = Some(Facet::Language);
        assert_eq!(cache.get(1, &alone), None);
    }

    #[test]
    fn a_new_generation_drops_every_count_and_an_old_one_is_not_kept() {
        let cache = FacetCache::new(LIMIT);
        cache.put(1, key("a"), &counts(7));
        assert_eq!(cache.get(2, &key("a")), None);
        assert_eq!(cache.size(), (0, 0));
        // A search still reading the older generation neither reads nor keeps.
        cache.put(1, key("a"), &counts(7));
        assert_eq!(cache.get(1, &key("a")), None);
        assert_eq!(cache.size(), (0, 0));
        cache.put(2, key("a"), &counts(8));
        assert_eq!(cache.get(2, &key("a")), Some(counts(8)));
    }

    #[test]
    fn past_the_limit_the_search_asked_longest_ago_leaves() {
        let cache = FacetCache::new(entry_bytes() * 2);
        cache.put(1, key("a"), &counts(1));
        cache.put(1, key("b"), &counts(2));
        // Asking for "a" again makes "b" the one asked longest ago.
        assert!(cache.get(1, &key("a")).is_some());
        cache.put(1, key("c"), &counts(3));
        assert_eq!(cache.size(), (2, entry_bytes() * 2));
        assert_eq!(cache.get(1, &key("b")), None);
        assert_eq!(cache.get(1, &key("a")), Some(counts(1)));
        assert_eq!(cache.get(1, &key("c")), Some(counts(3)));
    }

    #[test]
    fn the_same_search_kept_twice_counts_its_bytes_once() {
        let cache = FacetCache::new(LIMIT);
        cache.put(1, key("a"), &counts(1));
        cache.put(1, key("a"), &counts(2));
        assert_eq!(cache.size(), (1, entry_bytes()));
        assert_eq!(cache.get(1, &key("a")), Some(counts(2)));
    }

    #[test]
    fn counts_larger_than_the_limit_are_not_kept() {
        let cache = FacetCache::new(entry_bytes() - 1);
        cache.put(1, key("a"), &counts(1));
        assert_eq!(cache.size(), (0, 0));
    }
}
