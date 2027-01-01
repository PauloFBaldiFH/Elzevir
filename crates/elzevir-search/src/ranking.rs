// SPDX-License-Identifier: GPL-3.0-or-later
//! The order of what a search finds (docs/specs/catalog/search.md, items 6 and 6a).

use elzevir_app::field_search::WordMatch;
use elzevir_app::search::{SearchDocument, SearchError, SearchResults, Sort};
use tantivy::collector::sort_key::{SortBySimilarityScore, SortByStaticFastValue, SortByString};
use tantivy::collector::{Count, TopDocs};
use tantivy::query::{BooleanQuery, ConstScoreQuery, Occur, Query, RegexQuery, TermQuery};
use tantivy::schema::IndexRecordOption;
use tantivy::{DocAddress, Order, Score, TantivyDocument, Term};

use crate::fields::{escape, start_key};
use crate::schema::{
    ACQUIRED_FIRST, ACQUIRED_LAST, AUTHOR_SORT, SHELF_SORT, TITLE_SORT, YEAR_SORT,
};
use crate::{TantivyIndex, error};

/// What a record is worth when a code of it is the text typed: more than any title.
pub(crate) const CODE: Score = 10_000.0;
/// The same for a cancelled number: after the record the number is of.
pub(crate) const CANCELLED_CODE: Score = 5_000.0;
/// What a title equal to the text typed is worth: more than words repeated in every field.
const SAME_TITLE: Score = 1_000.0;
/// What a title that begins with the text typed is worth.
const TITLE_START: Score = 100.0;

/// The words of the longest search read as a title with its author.
const MAX_TITLE_AND_AUTHOR: usize = 12;

/// The longest initial article, with its space (`uma `, `the `).
const LONGEST_ARTICLE: usize = 4;

/// What `query` finds, each at `score`.
pub(crate) fn worth(score: Score, query: Box<dyn Query>) -> Box<dyn Query> {
    Box::new(ConstScoreQuery::new(query, score))
}

/// The title of the Instance of `source` whole, folded, and the same without its initial
/// article, which the order by title already left out.
pub(crate) fn title_keys(source: &SearchDocument) -> Vec<String> {
    let whole = start_key(&source.title);
    if whole.is_empty() {
        return Vec::new();
    }
    let filed = start_key(&source.title_key);
    let without = (1..=LONGEST_ARTICLE)
        .filter_map(|length| whole.split_at_checked(length))
        .find(|(article, rest)| article.ends_with(' ') && filed.starts_with(rest))
        .map(|(_, rest)| rest.to_owned());
    std::iter::once(whole).chain(without).collect()
}

impl TantivyIndex {
    /// `found`, what the search box finds for `text`, with the title the text names first:
    /// a book about a work repeats the work's title in its subjects and notes, and by its
    /// words alone it would come before the work.
    pub(crate) fn named_titles(&self, text: &str, found: Box<dyn Query>) -> Box<dyn Query> {
        let key = start_key(text);
        if key.is_empty() {
            return found;
        }
        let f = &self.fields;
        // `found` alone says what is found: a title only weighs.
        let mut clauses = vec![(Occur::Must, found)];
        clauses.extend(
            self.title(&key)
                .map(|title| (Occur::Should, worth(SAME_TITLE, title))),
        );
        if let Ok(starts) =
            RegexQuery::from_pattern(&format!("{}( .*)?", escape(&key)), f.title_start)
        {
            clauses.push((Occur::Should, worth(TITLE_START, Box::new(starts))));
        }
        let words: Vec<&str> = key.split(' ').collect();
        if words.len() <= MAX_TITLE_AND_AUTHOR {
            for at in 1..words.len() {
                let (left, right) = words.split_at(at);
                let (left, right) = (left.join(" "), right.join(" "));
                for (title, author) in [(&left, &right), (&right, &left)] {
                    let Some(title) = self.title(title) else {
                        continue;
                    };
                    let of = self.words(&[f.contributor], WordMatch::All, author);
                    let both = BooleanQuery::new(vec![(Occur::Must, title), (Occur::Must, of)]);
                    clauses.push((Occur::Should, worth(SAME_TITLE, Box::new(both))));
                }
            }
        }
        Box::new(BooleanQuery::new(clauses))
    }

