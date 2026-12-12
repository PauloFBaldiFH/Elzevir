// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles of the home carousel: the first Instances of its source that the OPAC
//! shows, with a cover of a counted origin and a usable copy
//! (docs/specs/opac/cover-carousel.md, items 1 to 4).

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
        let covers = TermSetQuery::new(
            pick.origins
                .iter()
                .map(|origin| Term::from_field_text(self.fields.cover, origin.code())),
        );
        let usable = TermQuery::new(
            Term::from_field_u64(self.fields.usable, 1),
            IndexRecordOption::Basic,
        );
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = vec![
            (Occur::Must, Box::new(covers)),
            (Occur::Must, Box::new(usable)),
        ];
        if let CarouselTitles::Among(instances, _) = pick.titles {
            clauses.push((Occur::Must, Box::new(self.instances_query(instances))));
        }
        let query = self.scoped(Box::new(BooleanQuery::new(clauses)), SearchScope::Public);
        let found = match pick.titles {
            CarouselTitles::Newest => self.run(&*query, Sort::Newest, 0, pick.limit)?,
            CarouselTitles::Among(instances, sort) => {
                self.in_order(&*query, instances, sort, 0, pick.limit)?
            }
        };
        Ok(found.hits)
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::carousel::CoverOrigin;
    use elzevir_app::cover_lookup::LinkSource;
    use elzevir_app::search::{SearchDocument, SearchIndex};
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
        let mut hidden = book(4, Some(CoverOrigin::Kept));
        hidden.opac_hidden = true;
        let mut lost = book(5, Some(CoverOrigin::Kept));
        lost.usable = false;
        indexed(vec![
            book(1, Some(CoverOrigin::Kept)),
            book(2, Some(CoverOrigin::Link(LinkSource::Google))),
            book(3, None),
            hidden,
            lost,
            book(6, Some(CoverOrigin::Link(LinkSource::Amazon))),
            book(7, Some(CoverOrigin::Kept)),
            book(8, Some(CoverOrigin::Link(LinkSource::Google))),
        ])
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
}
