// SPDX-License-Identifier: GPL-3.0-or-later
//! Facet counts by family (docs/specs/catalog/facets.md, items 2 and 3).
//!
//! The index has one document per Instance, but a facet counts families: a Hub with its
//! Works, or a Work outside any Hub. Most families have one Instance: their values are
//! counted with a plain counter per term ordinal, with no set at all. Only the families
//! with more than one Instance ([`shared_families`], kept per searcher generation) go
//! through sets of (value, family), so each is counted once even across segments.
//!
//! What a search asks of the allocator must not grow with the number of distinct values
//! in the catalog (docs/performance/2026-12-otimizacao.md, step 2). The counters of a
//! column start as a map of the ordinals seen and become one counter per ordinal only
//! when a good share of the column is seen, in a buffer kept by its thread between
//! searches. The segments are then read together in the order of their terms, each value
//! named in a buffer that is used again, and a `String` is made only for a value that is
//! shown.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use elzevir_app::search::{FACET_VALUES, Facet, FacetCounts, FacetValue, Filter};
use tantivy::collector::{Collector, SegmentCollector};
use tantivy::columnar::{Column, StrColumn};
use tantivy::{DocId, Score, Searcher, SegmentOrdinal, SegmentReader};

use crate::schema::facet_field;

/// The families with more than one live Instance in the index `searcher` reads.
pub(crate) fn shared_families(searcher: &Searcher) -> tantivy::Result<HashSet<u64>> {
    let mut seen = HashSet::new();
    let mut shared = HashSet::new();
    for segment in searcher.segment_readers() {
        let family = segment.fast_fields().u64("family")?;
        for doc in segment.doc_ids_alive() {
            if let Some(family) = family.first(doc)
                && !seen.insert(family)
            {
                shared.insert(family);
            }
        }
    }
    Ok(shared)
}

/// A column with at most this many terms counts in a buffer from the start: the buffer
/// is smaller than the map would soon be. The tests' catalogs are small, so there the
/// sizes are too: their columns start as maps, become buffers and are named in several
/// turns, as a large catalog's are.
const SMALL_COLUMN: usize = if cfg!(test) { 16 } else { 4096 };
/// A map of counters gives way to one counter per term when it holds more than one
/// ordinal in this many of the column's terms: from there the map is the larger of the two.
const DENSE_SHARE: usize = 8;
/// The most counters a thread keeps between searches (4 MiB of them).
const POOL_COUNTERS: usize = 1 << 20;
/// The terms a segment names at a time while the segments are read together.
const NAMED_AT_A_TIME: usize = if cfg!(test) { 7 } else { 256 };

thread_local! {
    /// Buffers of counters, all zero, kept between this thread's searches.
    static COUNTERS: RefCell<Vec<Vec<u32>>> = const { RefCell::new(Vec::new()) };
}

/// A buffer of `terms` counters, all zero: one this thread kept, or a new one.
fn zeroed_counters(terms: usize) -> Vec<u32> {
    let mut counters = COUNTERS
        .with(|kept| kept.borrow_mut().pop())
        .unwrap_or_default();
    // A kept buffer is all zero for its length, so only what is added is written.
    counters.resize(terms, 0);
    counters
}

/// Keeps `counters`, all zero again, for this thread's next search, within the pool's size.
fn keep_counters(counters: Vec<u32>) {
    COUNTERS.with(|kept| {
        let mut kept = kept.borrow_mut();
        let held: usize = kept.iter().map(Vec::capacity).sum();
        if held.saturating_add(counters.capacity()) <= POOL_COUNTERS {
            kept.push(counters);
        }
    });
}

/// How many times each term ordinal of a column was seen in families with one Instance.
enum Counters {
    /// Few ordinals seen: only those.
    Sparse(HashMap<u64, u32>),
    /// One counter per term of the column.
    Dense(Vec<u32>),
}

impl Counters {
    fn new(terms: usize) -> Self {
        if terms <= SMALL_COLUMN {
            Self::Dense(zeroed_counters(terms))
        } else {
            Self::Sparse(HashMap::new())
        }
    }

    fn add(&mut self, ord: u64) {
        match self {
            Self::Sparse(seen) => {
                let count = seen.entry(ord).or_insert(0);
                *count = count.saturating_add(1);
            }
            Self::Dense(counters) => {
                if let Some(count) = usize::try_from(ord)
                    .ok()
                    .and_then(|ord| counters.get_mut(ord))
                {
                    *count = count.saturating_add(1);
                }
            }
        }
    }

