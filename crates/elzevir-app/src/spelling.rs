// SPDX-License-Identifier: GPL-3.0-or-later
//! "Did you mean …?" (docs/specs/catalog/advanced-search.md, item 60): a search with words
//! that finds nothing is offered again with each word its field does not hold replaced
//! by the nearest word the index holds.

use crate::advanced_search::{Mode, Row, RowField, Rows};
use crate::search::{SearchError, SearchIndex, SearchQuery, SearchScope};

/// `rows` with each word their fields do not hold replaced by the nearest one, when a word
/// changed and the corrected search, with `base`'s filters, ranges and order, finds
/// something in `scope`.
///
/// # Errors
///
/// When the index cannot be read.
pub fn suggestion<I: SearchIndex + ?Sized>(
    index: &I,
    rows: &Rows,
    base: SearchQuery<'_>,
    scope: SearchScope,
) -> Result<Option<Rows>, SearchError> {
    let mut fixed = rows.clone();
    let mut changed = false;
    for row in std::iter::once(&mut fixed.first).chain(fixed.later.iter_mut()) {
        if let Some(text) = corrected(index, row)? {
            row.text = text;
            changed = true;
        }
    }
    if !changed {
        return Ok(None);
    }
    let joined = if fixed.is_box() { None } else { fixed.query() };
    let asked = SearchQuery {
        text: if joined.is_some() {
            ""
        } else {
            &fixed.first.text
        },
        rows: joined.as_ref(),
        ..base
    };
    let found = index.search(&asked, scope, 0, 1)?.total;
    Ok((found > 0).then_some(fixed))
}

/// The row's text with its unknown words replaced, `None` when none was. Rows whose words
/// are already approximate, whole values, headings or codes keep their text.
fn corrected<I: SearchIndex + ?Sized>(index: &I, row: &Row) -> Result<Option<String>, SearchError> {
    let worded = row.field == RowField::Any || row.field.is_words();
    if !worded || matches!(row.mode, Mode::Approximate | Mode::Exact | Mode::Browse) {
        return Ok(None);
    }
    let mut changed = false;
    let mut words = Vec::new();
    for word in row.text.split_whitespace() {
        match index.nearest_word(row.field.search_field(), word)? {
            Some(near) if !near.eq_ignore_ascii_case(word) => {
                changed = true;
                words.push(near);
            }
            _ => words.push(word.to_owned()),
        }
    }
    Ok(changed.then(|| words.join(" ")))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::field_search::SearchField;
    use crate::search::{FacetCounts, IndexBatch, SearchResults};

    /// An index that knows two misspellings and finds something unless told not to.
    #[derive(Default)]
    struct Speller {
        finds_nothing: bool,
        asked: Mutex<Vec<(SearchField, String)>>,
    }

    impl SearchIndex for Speller {
        fn cursor(&self) -> Result<i64, SearchError> {
            Ok(0)
        }

        fn apply(&self, _: IndexBatch) -> Result<(), SearchError> {
            Ok(())
        }

        fn search(
            &self,
            _: &SearchQuery<'_>,
            _: SearchScope,
            _: usize,
            _: usize,
        ) -> Result<SearchResults, SearchError> {
            Ok(SearchResults {
                total: usize::from(!self.finds_nothing),
                hits: Vec::new(),
            })
        }

        fn among(
            &self,
            _: &[elzevir_domain::catalog::InstanceId],
            _: SearchScope,
            _: Option<crate::search::Sort>,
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

        fn nearest_word(
            &self,
            field: SearchField,
            word: &str,
        ) -> Result<Option<String>, SearchError> {
            self.asked.lock().unwrap().push((field, word.to_owned()));
            Ok(match word {
                "vemto" => Some("vento".to_owned()),
                "machdo" => Some("machado".to_owned()),
                _ => None,
            })
        }
    }

    fn rows(values: &[(&str, &str)]) -> Rows {
        let pairs: Vec<(String, String)> = values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Rows::from_pairs(&pairs, true)
    }

    fn texts(rows: &Rows) -> Vec<&str> {
        std::iter::once(&rows.first)
            .chain(&rows.later)
            .map(|row| row.text.as_str())
            .collect()
    }

    #[test]
    fn unknown_words_are_replaced_in_each_rows_field() {
        let index = Speller::default();
        let asked = rows(&[
            ("q", "vemto  azul"),
            ("q2", "machdo"),
            ("in2", "author"),
            ("op2", "or"),
        ]);
        let fixed = suggestion(&index, &asked, SearchQuery::words(""), SearchScope::Public)
            .unwrap()
            .unwrap();
        assert_eq!(texts(&fixed), ["vento azul", "machado"]);
        assert_eq!(fixed.later[0].field, RowField::Author);
        let asked_words = index.asked.lock().unwrap().clone();
        assert!(asked_words.contains(&(SearchField::Any, "vemto".to_owned())));
        assert!(asked_words.contains(&(SearchField::Contributor, "machdo".to_owned())));
    }

    #[test]
    fn nothing_is_suggested_without_a_change_or_a_result() {
        let known = rows(&[("q", "vento azul")]);
        let index = Speller::default();
        assert_eq!(
            suggestion(&index, &known, SearchQuery::words(""), SearchScope::Staff).unwrap(),
            None
        );
        let empty = Speller {
            finds_nothing: true,
            ..Speller::default()
        };
        let typo = rows(&[("q", "vemto")]);
        assert_eq!(
            suggestion(&empty, &typo, SearchQuery::words(""), SearchScope::Staff).unwrap(),
            None
        );
    }

    #[test]
    fn approximate_exact_browse_and_code_rows_keep_their_text() {
        let index = Speller::default();
        for kept in [
            rows(&[("q", "vemto"), ("m", "approximate")]),
            rows(&[("q", "vemto"), ("in", "title"), ("m", "exact")]),
            rows(&[("q", "vemto"), ("in", "title"), ("m", "browse")]),
            rows(&[("q", "vemto"), ("in", "identifier")]),
        ] {
            assert_eq!(
                suggestion(&index, &kept, SearchQuery::words(""), SearchScope::Staff).unwrap(),
                None
            );
        }
        assert!(index.asked.lock().unwrap().is_empty());
    }
}
