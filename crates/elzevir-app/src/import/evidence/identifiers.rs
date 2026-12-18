// SPDX-License-Identifier: GPL-3.0-or-later
//! Combine whole-cell identifier evidence with heading and table evidence.
//! ISBN, ISSN, DOI, ISMN, LCCN, EAN and OCLC follow the weighted contract
//! of ADR 0013 (definition `identifiers-8`).
use super::detectors::{
    Contribution, DISTINCT_CAP, DOI_SYNTAX, EAN13, HEADING, Hypothesis, INVALID_CHECK_DIGIT,
    ISBN10, ISBN13, ISMN_PREFIX, ISMN10, ISMN13, ISSN_COMPACT, ISSN_HYPHENATED, ISSN_PLACEHOLDER,
    LCCN_HYPHENATED, OCLC_PREFIXED,
};
use super::ismn::{self, Reading};
use super::{Accumulator, Assessment, Column, Scheme};
use super::{ean, lccn, oclc};
use elzevir_domain::capture::capture_isbn;
use std::collections::BTreeMap;

const MIN_EXAMPLES: usize = 3;

impl Accumulator {
    pub(super) fn observe_identifier(&mut self, text: &str) {
        // Every cell is a candidate for every scheme, whatever its length
        // or another scheme's reading of it.
        self.observe_isbn(text);
        self.observe_issn_shape(text);
        self.observe_ismn(text);
        if let Some(lccn::Reading { key, hyphenated }) = lccn::read(text) {
            self.column.valid_lccns += 1;
            remember(&mut self.lccn_values, &key, hyphenated);
        }
        self.observe_ean(text);
        if let Some(oclc::Reading { key, prefixed }) = oclc::read(text) {
            self.column.valid_oclcs += 1;
            remember(&mut self.oclc_values, &key, prefixed);
        }
        let c = &mut self.column;
        let Some((scheme, value)) = Scheme::recognize(text) else {
            return;
        };
        let (examples, count) = match scheme {
            // ISBNs were counted above; recognition never yields ISMN,
            // LCCN, EAN or OCLC.
            Scheme::Isbn | Scheme::Ismn | Scheme::Lccn | Scheme::Ean | Scheme::Oclc => return,
            Scheme::Issn => {
                c.valid_issns += 1;
                if text.contains('-') {
                    c.hyphenated_issns += 1;
                }
                // The feature also accepts the space the spec allows.
                remember(&mut self.issn_values, &value, text.len() == 9);
                (&mut self.issns, &mut c.canonical_issns_up_to_three)
            }
            Scheme::Doi => {
                c.doi_patterns += 1;
                if self.doi_values.len() < DISTINCT_CAP {
                    self.doi_values.insert(value.clone());
                }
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
        remember(&mut self.isbn_values, &key, thirteen);
    }

    fn observe_ismn(&mut self, text: &str) {
        match ismn::read(text) {
            Some(Reading::Valid { key, thirteen }) => {
                self.column.valid_ismns += 1;
                remember(&mut self.ismn_values, &key, thirteen);
            }
            Some(Reading::Invalid(spelling)) if self.invalid_ismns.len() < DISTINCT_CAP => {
                self.invalid_ismns.insert(spelling);
            }
            _ => {}
        }
    }

    fn observe_ean(&mut self, text: &str) {
        match ean::read(text) {
            Some(ean::Reading::Valid(key)) => {
                self.column.valid_eans += 1;
                if self.ean_values.len() < DISTINCT_CAP {
                    self.ean_values.insert(key);
                }
            }
            Some(ean::Reading::Invalid(spelling)) if self.invalid_eans.len() < DISTINCT_CAP => {
                self.invalid_eans.insert(spelling);
            }
            _ => {}
        }
    }

    /// Count the ISSN spellings that `Scheme::recognize` rejects: the
    /// all-zero placeholder and failing check digits.
    fn observe_issn_shape(&mut self, text: &str) {
        let Some(compact) = issn_shaped(text) else {
            return;
        };
        if compact == "00000000" {
            self.issn_placeholders += 1;
        } else if !matches!(Scheme::recognize(text), Some((Scheme::Issn, _)))
            && self.invalid_issns.len() < DISTINCT_CAP
        {
            self.invalid_issns.insert(compact);
        }
    }

    /// Features of the schemes whose values alone never propose them: an
    /// LCCN has no check digit, an EAN-13 also fits item and retail
    /// barcodes and bare OCLC digits fit any numeric column. Their
    /// hypothesis exists only under a label that names them, or, for OCLC,
    /// a value written after `(OCoLC)`, which no other scheme writes.
    fn named_features(&self, scheme: Scheme) -> Option<Vec<Option<Contribution>>> {
        let heading = usize::from(self.column.header_target.as_deref() == Some(scheme.target()));
        let named = weighed(HEADING.name, heading, HEADING.weight);
        match scheme {
            Scheme::Lccn => (heading > 0).then(|| {
                vec![
                    named,
                    weighed(
                        LCCN_HYPHENATED.name,
                        flagged(&self.lccn_values),
                        LCCN_HYPHENATED.weight,
                    ),
                ]
            }),
            Scheme::Ean => (heading > 0).then(|| {
                vec![
                    named,
                    weighed(EAN13.name, self.ean_values.len(), EAN13.weight),
                    weighed(
                        INVALID_CHECK_DIGIT.name,
                        self.invalid_eans.len(),
                        INVALID_CHECK_DIGIT.weight,
                    ),
                ]
            }),
            Scheme::Oclc => {
                let prefixed = flagged(&self.oclc_values);
                (heading > 0 || prefixed > 0).then(|| {
                    vec![
                        named,
                        weighed(OCLC_PREFIXED.name, prefixed, OCLC_PREFIXED.weight),
                    ]
                })
            }
            Scheme::Isbn | Scheme::Issn | Scheme::Doi | Scheme::Ismn => None,
        }
    }

    /// Close the column and add its weighted hypotheses.
    pub(super) fn finish(self) -> Column {
        let named = [Scheme::Lccn, Scheme::Ean, Scheme::Oclc]
            .into_iter()
            .filter_map(|scheme| {
                self.named_features(scheme)
                    .map(|features| (scheme, features))
            })
            .collect::<Vec<_>>();
        let mut c = self.column;
        let heading =
            |scheme: Scheme| usize::from(c.header_target.as_deref() == Some(scheme.target()));
        let isbn13 = flagged(&self.isbn_values);
        let issn_hyphenated = flagged(&self.issn_values);
        let hypotheses = [
            (
                Scheme::Isbn,
                vec![
                    weighed(HEADING.name, heading(Scheme::Isbn), HEADING.weight),
                    weighed(ISBN13.name, isbn13, ISBN13.weight),
                    weighed(ISBN10.name, self.isbn_values.len() - isbn13, ISBN10.weight),
                    weighed(
                        INVALID_CHECK_DIGIT.name,
                        self.invalid_isbns.len(),
                        INVALID_CHECK_DIGIT.weight,
                    ),
                    refuting(ISMN_PREFIX, self.ismn_prefixes),
                ],
            ),
            (
                Scheme::Issn,
                vec![
                    weighed(HEADING.name, heading(Scheme::Issn), HEADING.weight),
                    weighed(
                        ISSN_HYPHENATED.name,
                        issn_hyphenated,
                        ISSN_HYPHENATED.weight,
                    ),
                    weighed(
                        ISSN_COMPACT.name,
                        self.issn_values.len() - issn_hyphenated,
                        ISSN_COMPACT.weight,
                    ),
                    weighed(
                        INVALID_CHECK_DIGIT.name,
                        self.invalid_issns.len(),
                        INVALID_CHECK_DIGIT.weight,
                    ),
                    refuting(ISSN_PLACEHOLDER, self.issn_placeholders),
                ],
            ),
            (
                Scheme::Doi,
                vec![
                    weighed(HEADING.name, heading(Scheme::Doi), HEADING.weight),
                    weighed(DOI_SYNTAX.name, self.doi_values.len(), DOI_SYNTAX.weight),
                ],
            ),
        ];
        let music_thirteen = flagged(&self.ismn_values);
        let ismn_features = vec![
            weighed(HEADING.name, heading(Scheme::Ismn), HEADING.weight),
            weighed(ISMN13.name, music_thirteen, ISMN13.weight),
            weighed(
                ISMN10.name,
                self.ismn_values.len() - music_thirteen,
                ISMN10.weight,
            ),
            weighed(
                INVALID_CHECK_DIGIT.name,
                self.invalid_ismns.len(),
                INVALID_CHECK_DIGIT.weight,
            ),
        ];
        for (scheme, features) in hypotheses
            .into_iter()
            .chain([(Scheme::Ismn, ismn_features)])
            .chain(named)
        {
            let features: Vec<Contribution> = features.into_iter().flatten().collect();
            if !features.is_empty() {
                c.hypotheses
                    .push(Hypothesis::new(scheme.target(), features));
            }
        }
        c
    }
}

/// Keep a distinct value up to the cap, noting whether any spelling of it
/// carried the flag (13 digits for ISBN, a hyphen for ISSN).
fn remember(values: &mut BTreeMap<String, bool>, key: &str, flag: bool) {
    if let Some(seen) = values.get_mut(key) {
        *seen |= flag;
    } else if values.len() < DISTINCT_CAP {
        values.insert(key.to_owned(), flag);
    }
}

fn flagged(values: &BTreeMap<String, bool>) -> usize {
    values.values().filter(|flag| **flag).count()
}

fn weighed(name: &'static str, count: usize, weight: i32) -> Option<Contribution> {
    (count > 0).then(|| Contribution {
        name,
        count: u64::try_from(count).unwrap_or(u64::MAX),
        weight: Some(weight),
    })
}

fn refuting(name: &'static str, cells: u64) -> Option<Contribution> {
    (cells > 0).then_some(Contribution {
        name,
        count: cells,
        weight: None,
    })
}

/// Eight digits (a final X allowed), with an optional hyphen or space after
/// digit four: a spelling that claims to be an ISSN. Returns the compact
/// uppercase form.
fn issn_shaped(text: &str) -> Option<String> {
    let mut compact = text.to_ascii_uppercase();
    if compact.len() == 9 && matches!(compact.as_bytes().get(4), Some(b'-' | b' ')) {
        compact.remove(4);
    }
    let (last, body) = compact.as_bytes().split_last()?;
    (compact.len() == 8
        && body.iter().all(u8::is_ascii_digit)
        && (last.is_ascii_digit() || *last == b'X'))
        .then_some(compact)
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
            Scheme::Ismn => self.valid_ismns,
            Scheme::Lccn => self.valid_lccns,
            Scheme::Ean => self.valid_eans,
            Scheme::Oclc => self.valid_oclcs,
        }
    }

