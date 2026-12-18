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
//! in the catalog (docs/performance/2026-12-otimizacao.md, step 2). Each value of a facet
//! gets a number the first time a segment with it is searched ([`FacetTerms`]), and each
//! segment keeps the number of each of its term ordinals. A search then counts by
//! ordinal in each segment, in a list of the ordinals seen that becomes one counter per
//! ordinal only when a good share of the column is seen, and adds the segments up by
//! number, in buffers kept between searches. No value is read from a dictionary during a
//! search, and a `String` is made only for a value that is shown.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use elzevir_app::search::{FACET_VALUES, Facet, FacetCounts, FacetValue, Filter};
use tantivy::collector::{Collector, SegmentCollector};
use tantivy::columnar::{Column, StrColumn};
use tantivy::index::SegmentId;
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
/// size is too: their columns start as lists and become buffers, as a large catalog's do.
const SMALL_COLUMN: usize = if cfg!(test) { 16 } else { 4096 };
/// A list of the ordinals seen gives way to one counter per term when it is longer than
/// one in this many of the column's terms: the list stays a small share of the buffer.
const DENSE_SHARE: usize = 16;
/// The most counters kept between searches (32 MiB of them).
const POOL_COUNTERS: usize = 8 << 20;
/// The number of a term that could not be numbered: it counts nowhere.
const UNNUMBERED: u32 = u32::MAX;

/// Buffers of counters, all zero, kept between searches.
static COUNTERS: Mutex<Vec<Vec<u32>>> = Mutex::new(Vec::new());

/// A buffer of `terms` counters, all zero: the smallest kept one that holds them, or a
/// new one.
fn zeroed_counters(terms: usize) -> Vec<u32> {
    // A poisoned pool only holds buffers of zeros.
    let mut kept = COUNTERS.lock().unwrap_or_else(PoisonError::into_inner);
    let fits = kept
        .iter()
        .enumerate()
        .filter(|(_, counters)| counters.capacity() >= terms)
        .min_by_key(|(_, counters)| counters.capacity())
        .map(|(at, _)| at);
    let mut counters = fits.map(|at| kept.swap_remove(at)).unwrap_or_default();
    drop(kept);
    // A kept buffer is all zero for its length, so only what is added is written.
    counters.resize(terms, 0);
    counters
}

/// Keeps `counters`, all zero again, for another search, within the pool's size.
fn keep_counters(counters: Vec<u32>) {
    if counters.capacity() == 0 {
        return;
    }
    let mut kept = COUNTERS.lock().unwrap_or_else(PoisonError::into_inner);
    let held: usize = kept.iter().map(Vec::capacity).sum();
    if held.saturating_add(counters.capacity()) <= POOL_COUNTERS {
        kept.push(counters);
    }
}

/// The values of each facet, numbered as segments with them are first searched, and the
/// number of each term ordinal of each segment. A number never changes, so the counts of
/// segments add up by number; a segment never changes either, so its numbers are found
/// once. The numbers of segments the index dropped are forgotten at each commit
/// ([`FacetTerms::keep`]); the values stay numbered while the server runs.
#[derive(Default)]
pub(crate) struct FacetTerms {
    numbered: RwLock<Numbered>,
}

#[derive(Default)]
struct Numbered {
    values: HashMap<Facet, Values>,
    segments: HashMap<(SegmentId, Facet), Arc<[u32]>>,
}

/// The values of one facet: each one's text by number, and its number by text.
#[derive(Default)]
struct Values {
    texts: Vec<Arc<str>>,
    numbers: HashMap<Arc<str>, u32>,
}

impl Values {
    fn number(&mut self, text: &str) -> u32 {
        if let Some(number) = self.numbers.get(text) {
            return *number;
        }
        let Ok(number) = u32::try_from(self.texts.len()) else {
            return UNNUMBERED;
        };
        if number == UNNUMBERED {
            return UNNUMBERED;
        }
        let text: Arc<str> = Arc::from(text);
        self.texts.push(Arc::clone(&text));
        self.numbers.insert(text, number);
        number
    }
}

impl FacetTerms {
    /// The number of each term ordinal of `facet`'s `column` in `segment`.
    fn numbers(
        &self,
        segment: SegmentId,
        facet: Facet,
        column: &StrColumn,
    ) -> tantivy::Result<Arc<[u32]>> {
        // A poisoned table holds whole entries only: one is added after it is complete.
        if let Some(numbers) = self
            .numbered
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .segments
            .get(&(segment, facet))
        {
            return Ok(Arc::clone(numbers));
        }
        let mut numbered = self
            .numbered
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(numbers) = numbered.segments.get(&(segment, facet)) {
            return Ok(Arc::clone(numbers));
        }
        let values = numbered.values.entry(facet).or_default();
        let mut numbers = Vec::with_capacity(column.num_terms());
        let mut terms = column.dictionary().stream()?;
        while terms.advance() {
            numbers.push(match std::str::from_utf8(terms.key()) {
                Ok(text) => values.number(text),
                Err(_) => UNNUMBERED,
            });
        }
        let numbers: Arc<[u32]> = Arc::from(numbers);
        numbered
            .segments
            .insert((segment, facet), Arc::clone(&numbers));
        Ok(numbers)
    }

