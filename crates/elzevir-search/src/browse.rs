// SPDX-License-Identifier: GPL-3.0-or-later
//! Browsing a field's headings (docs/specs/catalog/advanced-search.md, items 58 and 59): a
//! walk along the sorted `browse_key` terms, each heading counted by its exact key.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::browse::{BROWSE_PAGE, BrowseField, BrowseFrom, BrowsePage, Heading};
use elzevir_app::search::{SearchError, SearchScope};
use tantivy::collector::Count;
use tantivy::query::{Query, TermQuery};
use tantivy::schema::IndexRecordOption;
use tantivy::{Searcher, Term};

use crate::fields::{BROWSE_SEPARATOR, start_key};
use crate::visibility::Seen;
use crate::{TantivyIndex, error};

/// Keys read from the terms at a time: more than a page, since a heading that only
/// deleted or hidden Instances carry is skipped.
const CANDIDATES: usize = 64;

/// The keys of a walk, each with the forms its terms give.
type Candidates = Vec<(String, BTreeSet<String>)>;

/// One walk along a field's headings.
struct Walk<'a> {
    index: &'a TantivyIndex,
    searcher: Searcher,
    field: BrowseField,
    /// What the scope leaves out, read before the searcher.
    seen: Seen,
    /// `{field}\u{1f}`, before every term of the field.
    prefix: String,
}

impl TantivyIndex {
    /// One page of `field`'s headings from `from` (item 58).
    pub(crate) fn browse_page(
        &self,
        field: BrowseField,
        from: &BrowseFrom,
        scope: SearchScope,
    ) -> Result<BrowsePage, SearchError> {
        let seen = self.seen(scope)?;
        let walk = Walk {
            index: self,
            searcher: self.reader.searcher(),
            field,
            seen,
            prefix: format!("{}{BROWSE_SEPARATOR}", field.name()),
        };
        match from {
            BrowseFrom::At(text) => walk.forward(&start_key(text)),
            BrowseFrom::Before(key) => {
                let key = start_key(key);
                let page = walk.backward(&key)?;
                // A short page at the start: the whole first page instead.
                if page.headings.len() < BROWSE_PAGE && page.previous.is_none() {
                    walk.forward("")
                } else {
                    Ok(page)
                }
            }
        }
    }
}

