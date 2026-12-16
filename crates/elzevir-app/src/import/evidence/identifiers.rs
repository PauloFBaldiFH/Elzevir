// SPDX-License-Identifier: GPL-3.0-or-later
//! Combine whole-cell identifier evidence with heading and table evidence.
//! ISBN follows the weighted contract of ADR 0013; ISSN and DOI keep the
//! version 3 rules until they move to it.
use super::detectors::{
    Contribution, DISTINCT_CAP, Hypothesis, ISBN_HEADING, ISBN_INVALID, ISBN10, ISBN13, ISMN_PREFIX,
};
use super::{Accumulator, Assessment, Column, Scheme};
use elzevir_domain::capture::capture_isbn;

const MIN_EXAMPLES: usize = 3;

impl Accumulator {
    pub(super) fn observe_identifier(&mut self, text: &str) {
        // Every cell is an ISBN candidate, whatever its length or another
        // scheme's reading of it.
        self.observe_isbn(text);
        let c = &mut self.column;
        let Some((scheme, value)) = Scheme::recognize(text) else {
            return;
        };
        let (examples, count) = match scheme {
            Scheme::Isbn => return,
            Scheme::Issn => {
                c.valid_issns += 1;
                if text.contains('-') {
                    c.hyphenated_issns += 1;
                }
                (&mut self.issns, &mut c.canonical_issns_up_to_three)
            }
            Scheme::Doi => {
                c.doi_patterns += 1;
                (&mut self.dois, &mut c.canonical_dois_up_to_three)
            }
        };
        if examples.len() < MIN_EXAMPLES {
            examples.insert(value);
            *count = examples.len();
        }
    }

    fn observe_isbn(&mut self, text: &str) {
        let c = &mut self.column;
        let Some(key) = capture_isbn(text) else {
            if isbn_shaped(text) && self.invalid_isbns.len() < DISTINCT_CAP {
                self.invalid_isbns.insert(text.to_ascii_uppercase());
            }
            return;
        };
        // A 979-0 number is an ISMN for printed music (B-02): it refutes
        // the ISBN hypothesis instead of supporting it.
        if key.starts_with("9790") {
            self.ismn_prefixes += 1;
            return;
        }
        let thirteen = text.bytes().filter(u8::is_ascii_digit).count() == 13;
        c.valid_isbns += 1;
        if thirteen {
            c.isbn13 += 1;
        }
        if self.isbns.len() < MIN_EXAMPLES {
            self.isbns.insert(key.clone());
            c.canonical_isbns_up_to_three = self.isbns.len();
        }
        if self.isbn_values.len() < DISTINCT_CAP || self.isbn_values.contains_key(&key) {
            *self.isbn_values.entry(key).or_default() |= thirteen;
        }
    }

    /// Close the column and add its weighted hypotheses.
    pub(super) fn finish(self) -> Column {
        let mut c = self.column;
        let mut features = Vec::new();
        let mut add = |name, count: usize, weight| {
            if count > 0 {
                features.push(Contribution {
                    name,
                    count: u64::try_from(count).unwrap_or(u64::MAX),
                    weight,
                });
            }
        };
        let named = c.header_target.as_deref() == Some(Scheme::Isbn.target());
        add(
            ISBN_HEADING.name,
            usize::from(named),
            Some(ISBN_HEADING.weight),
        );
        let thirteen = self.isbn_values.values().filter(|t| **t).count();
        add(ISBN13.name, thirteen, Some(ISBN13.weight));
        add(
            ISBN10.name,
            self.isbn_values.len() - thirteen,
            Some(ISBN10.weight),
        );
        add(
            ISBN_INVALID.name,
            self.invalid_isbns.len(),
            Some(ISBN_INVALID.weight),
        );
        add(
            ISMN_PREFIX,
            usize::try_from(self.ismn_prefixes).unwrap_or(usize::MAX),
            None,
        );
        if !features.is_empty() {
            c.hypotheses
                .push(Hypothesis::new(Scheme::Isbn.target(), features));
        }
        c
    }
}

/// Ten or thirteen digits (a final X allowed), with optional hyphens or
/// spaces: a spelling that claims to be an ISBN.
fn isbn_shaped(text: &str) -> bool {
    let core: Vec<u8> = text.bytes().filter(|b| !matches!(b, b'-' | b' ')).collect();
    let Some((last, body)) = core.split_last() else {
        return false;
    };
    matches!(core.len(), 10 | 13)
        && body.iter().all(u8::is_ascii_digit)
        && (last.is_ascii_digit() || (core.len() == 10 && matches!(last, b'X' | b'x')))
}

impl Column {
    fn matches(&self, scheme: Scheme) -> u64 {
        match scheme {
            Scheme::Isbn => self.valid_isbns,
            Scheme::Issn => self.valid_issns,
            Scheme::Doi => self.doi_patterns,
        }
    }

    pub(super) fn propose(&mut self) {
        self.candidates.extend(self.header_target.clone());
        for scheme in Scheme::ALL {
            // A chance checksum match in an ordinary numeric column must
            // not compete with another column carrying serial numbers.
            if matches!(scheme, Scheme::Issn)
                && self.hyphenated_issns == 0
                && (self.valid_issns != self.filled
                    || self.canonical_issns_up_to_three < MIN_EXAMPLES)
            {
                continue;
            }
            if self.matches(scheme) > 0 && self.header_target.as_deref() != Some(scheme.target()) {
                self.candidates.push(scheme.target().to_owned());
            }
        }
    }

    fn corroborated(&self, scheme: Scheme) -> bool {
        if matches!(scheme, Scheme::Isbn) {
            return self
                .hypotheses
                .iter()
                .any(|h| h.target == scheme.target() && h.passes_threshold);
        }
        if self.header_target.as_deref() == Some(scheme.target()) {
            return true;
        }
        match scheme {
            Scheme::Isbn => false,
            Scheme::Issn => {
                self.hyphenated_issns == self.filled
                    && self.canonical_issns_up_to_three == MIN_EXAMPLES
            }
            Scheme::Doi => self.canonical_dois_up_to_three == MIN_EXAMPLES,
        }
    }

    pub(super) fn assess(&self, rows: u64) -> Assessment {
        if self.candidates.is_empty() {
            Assessment::Unmapped
        } else if self.filled > 0
            && self
                .header_target
                .as_deref()
                .and_then(Scheme::named)
                .is_some_and(|s| self.matches(s) == 0)
        {
            Assessment::Incompatible
        } else if self.embedded.is_empty()
            && !self.competing
            && self.filled > 0
            && self.filled * 2 >= rows
            && let [target] = self.candidates.as_slice()
            && let Some(scheme) = Scheme::named(target)
            && self.matches(scheme) == self.filled
            && self.corroborated(scheme)
        {
            Assessment::Likely
        } else {
            Assessment::Ambiguous
        }
    }
}