    /// Forgets the numbers of the segments `searcher` no longer reads.
    pub(crate) fn keep(&self, searcher: &Searcher) {
        let read: HashSet<SegmentId> = searcher
            .segment_readers()
            .iter()
            .map(SegmentReader::segment_id)
            .collect();
        self.numbered
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .segments
            .retain(|(segment, _), _| read.contains(segment));
    }
}

/// How many times each term ordinal of a column was seen in families with one Instance.
enum Counters {
    /// Few ordinals seen: each one written down every time it is seen.
    Sparse(Vec<u32>),
    /// One counter per term of the column.
    Dense(Vec<u32>),
}

impl Counters {
    fn new(terms: usize) -> Self {
        // The list holds ordinals as `u32`; no column has more terms than that, and one
        // that did would count in a buffer.
        if terms <= SMALL_COLUMN || u32::try_from(terms).is_err() {
            Self::Dense(zeroed_counters(terms))
        } else {
            Self::Sparse(Vec::new())
        }
    }

    fn add(&mut self, ord: u64) {
        match self {
            Self::Sparse(seen) => {
                // An ordinal past the column's terms names nothing, as in the buffer.
                if let Ok(ord) = u32::try_from(ord) {
                    seen.push(ord);
                }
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

    /// Moves to one counter per term once the list is a good share of the `terms`.
    fn settle(&mut self, terms: usize) {
        let Self::Sparse(seen) = self else {
            return;
        };
        if seen.len().saturating_mul(DENSE_SHARE) <= terms {
            return;
        }
        let mut counters = zeroed_counters(terms);
        for ord in seen.drain(..) {
            if let Some(count) = usize::try_from(ord)
                .ok()
                .and_then(|ord| counters.get_mut(ord))
            {
                *count = count.saturating_add(1);
            }
        }
        *self = Self::Dense(counters);
    }
}

/// What one facet counted in one segment, still by term ordinal.
struct SegmentPart {
    /// The number of each of the segment's term ordinals.
    numbers: Arc<[u32]>,
    /// The families with one Instance, per ordinal.
    single: Singles,
    /// Each (ordinal, shared family) seen.
    shared: HashSet<(u64, u64)>,
}

/// The counts of the families with one Instance, read in the order of the ordinals.
enum Singles {
    /// Each ordinal seen, once every time.
    Listed(Vec<u32>),
    /// One counter per term.
    Dense(Vec<u32>),
}

/// Every facet's counts by segment, and the families seen.
pub(crate) struct Families {
    terms: Arc<FacetTerms>,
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
    /// The index's numbered facet values.
    pub(crate) terms: Arc<FacetTerms>,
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
            let numbers = match &column {
                Some(column) => Some(self.terms.numbers(segment.segment_id(), facet, column)?),
                None => None,
            };
            columns.push(SegmentColumn {
                column,
                numbers,
                terms,
                single: Counters::new(terms),
                shared: HashSet::new(),
            });
        }
        Ok(SegmentFacets {
            terms: Arc::clone(&self.terms),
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
            terms: Arc::clone(&self.terms),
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
    numbers: Option<Arc<[u32]>>,
    terms: usize,
    single: Counters,
    shared: HashSet<(u64, u64)>,
}

/// The counts of one segment, by term ordinal.
pub(crate) struct SegmentFacets {
    terms: Arc<FacetTerms>,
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
            // A value the document carries twice counts once (docs/specs/catalog/facets.md,
            // item 2). The shared families are a set already.
            self.block.ords.clear();
            for ord in values.term_ords(doc) {
                if shared {
                    column.shared.insert((ord, family));
                } else if !self.block.ords.contains(&ord) {
                    self.block.ords.push(ord);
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
            // Where the values of the document being read start in the block.
            let mut first = 0;
            for (index, (&doc, &ord)) in block.docs.iter().zip(&block.ords).enumerate() {
                if docs.get(at).is_some_and(|&next| next != doc) {
                    first = index;
                    while docs.get(at).is_some_and(|&next| next != doc) {
                        at += 1;
                    }
                }
                match block.counted.get(at).copied().flatten() {
                    None => {}
                    Some((family, true)) => {
                        column.shared.insert((ord, family));
                    }
                    // A value the document carries twice counts once
                    // (docs/specs/catalog/facets.md, item 2).
                    Some((_, false)) => {
                        let repeated = block
                            .ords
                            .get(first..index)
                            .is_some_and(|earlier| earlier.contains(&ord));
                        if !repeated {
                            column.single.add(ord);
                        }
                    }
                }
            }
            column.single.settle(column.terms);
        }
    }

    fn harvest(self) -> Families {
        let mut by_segment = Vec::with_capacity(self.columns.len());
        for column in self.columns {
            let single = match column.single {
                Counters::Sparse(seen) => Singles::Listed(seen),
                Counters::Dense(counters) => Singles::Dense(counters),
            };
            by_segment.push(match column.numbers {
                Some(numbers) => vec![SegmentPart {
                    numbers,
                    single,
                    shared: column.shared,
                }],
                None => Vec::new(),
            });
        }
        Families {
            terms: self.terms,
            facets: self.facets,
            single: self.single,
            shared: self.shared,
            by_segment,
        }
    }
}

/// Adds the segments of one facet up by the number of each value and gives each value
/// seen once, in no order, with its families: those with one Instance summed, the shared
/// ones counted once however many segments hold them.
fn each_value(
    terms: &FacetTerms,
    facet: Facet,
    parts: Vec<SegmentPart>,
    mut value: impl FnMut(&str, usize),
) {
    let numbered = terms
        .numbered
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(values) = numbered.values.get(&facet) else {
        return;
    };
    let mut counts = zeroed_counters(values.texts.len());
    let mut shared: Vec<(u32, u64)> = Vec::new();
    for part in parts {
        // An ordinal past the segment's terms, or a term without a number, counts nowhere.
        let number = |ord: u64| {
            usize::try_from(ord)
                .ok()
                .and_then(|ord| part.numbers.get(ord))
                .copied()
        };
        let mut add = |ord: u64, seen: u32| {
            if let Some(count) = number(ord)
                .and_then(|number| usize::try_from(number).ok())
                .and_then(|number| counts.get_mut(number))
            {
                *count = count.saturating_add(seen);
            }
        };
        match part.single {
            Singles::Listed(listed) => {
                for ord in listed {
                    add(u64::from(ord), 1);
                }
            }
            Singles::Dense(mut counters) => {
                for (ord, seen) in counters.iter_mut().enumerate() {
                    if *seen != 0
                        && let Ok(ord) = u64::try_from(ord)
                    {
                        add(ord, std::mem::take(seen));
                    }
                }
                // Every counter read is zero again.
                counters.fill(0);
                keep_counters(counters);
            }
        }
        shared.extend(
            part.shared
                .iter()
                .filter_map(|(ord, family)| number(*ord).map(|number| (number, *family))),
        );
    }
    shared.sort_unstable();
    shared.dedup();
    for (number, _) in shared {
        if let Some(count) = usize::try_from(number)
            .ok()
            .and_then(|number| counts.get_mut(number))
        {
            *count = count.saturating_add(1);
        }
    }
    for (count, text) in counts.iter_mut().zip(&values.texts) {
        if *count != 0 {
            value(text, std::mem::take(count) as usize);
        }
    }
    keep_counters(counts);
}

/// Every value of every facet with its families, most families first (ties by value);
/// facets without values are left out.
pub(crate) fn tallied(families: Families) -> FacetCounts {
    let mut facets = Vec::new();
    for (facet, parts) in families.facets.into_iter().zip(families.by_segment) {
        let mut ranked: Vec<FacetValue> = Vec::new();
        each_value(&families.terms, facet, parts, |value, families| {
            ranked.push(FacetValue {
                value: value.to_owned(),
                families,
            });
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

/// What [`shown`] would show of [`tallied`], without a `String` for the other values: per
/// facet, the [`FACET_VALUES`] values with most families (ties by value), then any other
/// value `filters` names, in the same order.
pub(crate) fn top(families: Families, filters: &[Filter]) -> FacetCounts {
    // Whether a value with `families` comes before `other`.
    let before = |families: usize, value: &str, other: &FacetValue| {
        families > other.families || (families == other.families && value < other.value.as_str())
    };
    let mut facets = Vec::new();
    for (facet, parts) in families.facets.into_iter().zip(families.by_segment) {
        let chosen: Vec<&str> = filters
            .iter()
            .filter(|filter| filter.facet == facet)
            .map(|filter| filter.value.as_str())
            .collect();
        // The best so far, in the order shown.
        let mut best: Vec<FacetValue> = Vec::with_capacity(FACET_VALUES);
        let mut asked: Vec<FacetValue> = Vec::new();
        each_value(&families.terms, facet, parts, |value, families| {
            let full = best.len() >= FACET_VALUES;
            if full
                && best
                    .last()
                    .is_some_and(|last| !before(families, value, last))
            {
                if chosen.contains(&value) {
                    asked.push(FacetValue {
                        value: value.to_owned(),
                        families,
                    });
                }
                return;
            }
            // The value that leaves keeps its place among the chosen, or gives its text
            // to the one that enters.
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
            let at = best.partition_point(|kept| !before(families, value, kept));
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
        if !best.is_empty() {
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
