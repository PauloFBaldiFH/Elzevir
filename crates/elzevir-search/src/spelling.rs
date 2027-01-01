// SPDX-License-Identifier: GPL-3.0-or-later
//! Spelling suggestions (docs/specs/catalog/advanced-search.md, item 60): the words each
//! field holds, and the one nearest a word the index does not hold.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use elzevir_app::field_search::SearchField;
use elzevir_app::search::{SearchDocument, SearchError};
use tantivy::query::FuzzyTermQuery;
use tantivy::tokenizer::{LowerCaser, TextAnalyzer};
use tantivy::{Searcher, Term};

use crate::fields::{exact_name, fold, named_values, typing_errors};
use crate::words::Words;
use crate::{TantivyIndex, error};

/// What separates a spelling term's field, folded word and written form.
const SEPARATOR: char = '\u{1f}';
/// What separates a folded word from its written form: more characters than the typing
/// errors allowed, so that a word is never taken for a shorter one and its form together.
const FORM: &str = "\u{1f}\u{1f}\u{1f}";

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
    let mut analyzer = TextAnalyzer::builder(Words::default())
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
                terms.push(format!("{field}{SEPARATOR}{folded}{FORM}{}", token.text));
            }
        }
    }
    terms.sort_unstable();
    terms.dedup();
    terms
}

/// The spelling term of the whole `word` in `field`, folded; `None` for a field without
/// spellings.
pub(crate) fn whole_word(field: SearchField, word: &str) -> Option<String> {
    let folded = fold(word);
    let name = spelling_name(field).filter(|_| !folded.is_empty())?;
    Some(format!("{name}{SEPARATOR}{folded}"))
}

/// How many typing errors apart two words are: letters missing, added or changed, and two
/// neighbours swapped.
fn errors_between(one: &str, other: &str) -> usize {
    let other: Vec<char> = other.chars().collect();
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=other.len()).collect();
    let mut previous = None;
    for (row, letter) in one.chars().enumerate() {
        let mut current = vec![row + 1];
        let mut left = row + 1;
        let mut beside = None;
        for (column, found) in other.iter().copied().enumerate() {
            let at = |line: &[usize], index: usize| line.get(index).copied().unwrap_or(usize::MAX);
            let mut errors = (left + 1)
                .min(at(&last, column + 1).saturating_add(1))
                .min(at(&last, column).saturating_add(usize::from(letter != found)));
            if let Some(two_back) = column.checked_sub(1)
                && previous == Some(found)
                && beside == Some(letter)
            {
                errors = errors.min(at(&before, two_back).saturating_add(1));
            }
            current.push(errors);
            left = errors;
            beside = Some(found);
        }
        before = std::mem::replace(&mut last, current);
        previous = Some(letter);
    }
    last.last().copied().unwrap_or(0)
}

impl TantivyIndex {
    /// The word nearest `word` in `field`, in the form most records write it, when the
    /// field does not hold `word`: within the approximate mode's typing errors, the one
    /// with the fewest, then the one most records hold (item 60). `None` for a word the field holds, a short word, one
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
        // The fewest errors, the most records, then the first in order.
        let best = near
            .into_iter()
            .map(|(found, records)| (errors_between(&folded, &found), Reverse(records), found))
            .min();
        match best {
            Some((_, _, best)) => self.written(&searcher, &prefix, &best).map(Some),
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
        let lower = format!("{prefix}{folded}{FORM}");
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