impl Walk<'_> {
    /// The headings from `key` on, and the key the next page starts at.
    fn forward(&self, key: &str) -> Result<BrowsePage, SearchError> {
        let mut headings = Vec::new();
        let mut lower = format!("{}{key}", self.prefix);
        while headings.len() <= BROWSE_PAGE {
            let candidates = self.candidates(Some(&lower), None)?;
            let Some((last, _)) = candidates.last() else {
                break;
            };
            // Every term of a later key sorts at or after the last key and a space.
            lower = format!("{}{last} ", self.prefix);
            let exhausted = candidates.len() < CANDIDATES;
            for (key, forms) in candidates {
                if headings.len() > BROWSE_PAGE {
                    break;
                }
                headings.extend(self.heading(key, &forms)?);
            }
            if exhausted {
                break;
            }
        }
        let next = (headings.len() > BROWSE_PAGE)
            .then(|| headings.pop().map(|heading| heading.key))
            .flatten();
        let previous = self.previous(headings.first())?;
        Ok(BrowsePage {
            headings,
            previous,
            next,
        })
    }

    /// The page of headings just before `key`.
    fn backward(&self, key: &str) -> Result<BrowsePage, SearchError> {
        let mut headings = Vec::new();
        let mut upper = format!("{}{key}", self.prefix);
        while headings.len() < BROWSE_PAGE {
            let candidates = self.candidates(None, Some(&upper))?;
            let Some((first, _)) = candidates.last() else {
                break;
            };
            upper = format!("{}{first}", self.prefix);
            let exhausted = candidates.len() < CANDIDATES;
            for (key, forms) in candidates {
                if headings.len() == BROWSE_PAGE {
                    break;
                }
                headings.extend(self.heading(key, &forms)?);
            }
            if exhausted {
                break;
            }
        }
        headings.reverse();
        let previous = self.previous(headings.first())?;
        Ok(BrowsePage {
            headings,
            previous,
            next: Some(key.to_owned()),
        })
    }

    /// `first`'s key when a term lies before it.
    fn previous(&self, first: Option<&Heading>) -> Result<Option<String>, SearchError> {
        let Some(first) = first else {
            return Ok(None);
        };
        let upper = format!("{}{}", self.prefix, first.key);
        let before = self.candidates_limited(None, Some(&upper), 1)?;
        Ok((!before.is_empty()).then(|| first.key.clone()))
    }

    /// Up to [`CANDIDATES`] keys of the field at or after `lower` (forward) or before
    /// `upper` (backward, the nearest first).
    fn candidates(
        &self,
        lower: Option<&str>,
        upper: Option<&str>,
    ) -> Result<Candidates, SearchError> {
        self.candidates_limited(lower, upper, CANDIDATES)
    }

    fn candidates_limited(
        &self,
        lower: Option<&str>,
        upper: Option<&str>,
        most: usize,
    ) -> Result<Candidates, SearchError> {
        let backward = upper.is_some();
        // The field's terms end before `{field}` and the character after the separator.
        let end = format!("{} ", self.field.name());
        let mut keys: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for segment in self.searcher.segment_readers() {
            let inverted = segment
                .inverted_index(self.index.fields.browse_key)
                .map_err(error)?;
            let mut range = inverted.terms().range();
            range = range.ge(lower.unwrap_or(&self.prefix));
            range = range.lt(upper.unwrap_or(&end));
            if backward {
                range = range.backward();
            }
            let mut stream = range.into_stream().map_err(error)?;
            let mut seen: BTreeSet<String> = BTreeSet::new();
            while stream.advance() {
                let Some((key, form)) = std::str::from_utf8(stream.key())
                    .ok()
                    .and_then(|term| term.strip_prefix(&self.prefix))
                    .and_then(|rest| rest.split_once(BROWSE_SEPARATOR))
                else {
                    continue;
                };
                if !seen.contains(key) {
                    if seen.len() == most {
                        break;
                    }
                    seen.insert(key.to_owned());
                }
                keys.entry(key.to_owned())
                    .or_default()
                    .insert(form.to_owned());
            }
        }
        let ordered: Candidates = if backward {
            keys.into_iter().rev().take(most).collect()
        } else {
            keys.into_iter().take(most).collect()
        };
        Ok(ordered)
    }

    /// `key`'s heading in the form most Instances carry, or `None` when no Instance the
    /// scope sees carries it.
    fn heading(
        &self,
        key: String,
        forms: &BTreeSet<String>,
    ) -> Result<Option<Heading>, SearchError> {
        let exact = Term::from_field_text(
            self.index.fields.exact_key,
            &format!("{}:{key}", self.field.name()),
        );
        let instances = self.count(exact)?;
        if instances == 0 {
            return Ok(None);
        }
        let mut best: Option<(usize, &String)> = None;
        for form in forms {
            let carried = if forms.len() == 1 {
                instances
            } else {
                let term = format!("{}{key}{BROWSE_SEPARATOR}{form}", self.prefix);
                self.count(Term::from_field_text(self.index.fields.browse_key, &term))?
            };
            if best.is_none_or(|(most, _)| carried > most) {
                best = Some((carried, form));
            }
        }
        Ok(best.map(|(_, form)| Heading {
            text: form.clone(),
            key,
            instances,
        }))
    }

    /// The Instances the scope sees that have `term`.
    fn count(&self, term: Term) -> Result<usize, SearchError> {
        let query: Box<dyn Query> = Box::new(TermQuery::new(term, IndexRecordOption::Basic));
        self.searcher
            .search(&*self.index.scoped(query, &self.seen), &Count)
            .map_err(error)
    }
}

#[cfg(test)]
#[path = "browse_tests.rs"]
mod tests;
