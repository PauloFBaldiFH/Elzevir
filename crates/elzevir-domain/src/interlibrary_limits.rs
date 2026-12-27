// SPDX-License-Identifier: GPL-3.0-or-later
//! Who may ask for books of other libraries, and how many
//! (docs/specs/circulation/interlibrary-loan.md, items 48 and 51).

use elzevir_data::RuleKind;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::catalog::BranchId;
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::patron::PatronCategoryId;

/// Why a patron does not ask on their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AskBar {
    /// The rules of their category say so.
    Category,
    /// The enrolment ended on this day, and the library closes this to who is not enrolled.
    Expired(Date),
}

/// Whose requests a limit counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LimitOf {
    /// Those of the patron, by a rule of the category.
    Patron,
    /// Those of every patron at the branch where the book is picked up.
    Branch,
}

/// Which requests a limit counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LimitSpan {
    /// The open ones, but for those that wait because they were over a limit.
    Open,
    /// Those of the calendar year, but for the refused and the given up.
    Year,
}

/// A limit there is no room under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitReached {
    /// Whose requests it counts.
    pub of: LimitOf,
    /// Which ones.
    pub span: LimitSpan,
    /// How many the library allows.
    pub limit: u32,
}

/// How many requests there are, before the new one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counted {
    /// Of the patron: open, and of the year.
    pub patron: [u32; 2],
    /// Of the branch: open, and of the year.
    pub branch: [u32; 2],
}

/// The rule for each limit, in the order they are asked.
const LIMITS: [(RuleKind, LimitOf, LimitSpan); 4] = [
    (
        RuleKind::InterlibraryPatronOpen,
        LimitOf::Patron,
        LimitSpan::Open,
    ),
    (
        RuleKind::InterlibraryPatronYear,
        LimitOf::Patron,
        LimitSpan::Year,
    ),
    (
        RuleKind::InterlibraryBranchOpen,
        LimitOf::Branch,
        LimitSpan::Open,
    ),
    (
        RuleKind::InterlibraryBranchYear,
        LimitOf::Branch,
        LimitSpan::Year,
    ),
];

/// The rules this module reads.
pub const KINDS: [RuleKind; 5] = [
    RuleKind::InterlibraryRequests,
    LIMITS[0].0,
    LIMITS[1].0,
    LIMITS[2].0,
    LIMITS[3].0,
];

/// Whether the patrons of `category` ask on their own: they do unless a rule says 0.
///
/// Koha: `Koha::ILL::Request::can_patron_place_ill_in_opac` (`categories.can_place_ill_in_opac`).
#[must_use]
pub fn category_asks(rules: &[CirculationRule], category: PatronCategoryId) -> bool {
    let scope = RuleScopeKey {
        category: Some(category),
        ..RuleScopeKey::default()
    };
    effective_rule(rules, RuleKind::InterlibraryRequests, &scope)
        .is_none_or(|rule| rule.value.trim() != "0")
}

/// The first limit a new request of a patron of `category`, picked up at `branch`, has no
/// room under. No rule, an empty one, or one that is no number is no limit.
///
/// Koha: `Koha::ILL::Request::check_limits`.
#[must_use]
pub fn limit_reached(
    rules: &[CirculationRule],
    (category, branch): (PatronCategoryId, BranchId),
    counted: Counted,
) -> Option<LimitReached> {
    let scope = RuleScopeKey {
        category: Some(category),
        branch: Some(branch),
        ..RuleScopeKey::default()
    };
    LIMITS.into_iter().find_map(|(kind, of, span)| {
        let limit: u32 = effective_rule(rules, kind, &scope)?
            .value
            .trim()
            .parse()
            .ok()?;
        let [open, year] = match of {
            LimitOf::Patron => counted.patron,
            LimitOf::Branch => counted.branch,
        };
        let count = match span {
            LimitSpan::Open => open,
            LimitSpan::Year => year,
        };
        (limit <= count).then_some(LimitReached { of, span, limit })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHO: (PatronCategoryId, BranchId) = (PatronCategoryId(2), BranchId(1));

    fn rule(kind: RuleKind, category: Option<i64>, value: &str) -> CirculationRule {
        CirculationRule {
            kind,
            scope: RuleScopeKey {
                category: category.map(PatronCategoryId),
                ..RuleScopeKey::default()
            },
            value: value.to_owned(),
        }
    }

    #[test]
    fn a_category_asks_unless_a_rule_says_no() {
        let kind = RuleKind::InterlibraryRequests;
        assert!(category_asks(&[], WHO.0));
        let rules = [rule(kind, None, "0"), rule(kind, Some(2), "1")];
        assert!(category_asks(&rules, WHO.0));
        assert!(!category_asks(&rules, PatronCategoryId(3)));
    }

    #[test]
    fn the_first_limit_with_no_room_is_the_answer() {
        let counted = Counted {
            patron: [1, 4],
            branch: [9, 30],
        };
        let reached = |rules: &[CirculationRule]| limit_reached(rules, WHO, counted);
        assert_eq!(reached(&[]), None);
        assert_eq!(
            reached(&[rule(RuleKind::InterlibraryPatronOpen, None, "2")]),
            None
        );
        let rules = [
            rule(RuleKind::InterlibraryBranchYear, None, "30"),
            rule(RuleKind::InterlibraryPatronYear, Some(2), "4"),
        ];
        assert_eq!(
            reached(&rules),
            Some(LimitReached {
                of: LimitOf::Patron,
                span: LimitSpan::Year,
                limit: 4
            })
        );
        // An empty rule of the category hides the limit of every category.
        let hidden = [
            rule(RuleKind::InterlibraryPatronOpen, None, "0"),
            rule(RuleKind::InterlibraryPatronOpen, Some(2), ""),
        ];
        assert_eq!(reached(&hidden), None);
        assert_eq!(
            limit_reached(
                &hidden,
                (PatronCategoryId(3), BranchId(1)),
                Counted::default()
            )
            .map(|reached| reached.limit),
            Some(0)
        );
    }
}