    /// Moves to one counter per term once the map holds a good share of the `terms`.
    fn settle(&mut self, terms: usize) {
        let Self::Sparse(seen) = self else {
            return;
        };
        if seen.len().saturating_mul(DENSE_SHARE) <= terms {
            return;
        }
        let mut counters = zeroed_counters(terms);
        for (ord, count) in seen.drain() {
            if let Some(into) = usize::try_from(ord)
                .ok()
                .and_then(|ord| counters.get_mut(ord))
            {
                *into = count;
            }
        }
        *self = Self::Dense(counters);
    }
}

/// What one facet counted in one segment, still by term ordinal.
struct SegmentPart {
    terms: StrColumn,
    /// The families with one Instance, per ordinal.
    single: Singles,
    /// Each (ordinal, shared family) seen, in order.
    shared: Vec<(u64, u64)>,
}

/// The counts of the families with one Instance, read in the order of the ordinals.
enum Singles {
    /// (ordinal, count) in order.
    Listed(Vec<(u64, u32)>),
    /// One counter per term; a counter read goes back to zero.
    Dense(Vec<u32>),
}

/// Every facet's counts by segment, and the families seen.
pub(crate) struct Families {
    facets: Vec<Facet>,
    single: usize,
    shared: HashSet<u64>,
    by_segment: Vec<Vec<SegmentPart>>,
}

/// Counts the families of the documents it is given, for each of its facets.
pub(crate) struct FacetCollector {
    /// The families with more than one Instance.
    pub(crate) shared: Arc<HashSet<u64>>,
    /// The facets counted, in order.
    pub(crate) facets: Vec<Facet>,
}

impl Collector for FacetCollector {
    type Fruit = Families;
    type Child = SegmentFacets;

    fn for_segment(
        &self,
        _: SegmentOrdinal,
        segment: &SegmentReader,
    ) -> tantivy::Result<SegmentFacets> {
        let fast = segment.fast_fields();
        let mut columns = Vec::with_capacity(self.facets.len());
        for &facet in &self.facets {
            let column = fast.str(facet_field(facet))?;
            let terms = column.as_ref().map_or(0, |column| column.num_terms());
            columns.push(SegmentColumn {
                column,
                terms,
                single: Counters::new(terms),
                shared: HashSet::new(),
            });
        }
        Ok(SegmentFacets {
            facets: self.facets.clone(),
            family: fast.u64("family")?,
            shared_families: Arc::clone(&self.shared),
            columns,
            single: 0,
            shared: HashSet::new(),
            block: Block::default(),
        })
    }

    fn requires_scoring(&self) -> bool {
        false
    }

    fn merge_fruits(&self, segments: Vec<Families>) -> tantivy::Result<Families> {
        let mut merged = Families {
            facets: self.facets.clone(),
            single: 0,
            shared: HashSet::new(),
            by_segment: (0..self.facets.len()).map(|_| Vec::new()).collect(),
        };
        for segment in segments {
            merged.single += segment.single;
            merged.shared.extend(segment.shared);
            for (into, from) in merged.by_segment.iter_mut().zip(segment.by_segment) {
                into.extend(from);
            }
        }
        Ok(merged)
    }
}

/// One facet's column in a segment and what it counted, by term ordinal.
struct SegmentColumn {
    column: Option<StrColumn>,
    terms: usize,
    single: Counters,
    shared: HashSet<(u64, u64)>,
}

/// The counts of one segment, named when the segments are read together.
pub(crate) struct SegmentFacets {
    facets: Vec<Facet>,
    family: Column<u64>,
    shared_families: Arc<HashSet<u64>>,
    columns: Vec<SegmentColumn>,
    single: usize,
    shared: HashSet<u64>,
    block: Block,
}

/// What [`SegmentFacets::collect_block`] reads for a block of documents, kept between
/// blocks so that they allocate once.
#[derive(Default)]
struct Block {
    /// Each document's family, or none.
    families: Vec<Option<u64>>,
    /// Each document's family and whether it is shared, or none.
    counted: Vec<Option<(u64, bool)>>,
    /// The documents with a value in the column, once per value.
    docs: Vec<DocId>,
    /// The row of each of those values.
    rows: Vec<u32>,
    /// The term ordinal of each of those values.
    ords: Vec<u64>,
}

impl SegmentCollector for SegmentFacets {
    type Fruit = Families;

    fn collect(&mut self, doc: DocId, _: Score) {
        let Some(family) = self.family.first(doc) else {
            return;
        };
        let shared = self.shared_families.contains(&family);
        if shared {
            self.shared.insert(family);
        } else {
            self.single += 1;
        }
        for column in &mut self.columns {
            let Some(values) = &column.column else {
                continue;
            };
            for ord in values.term_ords(doc) {
                if shared {
                    column.shared.insert((ord, family));
                } else {
                    column.single.add(ord);
                }
            }
            column.single.settle(column.terms);
        }
    }