    pub(super) fn propose(&mut self) {
        self.candidates.extend(self.header_target.clone());
        for scheme in Scheme::ALL {
            // A chance checksum match in an ordinary numeric column must
            // not compete with another column carrying serial numbers.
            // An LCCN has no check digit and an EAN-13 also fits item and
            // retail barcodes: only the label proposes either.
            if matches!(scheme, Scheme::Lccn | Scheme::Ean) {
                continue;
            }
            // Bare digits fit any numeric column: only a value written
            // after `(OCoLC)`, which builds the hypothesis, proposes OCLC.
            if matches!(scheme, Scheme::Oclc)
                && !self.hypotheses.iter().any(|h| h.target == scheme.target())
            {
                continue;
            }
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

    /// A likely proposal needs the scheme's hypothesis to pass its
    /// threshold; the heading alone never corroborates (ADR 0013).
    fn corroborated(&self, scheme: Scheme) -> bool {
        // Version 3 veto kept: without an ISSN heading, every value must be
        // hyphenated, because any eight-digit code passes one time in eleven.
        let issn_veto = matches!(scheme, Scheme::Issn)
            && self.header_target.as_deref() != Some(scheme.target())
            && self.hyphenated_issns != self.filled;
        !issn_veto
            && self
                .hypotheses
                .iter()
                .any(|h| h.target == scheme.target() && h.passes_threshold)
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
