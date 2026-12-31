// SPDX-License-Identifier: GPL-3.0-or-later
//! The Instances of a given set that a scope sees, such as the entries of a list
//! (docs/specs/opac/lists.md, items 3 and 5).

use std::collections::HashMap;

use elzevir_app::search::{SearchError, SearchResults, SearchScope, Sort};
use elzevir_domain::catalog::InstanceId;
use tantivy::collector::DocSetCollector;
use tantivy::columnar::Column;
use tantivy::query::{Query, TermSetQuery};
use tantivy::{DocAddress, TantivyDocument, Term};

use crate::{TantivyIndex, error, id};

impl TantivyIndex {
    /// [`elzevir_app::search::SearchIndex::among`]: an order the index keeps runs as a
    /// search does; the order of `instances` is kept by reading only the Instance number
    /// of each document found, and the stored fields of the page alone.
    pub(crate) fn among_hits(
        &self,
        instances: &[InstanceId],
        scope: SearchScope,
        sort: Option<Sort>,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError> {
        let seen = self.seen(scope)?;
        let query = self.scoped(Box::new(self.instances_query(instances)), &seen);
        self.in_order(&*query, instances, sort, offset, limit)
    }

    /// The documents of `instances`, in no order.
    pub(crate) fn instances_query(&self, instances: &[InstanceId]) -> TermSetQuery {
        TermSetQuery::new(
            instances
                .iter()
                .map(|instance| Term::from_field_u64(self.fields.instance, id(instance.0))),
        )
    }

    /// The Instances of the documents `query` finds, read from the column of their numbers
    /// alone.
    pub(crate) fn numbers(&self, query: &dyn Query) -> Result<Vec<InstanceId>, SearchError> {
        let searcher = self.reader.searcher();
        let mut found: Vec<DocAddress> = searcher
            .search(query, &DocSetCollector)
            .map_err(error)?
            .into_iter()
            .collect();
        found.sort_unstable();
        let mut numbers = Vec::with_capacity(found.len());
        for segment in found.chunk_by(|a, b| a.segment_ord == b.segment_ord) {
            let Some(first) = segment.first() else {
                continue;
            };
            let column = searcher
                .segment_reader(first.segment_ord)
                .fast_fields()
                .u64("instance")
                .map_err(error)?;
            numbers.extend(
                segment
                    .iter()
                    .filter_map(|address| column.first(address.doc_id))
                    .filter_map(|number| i64::try_from(number).ok())
                    .map(InstanceId),
            );
        }
        Ok(numbers)
    }

    /// What `query` finds, which holds only documents of `instances`: in `sort`, or in
    /// the order of `instances` when `sort` is `None`.
    pub(crate) fn in_order(
        &self,
        query: &dyn Query,
        instances: &[InstanceId],
        sort: Option<Sort>,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError> {
        if let Some(sort) = sort {
            return self.run(query, sort, offset, limit);
        }
        let searcher = self.reader.searcher();
        let found = searcher.search(query, &DocSetCollector).map_err(error)?;
        let mut columns: HashMap<u32, Column<u64>> = HashMap::new();
        let mut seen: HashMap<u64, DocAddress> = HashMap::with_capacity(found.len());
        for address in found {
            let column = match columns.entry(address.segment_ord) {
                std::collections::hash_map::Entry::Occupied(column) => column.into_mut(),
                std::collections::hash_map::Entry::Vacant(slot) => slot.insert(
                    searcher
                        .segment_reader(address.segment_ord)
                        .fast_fields()
                        .u64("instance")
                        .map_err(error)?,
                ),
            };
            if let Some(number) = column.first(address.doc_id) {
                seen.insert(number, address);
            }
        }
        // Each Instance once, where it first comes.
        let ordered: Vec<DocAddress> = instances
            .iter()
            .filter_map(|instance| seen.remove(&id(instance.0)))
            .collect();
        let mut hits = Vec::new();
        for address in ordered.iter().skip(offset).take(limit) {
            let document: TantivyDocument = searcher.doc(*address).map_err(error)?;
            if let Some(hit) = self.hit(1.0, &document) {
                hits.push(hit);
            }
        }
        Ok(SearchResults {
            total: ordered.len(),
            hits,
        })
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::listing::sort_key;
    use elzevir_app::search::SearchIndex;

    use super::*;
    use crate::tests::{document, indexed};

    fn found(index: &TantivyIndex, scope: SearchScope, sort: Option<Sort>) -> Vec<i64> {
        let asked = [4, 1, 3, 2, 4, 9].map(InstanceId);
        let results = index.among(&asked, scope, sort, 0, 10).unwrap();
        assert_eq!(results.total, results.hits.len());
        results.hits.iter().map(|hit| hit.instance.0).collect()
    }

    #[test]
    fn a_set_is_read_in_its_order_or_the_index_order_without_what_the_scope_hides() {
        let titled = |instance, title: &str| {
            let mut document = document(instance, instance, None, &["por"], &[]);
            title.clone_into(&mut document.work_title);
            document.title_key = sort_key(title);
            title.clone_into(&mut document.title);
            document
        };
        let mut hidden = titled(3, "Bravo");
        hidden.finders = elzevir_app::search::Finders::Staff;
        let index = indexed(vec![
            titled(1, "Delta"),
            titled(2, "Alfa"),
            hidden,
            titled(4, "Charlie"),
            titled(5, "Echo"),
        ]);
        // Each once, where it first comes; 9 is not in the index and 5 was not asked.
        assert_eq!(found(&index, SearchScope::Public, None), [4, 1, 2]);
        assert_eq!(found(&index, SearchScope::Staff, None), [4, 1, 3, 2]);
        assert_eq!(
            found(&index, SearchScope::Public, Some(Sort::Title)),
            [2, 4, 1]
        );
        let page = index
            .among(&[4, 1, 2].map(InstanceId), SearchScope::Public, None, 1, 1)
            .unwrap();
        assert_eq!((page.total, page.hits[0].instance.0), (3, 1));
        let counted = index
            .among(&[4, 3].map(InstanceId), SearchScope::Public, None, 0, 0)
            .unwrap();
        assert_eq!((counted.total, counted.hits.len()), (1, 0));
        // An Instance without a year of publication comes last, oldest first.
        let mut undated = titled(6, "Foxtrot");
        undated.year = None;
        let mut fifties = titled(7, "Golf");
        fifties.year = Some("1950".to_owned());
        index
            .apply(elzevir_app::search::IndexBatch {
                upserts: vec![undated, fifties],
                removals: Vec::new(),
                cursor: 2,
                unread: Vec::new(),
            })
            .unwrap();
        let dated = index
            .among(
                &[6, 1, 7].map(InstanceId),
                SearchScope::Public,
                Some(Sort::DateAsc),
                0,
                5,
            )
            .unwrap();
        let order: Vec<i64> = dated.hits.iter().map(|hit| hit.instance.0).collect();
        assert_eq!(order, [7, 1, 6]);
        let none = index.among(&[], SearchScope::Public, Some(Sort::Title), 0, 5);
        assert_eq!(none.unwrap().total, 0);
    }

    #[test]
    fn a_search_names_every_instance_it_finds() {
        let mut hidden = document(3, 3, None, &["por"], &[]);
        hidden.finders = elzevir_app::search::Finders::Staff;
        let index = indexed(vec![
            document(1, 1, None, &["por"], &[]),
            document(2, 2, None, &["eng"], &[]),
            hidden,
        ]);
        let filters = elzevir_app::search::Filter::parse([("language", "por")]);
        let query = elzevir_app::search::SearchQuery {
            filters: &filters,
            ..elzevir_app::search::SearchQuery::words("")
        };
        let mut staff = index.matching(&query, SearchScope::Staff).unwrap();
        staff.sort_unstable_by_key(|instance| instance.0);
        assert_eq!(staff, [1, 3].map(InstanceId));
        let public = index.matching(&query, SearchScope::Public).unwrap();
        assert_eq!(public, [InstanceId(1)]);
    }
}
