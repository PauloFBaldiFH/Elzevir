// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding a record by its cancelled and wrong numbers
//! (docs/specs/catalog/cancelled-numbers.md, item 5).

use elzevir_app::search::normalized_identifier;
use elzevir_domain::catalog::IdentifierKind;
use tantivy::Term;
use tantivy::query::{BoostQuery, Occur, Query, TermQuery};
use tantivy::schema::IndexRecordOption;

use crate::TantivyIndex;

impl TantivyIndex {
    /// Makes the search box find a record by its cancelled and wrong numbers too, or not
    /// (Koha: `SearchCancelledAndInvalidISBNandISSN`). Off until set.
    pub fn cancelled_numbers(&mut self, on: bool) {
        self.cancelled_numbers = on;
    }

    /// What the search box adds for `typed`: the record comes after the one whose number
    /// it is and before any word.
    pub(crate) fn cancelled_clause(&self, typed: &str) -> Option<(Occur, Box<dyn Query>)> {
        self.cancelled_numbers.then(|| {
            let number = normalized_identifier(IdentifierKind::Isbn, typed);
            let term = Term::from_field_text(self.fields.cancelled_number, &number);
            let query: Box<dyn Query> = Box::new(TermQuery::new(term, IndexRecordOption::Basic));
            let boosted: Box<dyn Query> = Box::new(BoostQuery::new(query, 5.0));
            (Occur::Should, boosted)
        })
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::search::{SearchDocument, SearchIndex, SearchQuery, SearchScope};

    use crate::TantivyIndex;
    use crate::tests::{document, indexed};

    #[test]
    fn a_cancelled_number_finds_its_record_when_the_library_wants_it() {
        let mut index = indexed(vec![
            SearchDocument {
                cancelled_numbers: vec!["0804429570".into()],
                ..document(1, 1, None, &[], &[])
            },
            SearchDocument {
                identifiers: vec!["0804429570".into()],
                ..document(2, 2, None, &[], &[])
            },
        ]);
        let found = |index: &TantivyIndex| -> Vec<i64> {
            let query = SearchQuery::words("0-8044-2957-0");
            let page = index.search(&query, SearchScope::Public, 0, 10).unwrap();
            page.hits.iter().map(|hit| hit.instance.0).collect()
        };
        assert_eq!(found(&index), [2]);
        index.cancelled_numbers(true);
        assert_eq!(found(&index), [2, 1]);
    }
}