    /// The same counts as [`SegmentFacets::collect`], read column by column for a block of
    /// documents. A query that matches most of the catalog gives every document to the
    /// collector; reading one column for the whole block keeps that column's index in the
    /// cache, and a column with at most one value per document finds the block's rows in
    /// one pass instead of a search per document (task 9.10: the filtered pages of a
    /// million records went past 50 ms).
    fn collect_block(&mut self, docs: &[DocId]) {
        let block = &mut self.block;
        block.families.clear();
        block.families.resize(docs.len(), None);
        self.family.first_vals(docs, &mut block.families);
        block.counted.clear();
        for family in &block.families {
            block.counted.push(family.map(|family| {
                let shared = self.shared_families.contains(&family);
                if shared {
                    self.shared.insert(family);
                } else {
                    self.single += 1;
                }
                (family, shared)
            }));
        }
        for column in &mut self.columns {
            let Some(values) = &column.column else {
                continue;
            };
            let ords = values.ords();
            block.docs.clear();
            block.rows.clear();
            ords.row_ids_for_docs(docs, &mut block.docs, &mut block.rows);
            block.ords.clear();
            block.ords.resize(block.rows.len(), 0);
            ords.values.get_vals(&block.rows, &mut block.ords);
            // The documents with values come in the order of `docs`, each once per value,
            // so one walk finds each one's family.
            let mut at = 0;
            for (&doc, &ord) in block.docs.iter().zip(&block.ords) {
                while docs.get(at).is_some_and(|&next| next != doc) {
                    at += 1;
                }
                match block.counted.get(at).copied().flatten() {
                    None => {}
                    Some((family, true)) => {
                        column.shared.insert((ord, family));
                    }
                    Some((_, false)) => column.single.add(ord),
                }
            }
            column.single.settle(column.terms);
        }
    }

    fn harvest(self) -> Families {
        let mut by_segment = Vec::with_capacity(self.columns.len());
        for column in self.columns {
            let single = match column.single {
                Counters::Sparse(seen) => {
                    // An ordinal past the column's terms names nothing, as in the buffer.
                    let mut listed: Vec<(u64, u32)> = seen
                        .into_iter()
                        .filter(|(ord, _)| {
                            usize::try_from(*ord).is_ok_and(|ord| ord < column.terms)
                        })
                        .collect();
                    listed.sort_unstable();
                    Singles::Listed(listed)
                }
                Counters::Dense(counters) => Singles::Dense(counters),
            };
            let mut shared: Vec<(u64, u64)> = column.shared.into_iter().collect();
            shared.sort_unstable();
            by_segment.push(match column.column {
                Some(terms) => vec![SegmentPart {
                    terms,
                    single,
                    shared,
                }],
                None => Vec::new(),
            });
        }
        Families {
            facets: self.facets,
            single: self.single,
            shared: self.shared,
            by_segment,
        }
    }
}

/// One segment's counts of a facet, read value by value in the order of the terms.
struct Cursor {
    part: SegmentPart,
    /// Where the reading of the counters, listed or one per term, has reached.
    single_at: usize,
    /// Where the reading of the shared pairs has reached.
    shared_at: usize,
    /// The ordinals named at this time, and each one's count.
    ords: Vec<u64>,
    counts: Vec<u32>,
    /// Their terms, one after the other, and where each ends.
    names: Vec<u8>,
    ends: Vec<usize>,
    /// The one of them the cursor is at.
    at: usize,
}

impl Cursor {
    fn new(part: SegmentPart) -> Self {
        let mut cursor = Self {
            part,
            single_at: 0,
            shared_at: 0,
            ords: Vec::with_capacity(NAMED_AT_A_TIME),
            counts: Vec::with_capacity(NAMED_AT_A_TIME),
            names: Vec::new(),
            ends: Vec::with_capacity(NAMED_AT_A_TIME),
            at: 0,
        };
        cursor.name_more();
        cursor
    }

    /// The next ordinal with a count of families with one Instance, without taking it.
    fn next_single(&mut self) -> Option<u64> {
        match &self.part.single {
            Singles::Listed(listed) => listed.get(self.single_at).map(|(ord, _)| *ord),
            Singles::Dense(counters) => {
                let rest = counters.get(self.single_at..)?;
                let found = rest.iter().position(|count| *count != 0)?;
                self.single_at += found;
                u64::try_from(self.single_at).ok()
            }
        }
    }

