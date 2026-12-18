// SPDX-License-Identifier: GPL-3.0-or-later
//! Versioned identifier detector definition (ADR 0013).
//!
//! Weights are log2(m / u) in centibits (hundredths of a bit), rounded, so
//! every platform computes the same score. Changing any value here changes
//! [`DEFINITION`]; the unit test keeps each weight equal to its m and u.
use serde::Serialize;

/// Name and revision of the rules below and of the personal-data rules for
/// `preserve` columns (`personal.rs`), reported with every inventory.
pub const DEFINITION: &str = "identifiers-8";

/// log2(λ / (1 − λ)) for λ = 0.05, the share of identifier columns expected
/// among all columns.
pub(super) const PRIOR: i32 = -425;

/// Minimum score for a likely proposal, about 99.9 percent before vetoes.
pub(super) const THRESHOLD: i32 = 1000;

/// Distinct values that carry weight. More add coverage only.
pub(super) const DISTINCT_CAP: usize = 16;

/// A probability as numerator and denominator, so the definition needs no
/// floating point.
pub(super) type Ratio = (u32, u32);

/// One named observation with its probabilities.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "m and u document each weight; the unit test checks them"
    )
)]
pub(super) struct Feature {
    /// Stable name in the evidence output.
    pub name: &'static str,
    /// Chance of seeing it when the column holds the scheme.
    pub m: Ratio,
    /// Chance of seeing it when the column does not.
    pub u: Ratio,
    /// log2(m / u) in centibits.
    pub weight: i32,
}

/// A heading that names the destination, for every scheme.
pub(super) const HEADING: Feature = Feature {
    name: "heading",
    m: (9, 10),
    u: (1, 50),
    weight: 549,
};

/// A distinct value with a valid 978 or 979 13-digit check digit. u is the
/// chance that another identifier column, such as a barcode column, holds
/// one; it is far above the chance for random digits on purpose.
pub(super) const ISBN13: Feature = Feature {
    name: "isbn13_check_digit",
    m: (99, 100),
    u: (1, 100),
    weight: 663,
};

/// A distinct value with a valid ISBN-10 check digit (modulus 11).
pub(super) const ISBN10: Feature = Feature {
    name: "isbn10_check_digit",
    m: (99, 100),
    u: (1, 11),
    weight: 344,
};

/// A distinct value shaped like the scheme whose check digit fails.
pub(super) const INVALID_CHECK_DIGIT: Feature = Feature {
    name: "invalid_check_digit",
    m: (1, 100),
    u: (10, 11),
    weight: -651,
};

/// A 979-0 value is a printed music number (ISMN), never an ISBN, so u is
/// zero for ISBN and the feature refutes it.
pub(super) const ISMN_PREFIX: &str = "ismn_prefix";

/// A distinct valid ISMN in its 13-digit form (979-0). u matches ISBN-13:
/// another identifier column, such as a barcode column, may hold one.
pub(super) const ISMN13: Feature = Feature {
    name: "ismn13_check_digit",
    m: (99, 100),
    u: (1, 100),
    weight: 663,
};

/// A distinct valid ISMN in the form used before 2008, `M` and nine
/// digits. Its check digit is modulus 10, so u is one in ten.
pub(super) const ISMN10: Feature = Feature {
    name: "ismn10_check_digit",
    m: (99, 100),
    u: (1, 10),
    weight: 331,
};

/// A distinct valid EAN-13 outside the ISBN and ISMN ranges. Only the
/// check digit constrains it, and a local 13-digit code passes one time in
/// ten, so u is five times the ISBN-13 one.
pub(super) const EAN13: Feature = Feature {
    name: "ean13_check_digit",
    m: (99, 100),
    u: (1, 20),
    weight: 431,
};

/// A distinct OCLC number written after the `(OCoLC)` prefix. Many sources
/// drop the prefix, so m is one half; no other scheme writes it, so u is
/// small.
pub(super) const OCLC_PREFIXED: Feature = Feature {
    name: "oclc_prefixed",
    m: (1, 2),
    u: (1, 1000),
    weight: 897,
};

/// A distinct LCCN first written with a two-digit year, a hyphen and three
/// to six digits. An LCCN has no check digit, and local numbers such as
/// accession numbers may carry a year and a hyphen too, so u is high.
pub(super) const LCCN_HYPHENATED: Feature = Feature {
    name: "lccn_hyphenated",
    m: (1, 2),
    u: (1, 10),
    weight: 232,
};

