// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles of the home carousel: the first Instances of its source that the OPAC
//! shows, with a cover of a counted origin and a usable copy
//! (docs/specs/opac/cover-carousel.md, items 1 to 4), and those of a Showcase block
//! that searches (docs/specs/interface/page-builder.md, item 33).

use elzevir_app::carousel::{CarouselPick, CarouselTitles};
use elzevir_app::search::{SearchError, SearchHit, SearchScope, Sort};
use tantivy::Term;
use tantivy::query::{BooleanQuery, Occur, Query, TermQuery, TermSetQuery};
use tantivy::schema::IndexRecordOption;

use crate::TantivyIndex;

impl TantivyIndex {
    /// [`elzevir_app::search::SearchIndex::carousel`]: the two fields of item 4 and the
    /// OPAC's scope narrow the source, which keeps its own order.
    pub(crate) fn carousel_hits(
        &self,
        pick: &CarouselPick<'_>,
    ) -> Result<Vec<SearchHit>, SearchError> {
        if pick.limit == 0 || pick.origins.is_empty() {
            return Ok(Vec::new());
        }
        let seen = self.seen(SearchScope::Public)?;
        let covers = TermSetQuery::new(
            pick.origins
                .iter()
                .map(|origin| Term::from_field_text(self.fields.cover, origin.code())),
        );
        let usable: Box<dyn Query> = Box::new(TermQuery::new(
            Term::from_field_u64(self.fields.usable, 1),
            IndexRecordOption::Basic,
        ));
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = vec![(Occur::Must, Box::new(covers))];
        match pick.titles {
            CarouselTitles::Newest => clauses.push((Occur::Must, usable)),
            CarouselTitles::Among(instances, _) => {
                clauses.push((Occur::Must, usable));
                clauses.push((Occur::Must, Box::new(self.instances_query(instances))));
            }
            CarouselTitles::Matching(asked) => {
                // In the repository a published deposit is a copy the reader can open
                // (page-builder.md, item 33); `filtered` keeps only published deposits
                // for the OPAC.
                let copy: Box<dyn Query> = if crate::is_repository(asked) {
                    let deposit = TermQuery::new(
                        Term::from_field_text(self.fields.deposit, "published"),
                        IndexRecordOption::Basic,
                    );
                    Box::new(BooleanQuery::new(vec![
                        (Occur::Should, usable),
                        (Occur::Should, Box::new(deposit)),
                    ]))
                } else {
                    usable
                };
                clauses.push((Occur::Must, copy));
                clauses.push((Occur::Must, self.filtered(asked, SearchScope::Public)));
            }
        }
        let query = self.scoped(Box::new(BooleanQuery::new(clauses)), &seen);
        let found = match pick.titles {
            CarouselTitles::Newest => self.run(&*query, Sort::Newest, 0, pick.limit)?,
            CarouselTitles::Among(instances, sort) => {
                self.in_order(&*query, instances, sort, 0, pick.limit)?
            }
            CarouselTitles::Matching(asked) => self.run(&*query, asked.order(), 0, pick.limit)?,
        };
        Ok(found.hits)
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::carousel::CoverOrigin;
    use elzevir_app::cover_lookup::LinkSource;
    use elzevir_app::search::{IndexBatch, SearchDocument, SearchIndex};
    use elzevir_domain::catalog::InstanceId;

    use super::*;
    use crate::tests::{document, indexed};

    const KEPT_AND_GOOGLE: [CoverOrigin; 2] =
        [CoverOrigin::Kept, CoverOrigin::Link(LinkSource::Google)];

    fn book(instance: i64, cover: Option<CoverOrigin>) -> SearchDocument {
        let mut book = document(instance, instance, None, &["por"], &[]);
        book.title = format!("Título {instance}");
        book.cover = cover;
        book.usable = true;
        book
    }

    fn picked(index: &TantivyIndex, titles: CarouselTitles<'_>, limit: usize) -> Vec<i64> {
        let pick = CarouselPick {
            titles,
            origins: &KEPT_AND_GOOGLE,
            limit,
        };
        index
            .carousel(&pick)
            .unwrap()
            .iter()
            .map(|hit| hit.instance.0)
            .collect()
    }

    fn catalog() -> TantivyIndex {
        indexed(catalog_documents())
    }

    fn catalog_documents() -> Vec<SearchDocument> {
        let mut hidden = book(4, Some(CoverOrigin::Kept));
        hidden.finders = elzevir_app::search::Finders::Staff;
        let mut lost = book(5, Some(CoverOrigin::Kept));
        lost.usable = false;
        vec![
            book(1, Some(CoverOrigin::Kept)),
            book(2, Some(CoverOrigin::Link(LinkSource::Google))),
            book(3, None),
            hidden,
            lost,
            book(6, Some(CoverOrigin::Link(LinkSource::Amazon))),
            book(7, Some(CoverOrigin::Kept)),
            book(8, Some(CoverOrigin::Link(LinkSource::Google))),
        ]
    }

    #[test]
    fn new_titles_come_newest_first_with_a_counted_cover_and_a_usable_copy() {
        let index = catalog();
        // 3 has no cover, 4 is hidden from the OPAC, 5 has no usable copy, and 6's
        // Amazon address does not count while Amazon is off.
        assert_eq!(picked(&index, CarouselTitles::Newest, 12), [8, 7, 2, 1]);
        assert_eq!(picked(&index, CarouselTitles::Newest, 2), [8, 7]);
        assert!(picked(&index, CarouselTitles::Newest, 0).is_empty());
        let none = CarouselPick {
            titles: CarouselTitles::Newest,
            origins: &[],
            limit: 12,
        };
        assert!(index.carousel(&none).unwrap().is_empty());
    }

    #[test]
    fn a_list_keeps_its_own_order_or_its_sort_and_skips_what_does_not_count() {
        let index = catalog();
        let listed = [2, 4, 9, 7, 3, 1, 5, 8].map(InstanceId);
        assert_eq!(
            picked(&index, CarouselTitles::Among(&listed, None), 12),
            [2, 7, 1, 8]
        );
        assert_eq!(
            picked(&index, CarouselTitles::Among(&listed, None), 3),
            [2, 7, 1]
        );
        // Every title is "Livro {n}" as a Work: the title sort keeps the Instance order.
        assert_eq!(
            picked(
                &index,
                CarouselTitles::Among(&listed, Some(Sort::Title)),
                12
            ),
            [1, 2, 7, 8]
        );
        assert!(picked(&index, CarouselTitles::Among(&[], None), 12).is_empty());
    }

    #[test]
    fn a_search_keeps_its_order_and_in_the_repository_a_deposit_is_a_copy() {
        // page-builder.md, item 33: a saved search or a digital collection.
        use elzevir_app::repository::{
            DepositId, DepositState, DigitalCollectionId, PublishedDeposit,
        };
        use elzevir_app::search::{Filter, SearchQuery};
        let theses = DigitalCollectionId(0x2a);
        let deposited = |instance, state, cover| {
            let mut book = book(instance, cover);
            book.usable = false;
            book.deposit = Some(state);
            book.repository = Some(PublishedDeposit {
                id: DepositId(u128::try_from(instance).unwrap()),
                collections: vec![(theses, "Teses".to_owned())],
                media_types: vec!["application/pdf".to_owned()],
                primary_media_type: Some("application/pdf".to_owned()),
            });
            book
        };
        let mut documents: Vec<SearchDocument> = catalog_documents();
        documents.push(deposited(
            9,
            DepositState::Published,
            Some(CoverOrigin::Kept),
        ));
        documents.push(deposited(10, DepositState::Draft, Some(CoverOrigin::Kept)));
        documents.push(deposited(11, DepositState::Published, None));
        let index = indexed(documents);
        let matching =
            |asked: &SearchQuery<'_>| picked(&index, CarouselTitles::Matching(asked), 12);
        // Every catalog title, newest first, with the carousel's rules: the deposits
        // without an Item are no copy in the catalog.
        let newest = SearchQuery {
            sort: Some(Sort::Newest),
            ..SearchQuery::words("")
        };
        assert_eq!(matching(&newest), [8, 7, 2, 1]);
        let by_title = SearchQuery {
            sort: Some(Sort::Title),
            ..SearchQuery::words("")
        };
        assert_eq!(matching(&by_title), [1, 2, 7, 8]);
        // The repository: a published deposit is the copy; a draft is no deposit for the
        // OPAC, and a title without a cover never shows.
        let filters = Filter::parse([
            ("deposit", "published"),
            ("digital_collection", format!("{:032x}", theses.0).as_str()),
        ]);
        let collection = SearchQuery {
            filters: &filters,
            sort: Some(Sort::Newest),
            ..SearchQuery::words("")
        };
        assert_eq!(matching(&collection), [9]);
    }

    #[test]
    fn a_hit_carries_what_the_carousel_writes_under_a_cover() {
        let index = catalog();
        let pick = CarouselPick {
            titles: CarouselTitles::Newest,
            origins: &KEPT_AND_GOOGLE,
            limit: 1,
        };
        let hits = index.carousel(&pick).unwrap();
        assert_eq!(hits[0].title, "Título 8");
    }

    /// Between a commit and the reload after it, a search still answers from before. What
    /// a page keeps by the cursor would else be the old titles under the new cursor, until
    /// some other change (docs/specs/opac/cover-carousel.md, item 4).
    #[test]
    fn the_cursor_moves_only_when_a_search_sees_the_change() {
        let index = indexed(vec![document(1, 1, None, &[], &[])]);
        {
            let mut writer = index.writer.lock().unwrap();
            let added = index.document(&document(2, 2, None, &[], &[]));
            writer.add_document(added).unwrap();
            let mut commit = writer.prepare_commit().unwrap();
            commit.set_payload("2");
            commit.commit().unwrap();
        }
        let shown = || index.reader.searcher().num_docs();
        assert_eq!((shown(), index.cursor().unwrap()), (1, 1));

        index
            .apply(IndexBatch {
                upserts: Vec::new(),
                removals: Vec::new(),
                cursor: 3,
            })
            .unwrap();
        assert_eq!((shown(), index.cursor().unwrap()), (2, 3));
    }
}