    /// Takes the count [`Cursor::next_single`] found.
    fn take_single(&mut self) -> u32 {
        let count = match &mut self.part.single {
            Singles::Listed(listed) => listed.get(self.single_at).map_or(0, |(_, count)| *count),
            // Read once, the counter is zero again for the thread's next search.
            Singles::Dense(counters) => counters.get_mut(self.single_at).map_or(0, std::mem::take),
        };
        self.single_at += 1;
        count
    }

    /// Names the next ordinals seen, families with one Instance or shared, in order.
    fn name_more(&mut self) {
        self.ords.clear();
        self.counts.clear();
        self.names.clear();
        self.ends.clear();
        self.at = 0;
        let mut shared_at = self.shared_at;
        while self.ords.len() < NAMED_AT_A_TIME {
            let single = self.next_single();
            while self
                .part
                .shared
                .get(shared_at)
                .is_some_and(|(ord, _)| self.ords.last().is_some_and(|last| ord <= last))
            {
                shared_at += 1;
            }
            let shared = self.part.shared.get(shared_at).map(|(ord, _)| *ord);
            let ord = match (single, shared) {
                (None, None) => break,
                (Some(single), None) => single,
                (None, Some(shared)) => shared,
                (Some(single), Some(shared)) => single.min(shared),
            };
            let count = if single == Some(ord) {
                self.take_single()
            } else {
                0
            };
            self.ords.push(ord);
            self.counts.push(count);
        }
        let (names, ends) = (&mut self.names, &mut self.ends);
        // An ordinal comes from this column, so it names a term; a read error leaves the
        // rest of the segment's values out, as a term that could not be read was before.
        let read = self
            .part
            .terms
            .dictionary()
            .sorted_ords_to_term_cb(&self.ords, |term| {
                names.extend_from_slice(term);
                ends.push(names.len());
            });
        if !matches!(read, Ok(true)) || self.ends.len() != self.ords.len() {
            self.ords.clear();
            self.ends.clear();
        }
        if self.ords.is_empty() {
            self.give_back();
        }
    }

    /// The term the cursor is at, or none at the end.
    fn term(&self) -> Option<&[u8]> {
        let end = *self.ends.get(self.at)?;
        let start = self
            .at
            .checked_sub(1)
            .and_then(|at| self.ends.get(at))
            .copied()
            .unwrap_or(0);
        self.names.get(start..end)
    }

    /// Adds what the cursor's term counted to `single` and `shared`, and moves on.
    fn take(&mut self, single: &mut usize, shared: &mut Vec<u64>) {
        let Some(&ord) = self.ords.get(self.at) else {
            return;
        };
        *single += self.counts.get(self.at).map_or(0, |count| *count as usize);
        while let Some((of, _)) = self.part.shared.get(self.shared_at)
            && *of < ord
        {
            self.shared_at += 1;
        }
        while let Some((of, family)) = self.part.shared.get(self.shared_at)
            && *of == ord
        {
            shared.push(*family);
            self.shared_at += 1;
        }
        self.at += 1;
        if self.at == self.ords.len() {
            self.name_more();
        }
    }

    /// At the end, the counters, every one read and so zero, go back to the thread.
    fn give_back(&mut self) {
        if let Singles::Dense(counters) = &mut self.part.single {
            let mut counters = std::mem::take(counters);
            if self.single_at < counters.len() {
                // Reading stopped early: what was not read is not zero.
                counters.fill(0);
            }
            if counters.capacity() > 0 {
                keep_counters(counters);
            }
        }
    }
}

/// Reads the segments of one facet together, in the order of the terms, and gives each
/// value once with its families: those with one Instance summed, the shared ones counted
/// once however many segments hold them.
fn each_value(parts: Vec<SegmentPart>, mut value: impl FnMut(&[u8], usize)) {
    let mut cursors: Vec<Cursor> = parts.into_iter().map(Cursor::new).collect();
    let mut term: Vec<u8> = Vec::new();
    let mut shared: Vec<u64> = Vec::new();
    loop {
        term.clear();
        let mut any = false;
        for cursor in &cursors {
            if let Some(at) = cursor.term()
                && (!any || at < term.as_slice())
            {
                term.clear();
                term.extend_from_slice(at);
                any = true;
            }
        }
        if !any {
            return;
        }
        let mut single = 0;
        shared.clear();
        for cursor in &mut cursors {
            if cursor.term() == Some(term.as_slice()) {
                cursor.take(&mut single, &mut shared);
            }
        }
        shared.sort_unstable();
        shared.dedup();
        value(&term, single + shared.len());
    }
}