    /// The records whose title is `key`, `None` when there is none, which costs one look at
    /// the index.
    fn title(&self, key: &str) -> Option<Box<dyn Query>> {
        let term = Term::from_field_text(self.fields.title_key, key);
        // An index that cannot be read fails the search itself, right after.
        let held = self.reader.searcher().doc_freq(&term).unwrap_or(0);
        (held > 0)
            .then(|| Box::new(TermQuery::new(term, IndexRecordOption::Basic)) as Box<dyn Query>)
    }

    /// Runs `query` in `order`: by relevance (Instance order among equal scores), or by a
    /// key with ties in Instance order (docs/specs/catalog/advanced-search.md, item 10).
    pub(crate) fn run(
        &self,
        query: &dyn Query,
        order: Sort,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError> {
        let searcher = self.reader.searcher();
        if limit == 0 {
            let total = searcher.search(query, &Count).map_err(error)?;
            return Ok(SearchResults {
                total,
                hits: Vec::new(),
            });
        }
        let top = TopDocs::with_limit(limit).and_offset(offset);
        let instance = (
            SortByStaticFastValue::<u64>::for_field("instance"),
            Order::Asc,
        );
        let text = |field: &str, direction| (SortByString::for_field(field), direction);
        let (found, total) = match order {
            Sort::Relevance => {
                // The ties are broken while the page is cut, or a book of a tie could fall
                // on two pages and another on none.
                let score = (SortBySimilarityScore, Order::Desc);
                let (found, total) = searcher
                    .search(query, &(top.order_by((score, instance)), Count))
                    .map_err(error)?;
                let found = found.into_iter().map(|((score, _), at)| (score, at));
                (found.collect(), total)
            }
            Sort::Title | Sort::TitleDesc | Sort::Author | Sort::AuthorDesc => {
                let key = match order {
                    Sort::TitleDesc => text(TITLE_SORT, Order::Desc),
                    Sort::Author => text(AUTHOR_SORT, Order::Asc),
                    Sort::AuthorDesc => text(AUTHOR_SORT, Order::Desc),
                    _ => text(TITLE_SORT, Order::Asc),
                };
                let (found, total) = searcher
                    .search(query, &(top.order_by((key, instance)), Count))
                    .map_err(error)?;
                (unscored(found), total)
            }
            Sort::Newest => {
                // Instance numbers grow as records are catalogued or imported.
                let newest = (
                    SortByStaticFastValue::<u64>::for_field("instance"),
                    Order::Desc,
                );
                let (found, total) = searcher
                    .search(query, &(top.order_by(newest), Count))
                    .map_err(error)?;
                (unscored(found), total)
            }
            Sort::CallNumber | Sort::CallNumberDesc => {
                let direction = if order == Sort::CallNumber {
                    Order::Asc
                } else {
                    Order::Desc
                };
                let (found, total) = searcher
                    .search(
                        query,
                        &(top.order_by((text(SHELF_SORT, direction), instance)), Count),
                    )
                    .map_err(error)?;
                (unscored(found), total)
            }
            Sort::Date | Sort::DateAsc | Sort::Acquired | Sort::AcquiredDesc => {
                let (field, direction) = match order {
                    Sort::Date => (YEAR_SORT, Order::Desc),
                    Sort::DateAsc => (YEAR_SORT, Order::Asc),
                    Sort::Acquired => (ACQUIRED_FIRST, Order::Asc),
                    _ => (ACQUIRED_LAST, Order::Desc),
                };
                let key = (SortByStaticFastValue::<u64>::for_field(field), direction);
                let (found, total) = searcher
                    .search(query, &(top.order_by((key, instance)), Count))
                    .map_err(error)?;
                (unscored(found), total)
            }
        };
        let mut hits = Vec::with_capacity(found.len());
        for (score, address) in found {
            let document: TantivyDocument = searcher.doc(address).map_err(error)?;
            if let Some(hit) = self.hit(score, &document) {
                hits.push(hit);
            }
        }
        Ok(SearchResults { total, hits })
    }
}

/// Hits sorted by a key, each given the same score so the order stays as sorted.
fn unscored<K>(found: Vec<(K, DocAddress)>) -> Vec<(Score, DocAddress)> {
    found
        .into_iter()
        .map(|(_, address)| (1.0, address))
        .collect()
}

#[cfg(test)]
#[path = "ranking_tests.rs"]
mod tests;
