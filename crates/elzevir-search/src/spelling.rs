// SPDX-License-Identifier: GPL-3.0-or-later
//! Spelling suggestions (docs/specs/catalog/advanced-search.md, item 60): the words each
//! field holds, and the one nearest a word the index does not hold.

use std::collections::BTreeMap;

use elzevir_app::field_search::SearchField;
use elzevir_app::search::{SearchDocument, SearchError};
use tantivy::query::FuzzyTermQuery;
use tantivy::tokenizer::{LowerCaser, SimpleTokenizer, TextAnalyzer};
use tantivy::{Searcher, Term};

use crate::fields::{exact_name, fold, named_values, typing_errors};
use crate::{TantivyIndex, error};

/// What separates a spelling term's field, folded word and written form.
const SEPARATOR: char = '\u{1f}';

/// The name of the words a field searches, `any` for the search box and every field; `None`
/// for a field of codes.
const fn spelling_name(field: SearchField) -> Option<&'static str> {
    match field {
        SearchField::Any => Some("any"),
        SearchField::Note => Some("note"),
        field => exact_name(field),
    }
}

/// The spelling terms of a document: each word of each searched field, folded and in its
/// lower-case form, under the field's name and under `any`.
pub(crate) fn terms(source: &SearchDocument) -> Vec<String> {
    let mut analyzer = TextAnalyzer::builder(SimpleTokenizer::default())
        .filter(LowerCaser)
        .build();
    let notes = source
        .summary
        .iter()
        .chain(&source.notes)
        .chain(&source.details)
        .map(|note| ("note", note));
    let mut terms = Vec::new();
    for (name, value) in named_values(source).into_iter().chain(notes) {
        let mut stream = analyzer.token_stream(value);
        while let Some(token) = stream.next() {
            let folded = fold(&token.text);
            if folded.is_empty() {
                continue;
            }
            for field in [name, "any"] {
                terms.push(format!("{field}{SEPARATOR}{folded}"));
                terms.push(format!(
                    "{field}{SEPARATOR}{folded}{SEPARATOR}{}",
                    token.text
                ));
            }
        }
    }
    terms.sort_unstable();
    terms.dedup();
    terms
}

impl TantivyIndex {
    /// The word nearest `word` in `field`, in the form most records write it, when the
    /// field does not hold `word`: within the approximate mode's typing errors, the one
    /// most records hold (item 60). `None` for a word the field holds, a short word, one
    /// with digits, or a field of codes.
    pub(crate) fn nearest_word(
        &self,
        field: SearchField,
        word: &str,
    ) -> Result<Option<String>, SearchError> {
        let Some(name) = spelling_name(field) else {
            return Ok(None);
        };
        let folded = fold(word);
        let edits = typing_errors(&folded);
        if edits == 0 || folded.chars().any(|letter| letter.is_ascii_digit()) {
            return Ok(None);
        }
        let searcher = self.reader.searcher();
        let prefix = format!("{name}{SEPARATOR}");
        let typed = format!("{prefix}{folded}");
        let mut near: BTreeMap<String, u64> = BTreeMap::new();
        let query = FuzzyTermQuery::new(
            Term::from_field_text(self.fields.spelling, &typed),
            edits,
            true,
        );
        for segment in searcher.segment_readers() {
            let inverted = segment
                .inverted_index(self.fields.spelling)
                .map_err(error)?;
            let automaton = query.automaton().map_err(error)?;
            let mut stream = inverted
                .terms()
                .search(automaton)
                .into_stream()
                .map_err(error)?;
            while stream.advance() {
                let Some(found) = std::str::from_utf8(stream.key())
                    .ok()
                    .and_then(|term| term.strip_prefix(&prefix))
                    .filter(|found| !found.contains(SEPARATOR))
                else {
                    continue;
                };
                *near.entry(found.to_owned()).or_default() += u64::from(stream.value().doc_freq);
            }
        }
        // The field holds the word: nothing to correct.
        if near.contains_key(&folded) {
            return Ok(None);
        }
        // The most records, then the first in order.
        let best = near
            .into_iter()
            .max_by(|(left, many), (right, more)| many.cmp(more).then_with(|| right.cmp(left)));
        match best {
            Some((best, _)) => self.written(&searcher, &prefix, &best).map(Some),
            None => Ok(None),
        }
    }

    /// The lower-case form most records write the folded word `folded` in.
    fn written(
        &self,
        searcher: &Searcher,
        prefix: &str,
        folded: &str,
    ) -> Result<String, SearchError> {
        let lower = format!("{prefix}{folded}{SEPARATOR}");
        let upper = format!("{prefix}{folded} ");
        let mut forms: BTreeMap<String, u64> = BTreeMap::new();
        for segment in searcher.segment_readers() {
            let inverted = segment
                .inverted_index(self.fields.spelling)
                .map_err(error)?;
            let mut stream = inverted
                .terms()
                .range()
                .ge(&lower)
                .lt(&upper)
                .into_stream()
                .map_err(error)?;
            while stream.advance() {
                if let Some(form) = std::str::from_utf8(stream.key())
                    .ok()
                    .and_then(|term| term.strip_prefix(&lower))
                {
                    *forms.entry(form.to_owned()).or_default() +=
                        u64::from(stream.value().doc_freq);
                }
            }
        }
        Ok(forms
            .into_iter()
            .max_by(|(left, many), (right, more)| many.cmp(more).then_with(|| right.cmp(left)))
            .map_or_else(|| folded.to_owned(), |(form, _)| form))
    }
}

#[cfg(test)]
#[path = "spelling_tests.rs"]
mod tests;