/// Every value of every facet with its families, most families first (ties by value);
/// facets without values are left out.
pub(crate) fn tallied(families: Families) -> FacetCounts {
    let mut facets = Vec::new();
    for (facet, parts) in families.facets.into_iter().zip(families.by_segment) {
        let mut ranked: Vec<FacetValue> = Vec::new();
        each_value(parts, |term, families| {
            if let Ok(value) = std::str::from_utf8(term) {
                ranked.push(FacetValue {
                    value: value.to_owned(),
                    families,
                });
            }
        });
        ranked.sort_by(|a, b| b.families.cmp(&a.families).then(a.value.cmp(&b.value)));
        if !ranked.is_empty() {
            facets.push((facet, ranked));
        }
    }
    FacetCounts {
        families: families.single + families.shared.len(),
        facets,
    }
}

/// What [`shown`] would show of [`tallied`], without naming the other values: per facet,
/// the [`FACET_VALUES`] values with most families (ties by value), then any other value
/// `filters` names, in the same order.
pub(crate) fn top(families: Families, filters: &[Filter]) -> FacetCounts {
    let mut facets = Vec::new();
    for (facet, parts) in families.facets.into_iter().zip(families.by_segment) {
        let chosen: Vec<&str> = filters
            .iter()
            .filter(|filter| filter.facet == facet)
            .map(|filter| filter.value.as_str())
            .collect();
        // The best so far, most families first. The values come in order, so one with
        // as many families as another already here comes after it.
        let mut best: Vec<FacetValue> = Vec::with_capacity(FACET_VALUES);
        let mut asked: Vec<FacetValue> = Vec::new();
        let mut any = false;
        each_value(parts, |term, families| {
            let Ok(value) = std::str::from_utf8(term) else {
                return;
            };
            any = true;
            let full = best.len() >= FACET_VALUES;
            if full && best.last().is_some_and(|last| last.families >= families) {
                if chosen.contains(&value) {
                    asked.push(FacetValue {
                        value: value.to_owned(),
                        families,
                    });
                }
                return;
            }
            // The value that leaves keeps its place among the chosen, and its text is
            // used again for the one that enters.
            let mut text = String::new();
            if full && let Some(out) = best.pop() {
                if chosen.contains(&out.value.as_str()) {
                    asked.push(out);
                } else {
                    text = out.value;
                }
            }
            text.clear();
            text.push_str(value);
            let at = best.partition_point(|kept| kept.families >= families);
            best.insert(
                at,
                FacetValue {
                    value: text,
                    families,
                },
            );
        });
        asked.sort_by(|a, b| b.families.cmp(&a.families).then(a.value.cmp(&b.value)));
        best.extend(asked);
        if any {
            facets.push((facet, best));
        }
    }
    FacetCounts {
        families: families.single + families.shared.len(),
        facets,
    }
}

/// The counts to show of `all`, counts made by [`tallied`]: per facet, the
/// [`FACET_VALUES`] values with most families, plus any value `filters` names.
pub(crate) fn shown(all: &FacetCounts, filters: &[Filter]) -> FacetCounts {
    let facets = all
        .facets
        .iter()
        .map(|(facet, ranked)| {
            let mut shown: Vec<FacetValue> = ranked.iter().take(FACET_VALUES).cloned().collect();
            // A facet of the whole catalog can have many thousand values: the rest are
            // looked through only for a chosen one.
            let chosen: Vec<&str> = filters
                .iter()
                .filter(|filter| filter.facet == *facet)
                .map(|filter| filter.value.as_str())
                .collect();
            if !chosen.is_empty() {
                shown.extend(
                    ranked
                        .iter()
                        .skip(FACET_VALUES)
                        .filter(|value| chosen.contains(&value.value.as_str()))
                        .cloned(),
                );
            }
            (*facet, shown)
        })
        .collect();
    FacetCounts {
        families: all.families,
        facets,
    }
}

/// `values` with every value of `facet` that `filters` choose, those no family has added
/// with a count of 0, so a chosen value can always be seen and removed (facets.md, item 3).
pub(crate) fn keep_chosen(values: &mut Vec<FacetValue>, facet: Facet, filters: &[Filter]) {
    for filter in filters.iter().filter(|filter| filter.facet == facet) {
        if !values.iter().any(|value| value.value == filter.value) {
            values.push(FacetValue {
                value: filter.value.clone(),
                families: 0,
            });
        }
    }
}

#[cfg(test)]
#[path = "facets_tests.rs"]
mod tests;