/// A distinct valid ISSN written with its hyphen or space after digit four.
/// u is high on purpose: year ranges such as 1998-2005 pass one time in
/// eleven.
pub(super) const ISSN_HYPHENATED: Feature = Feature {
    name: "issn_check_digit_hyphenated",
    m: (4, 5),
    u: (1, 50),
    weight: 532,
};

/// A distinct valid ISSN written as eight characters. Any eight-digit code
/// passes the check digit one time in eleven.
pub(super) const ISSN_COMPACT: Feature = Feature {
    name: "issn_check_digit_compact",
    m: (1, 2),
    u: (1, 11),
    weight: 246,
};

/// The all-zero ISSN is a placeholder, never a serial number, so it refutes
/// ISSN.
pub(super) const ISSN_PLACEHOLDER: &str = "issn_placeholder";

/// A distinct bare DOI name in the conservative syntax of the spec. It makes
/// no claim about registration.
pub(super) const DOI_SYNTAX: Feature = Feature {
    name: "doi_syntax",
    m: (99, 100),
    u: (1, 100),
    weight: 663,
};

/// How a column's evidence for one destination adds up.
#[derive(Clone, Serialize)]
pub struct Hypothesis {
    /// Proposed native destination.
    pub target: &'static str,
    /// Prior plus every contribution, in centibits.
    pub score: i32,
    /// Starting point of the score.
    pub prior: i32,
    /// Score needed for a likely proposal.
    pub threshold: i32,
    /// Contributions in a fixed order, omitted when none was seen.
    pub features: Vec<Contribution>,
    /// A refuting feature was seen in at least one cell.
    pub refuted: bool,
    /// The score reaches the threshold and nothing refutes it. The column
    /// vetoes still decide the assessment.
    pub passes_threshold: bool,
}

/// One feature's part of a score.
#[derive(Clone, Serialize)]
pub struct Contribution {
    /// Feature name.
    pub name: &'static str,
    /// Distinct values, cells for a refutation, or one for a heading.
    pub count: u64,
    /// Weight of one occurrence in centibits; absent for a refutation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<i32>,
}

impl Hypothesis {
    /// Sum the contributions over the prior.
    pub(super) fn new(target: &'static str, features: Vec<Contribution>) -> Self {
        let refuted = features.iter().any(|f| f.weight.is_none());
        let score = features.iter().fold(PRIOR, |sum, f| {
            let count = i32::try_from(f.count).unwrap_or(i32::MAX);
            sum.saturating_add(f.weight.unwrap_or(0).saturating_mul(count))
        });
        Self {
            target,
            score,
            prior: PRIOR,
            threshold: THRESHOLD,
            features,
            refuted,
            passes_threshold: !refuted && score >= THRESHOLD,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[expect(
        clippy::float_arithmetic,
        clippy::cast_possible_truncation,
        reason = "the test recomputes each weight once; a weight is a few thousand centibits"
    )]
    fn centibits((mn, md): Ratio, (un, ud): Ratio) -> i32 {
        let ratio = f64::from(mn) * f64::from(ud) / (f64::from(md) * f64::from(un));
        (100.0 * ratio.log2()).round() as i32
    }

    #[test]
    fn weights_match_their_probabilities() {
        for f in [
            HEADING,
            ISBN13,
            ISBN10,
            INVALID_CHECK_DIGIT,
            ISMN13,
            ISMN10,
            LCCN_HYPHENATED,
            EAN13,
            OCLC_PREFIXED,
            ISSN_HYPHENATED,
            ISSN_COMPACT,
            DOI_SYNTAX,
        ] {
            assert_eq!(f.weight, centibits(f.m, f.u), "{}", f.name);
        }
        assert_eq!(PRIOR, centibits((1, 20), (19, 20)));
    }

    #[test]
    fn a_heading_and_one_check_digit_stay_below_the_threshold() {
        let one = |name, weight| Contribution {
            name,
            count: 1,
            weight: Some(weight),
        };
        let h = Hypothesis::new(
            "Instance.catalog.isbn",
            vec![one("heading", HEADING.weight), one("x", ISBN13.weight)],
        );
        assert_eq!(h.score, 787);
        assert!(!h.passes_threshold);
        let refuting = Contribution {
            name: ISMN_PREFIX,
            count: 1,
            weight: None,
        };
        let h = Hypothesis::new("x", vec![one("x", 5000), refuting]);
        assert!(h.refuted && !h.passes_threshold);
    }
}
