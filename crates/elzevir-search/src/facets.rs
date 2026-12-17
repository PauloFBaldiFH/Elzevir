// SPDX-License-Identifier: GPL-3.0-or-later
//! Facet counts by family (docs/specs/catalog/facets.md, items 2 and 3).
//!
//! The index has one document per Instance, but a facet counts families: a Hub with its
//! Works, or a Work outside any Hub. Most families have one Instance: their values are
//! counted with a plain counter per term ordinal, with no set at all. Only the families
//! with more than one Instance ([`shared_families`], kept per searcher generation) go
//! through sets of (value, family), so each is counted once even across segments.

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

/// What one value of a facet counts: families with one Instance, plus the shared ones.
#[derive(Default)]
struct Tally {
    single: usize,
    shared: HashSet<u64>,
}

/// Every facet's values, and the families seen.
pub(crate) struct Families {
    facets: Vec<Facet>,
    single: usize,
    shared: HashSet<u64>,
    by_value: Vec<HashMap<String, Tally>>,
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
                single: vec![0; terms],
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
            by_value: (0..self.facets.len()).map(|_| HashMap::new()).collect(),
        };
        for segment in segments {
            merged.single += segment.single;
            merged.shared.extend(segment.shared);
            for (into, from) in merged.by_value.iter_mut().zip(segment.by_value) {
                for (value, tally) in from {
                    let entry = into.entry(value).or_default();
                    entry.single += tally.single;
                    entry.shared.extend(tally.shared);
                }
            }
        }
        Ok(merged)
    }
}

/// One facet's column in a segment and what it counted, by term ordinal.
struct SegmentColumn {
    column: Option<StrColumn>,
    single: Vec<usize>,
    shared: HashSet<(u64, u64)>,
}

/// The counts of one segment, named at harvest.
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
                } else if let Some(count) = usize::try_from(ord)
                    .ok()
                    .and_then(|ord| column.single.get_mut(ord))
                {
                    *count += 1;
                }
            }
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
                    Some((_, false)) => {
                        if let Some(count) = usize::try_from(ord)
                            .ok()
                            .and_then(|ord| column.single.get_mut(ord))
                        {
                            *count += 1;
                        }
                    }
                }
            }
        }
    }

    fn harvest(self) -> Families {
        let mut by_value = Vec::with_capacity(self.columns.len());
        let mut name = String::new();
        for column in self.columns {
            let mut values: HashMap<String, Tally> = HashMap::new();
            if let Some(terms) = &column.column {
                // Each ordinal is named once; an ordinal comes from this column, so it
                // names a term, and a read error would only drop the value.
                for (ord, count) in column.single.iter().enumerate() {
                    if *count == 0 {
                        continue;
                    }
                    if let Ok(ord) = u64::try_from(ord)
                        && terms.ord_to_str(ord, &mut name).unwrap_or(false)
                    {
                        values.entry(name.clone()).or_default().single += count;
                    }
                }
                for (ord, family) in column.shared {
                    if terms.ord_to_str(ord, &mut name).unwrap_or(false) {
                        values
                            .entry(name.clone())
                            .or_default()
                            .shared
                            .insert(family);
                    }
                }
            }
            by_value.push(values);
        }
        Families {
            facets: self.facets,
            single: self.single,
            shared: self.shared,
            by_value,
        }
    }
}

/// Every value of every facet with its families, most families first (ties by value);
/// facets without values are left out.
pub(crate) fn tallied(families: Families) -> FacetCounts {
    let mut facets = Vec::new();
    for (facet, values) in families.facets.into_iter().zip(families.by_value) {
        let mut ranked: Vec<FacetValue> = values
            .into_iter()
            .map(|(value, tally)| FacetValue {
                value,
                families: tally.single + tally.shared.len(),
            })
            .collect();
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
