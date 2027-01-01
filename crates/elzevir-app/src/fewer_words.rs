// SPDX-License-Identifier: GPL-3.0-or-later
//! The second try of a search that found nothing (docs/specs/catalog/search.md, item 5d):
//! who remembers a title almost right leaves out or changes its small words, or adds the
//! year, and no record has all the words.

use crate::advanced_search::Rows;
use crate::listing::sort_key;
use crate::search::{SearchError, SearchIndex, SearchQuery, SearchScope};

/// The words that only link others, without accents, in Portuguese and the English of the
/// titles the libraries have.
const LINKING: [&str; 33] = [
    "a", "aos", "ao", "and", "as", "com", "da", "das", "de", "do", "dos", "e", "em", "na", "nas",
    "no", "nos", "o", "of", "os", "ou", "para", "pela", "pelas", "pelo", "pelos", "por", "the",
    "to", "um", "uma", "umas", "uns",
];

/// The words that say what is wanted and not which.
const KIND: [&str; 2] = ["livro", "livros"];

/// A search with fewer words, which finds something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FewerWords {
    /// The search box with the words that stay.
    pub rows: Rows,
    /// The words typed, all of them.
    pub typed: String,
    /// The words left out, as typed and in order.
    pub left_out: Vec<String>,
}

/// The search box of `rows` without its linking words, and then also without the year and
/// the word "book", when what is left finds something in `scope` with the filters, ranges
/// and order of `base`. `None` for the rows of an advanced search, whose words were put each
/// in its place, and for a phrase.
///
/// # Errors
///
/// When the index cannot be read.
pub fn fewer_words<I: SearchIndex + ?Sized>(
    index: &I,
    rows: &Rows,
    base: SearchQuery<'_>,
    scope: SearchScope,
) -> Result<Option<FewerWords>, SearchError> {
    let typed = rows.first.text.trim();
    if !rows.is_box() || typed.contains('"') {
        return Ok(None);
    }
    let mut tried = 0;
    for leaves_out in [is_linking, is_dispensable] {
        let (left_out, kept): (Vec<&str>, Vec<&str>) =
            typed.split_whitespace().partition(|word| leaves_out(word));
        // The second try is another one only when it leaves out more.
        if left_out.len() == tried || kept.is_empty() {
            continue;
        }
        tried = left_out.len();
        let mut rows = rows.clone();
        rows.first.text = kept.join(" ");
        let asked = SearchQuery {
            text: &rows.first.text,
            rows: None,
            ..base
        };
        if index.search(&asked, scope, 0, 1)?.total > 0 {
            return Ok(Some(FewerWords {
                rows,
                typed: typed.to_owned(),
                left_out: left_out.into_iter().map(str::to_owned).collect(),
            }));
        }
    }
    Ok(None)
}

fn is_linking(word: &str) -> bool {
    LINKING.contains(&sort_key(word).as_str())
}

/// Whether the search can do without `word`: a linking one, the year or the word "book".
fn is_dispensable(word: &str) -> bool {
    let year = word.len() == 4
        && word.bytes().all(|byte| byte.is_ascii_digit())
        && matches!(word.as_bytes().first(), Some(b'1' | b'2'));
    year || is_linking(word) || KIND.contains(&sort_key(word).as_str())
}

#[cfg(test)]
#[path = "fewer_words_tests.rs"]
mod tests;
