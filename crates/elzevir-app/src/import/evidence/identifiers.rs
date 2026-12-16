// SPDX-License-Identifier: GPL-3.0-or-later
//! Combine whole-cell identifier evidence with heading and table evidence.
use super::{Accumulator, Assessment, Column, Scheme};

const MIN_EXAMPLES: usize = 3;

impl Accumulator {
    pub(super) fn observe_identifier(&mut self, text: &str) {
        let c = &mut self.column;
        let Some((scheme, value)) = Scheme::recognize(text) else {
            return;
        };
        let (examples, count) = match scheme {
            Scheme::Isbn => {
                c.valid_isbns += 1;
                if text.bytes().filter(u8::is_ascii_digit).count() == 13 {
                    c.isbn13 += 1;
                }
                (&mut self.isbns, &mut c.canonical_isbns_up_to_three)
            }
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
        if self.header_target.as_deref() == Some(scheme.target()) {
            return true;
        }
        match scheme {
            Scheme::Isbn => self.isbn13 > 0 && self.canonical_isbns_up_to_three == MIN_EXAMPLES,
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
