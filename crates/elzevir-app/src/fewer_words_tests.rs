// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;

use elzevir_domain::catalog::InstanceId;

use super::*;
use crate::search::{FacetCounts, IndexBatch, SearchResults, Sort, number_without_label};

/// An index that finds only the text it knows, and keeps what it was asked.
struct Knows(&'static str, Mutex<Vec<String>>);

impl SearchIndex for Knows {
    fn cursor(&self) -> Result<i64, SearchError> {
        Ok(0)
    }

    fn apply(&self, _: IndexBatch) -> Result<(), SearchError> {
        Ok(())
    }

    fn search(
        &self,
        asked: &SearchQuery<'_>,
        _: SearchScope,
        _: usize,
        _: usize,
    ) -> Result<SearchResults, SearchError> {
        self.1.lock().unwrap().push(asked.text.to_owned());
        Ok(SearchResults {
            total: usize::from(asked.text == self.0),
            hits: Vec::new(),
        })
    }

    fn among(
        &self,
        _: &[InstanceId],
        _: SearchScope,
        _: Option<Sort>,
        _: usize,
        _: usize,
    ) -> Result<SearchResults, SearchError> {
        Ok(SearchResults {
            total: 0,
            hits: Vec::new(),
        })
    }

    fn facets(&self, _: &SearchQuery<'_>, _: SearchScope) -> Result<FacetCounts, SearchError> {
        Ok(FacetCounts::default())
    }
}

/// The words that find something and those left out for `typed`, when `known` is what the
/// index has, and how many times it was asked.
fn tried(typed: &str, known: &'static str) -> (Option<(String, Vec<String>)>, usize) {
    let index = Knows(known, Mutex::default());
    let rows = Rows::from_pairs(&[("q".to_owned(), typed.to_owned())], false);
    let base = SearchQuery::words("");
    let found = fewer_words(&index, &rows, base, SearchScope::Public).unwrap();
    let asked = index.1.lock().unwrap().len();
    (
        found.map(|found| (found.rows.first.text, found.left_out)),
        asked,
    )
}

#[test]
fn linking_words_go_first_and_then_the_year_and_the_word_book() {
    let left = |typed, known| tried(typed, known).0.unwrap().1;
    assert_eq!(left("capitães de areia", "capitães areia"), ["de"]);
    assert_eq!(left("O Iracema", "Iracema"), ["O"]);
    assert_eq!(left("livro iracema", "iracema"), ["livro"]);
    assert_eq!(left("iracema 2001", "iracema"), ["2001"]);
    assert_eq!(left("o iracema 2001", "iracema"), ["o", "2001"]);
    // The year stays when the linking word was all that was wrong.
    assert_eq!(left("iracema de 2001", "iracema 2001"), ["de"]);
}

#[test]
fn a_search_with_nothing_to_leave_out_is_not_tried_again() {
    assert_eq!(tried("dom casmurro", "casmurro"), (None, 0));
    assert_eq!(tried("1984", ""), (None, 0));
    assert_eq!(tried("o a", ""), (None, 0));
    assert_eq!(tried("\"capitães de areia\"", "capitães areia"), (None, 0));
    // A number that is no year is a word like the others.
    assert_eq!(tried("fahrenheit 451", "fahrenheit"), (None, 0));
    assert_eq!(tried("capitães de areia", "nada"), (None, 1));
}

#[test]
fn a_number_is_read_after_its_label() {
    for typed in [
        "ISBN 978-85-359-0277-1",
        "isbn:978-85-359-0277-1",
        "ISBN-13: 978-85-359-0277-1",
        "ISBN978-85-359-0277-1",
    ] {
        assert_eq!(number_without_label(typed), Some("978-85-359-0277-1"));
    }
    assert_eq!(number_without_label("ISSN 0100-204X"), Some("0100-204X"));
    for typed in [
        "isbn e ficha catalográfica",
        "ISBN",
        "978-85-359-0277-1",
        "éis",
        "issn 12",
    ] {
        assert_eq!(number_without_label(typed), None, "{typed}");
    }
}
