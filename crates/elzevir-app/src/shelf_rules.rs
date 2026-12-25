// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of where an Item is kept once it passes the desk
//! (docs/specs/circulation/lost-items.md, item 2b).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::desk_status::DeskMoment;
pub use elzevir_domain::shelf_rule::{PlaceGiven, PlaceHad, ShelfMove, ShelfRule};
use serde::{Deserialize, Serialize};

/// Changes one rule. A rule is found by its moment, its branch and the Items it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShelfRuleChange {
    /// Writes the rule, in the place of the one for the same Items.
    Set(ShelfRule),
    /// Takes the rule out.
    Remove {
        /// When the rule applies.
        moment: DeskMoment,
        /// The branch it is for.
        branch: BranchId,
        /// The Items it is about.
        from: PlaceHad,
    },
}

impl ShelfRuleChange {
    /// The branch whose Items the rule is for.
    #[must_use]
    pub const fn branch(&self) -> BranchId {
        match self {
            Self::Set(rule) => rule.branch,
            Self::Remove { branch, .. } => *branch,
        }
    }
}

/// Why a change of a rule was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ShelfRuleRefusal {
    /// The rule leaves the Items where they are.
    #[error("the rule gives the location the items already have")]
    SamePlace,
    /// A location of the rule belongs to another branch, or to none.
    #[error("a location of the rule is not of its branch")]
    OtherBranch,
}

impl ShelfRuleRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::SamePlace => "shelf-rule-error-same",
            Self::OtherBranch => "shelf-rule-error-branch",
        }
    }
}

/// Checks that a rule moves something before it is written.
///
/// # Errors
///
/// [`ShelfRuleRefusal::SamePlace`] when it gives the location the Items are in.
pub fn checked(rule: &ShelfRule) -> Result<(), ShelfRuleRefusal> {
    let same = match (rule.from, rule.to) {
        (PlaceHad::Nowhere, PlaceGiven::Nowhere) => true,
        (PlaceHad::At(from), to) => to.place() == Some(from),
        _ => false,
    };
    if same {
        Err(ShelfRuleRefusal::SamePlace)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::SublocationId;

    use super::*;

    #[test]
    fn a_rule_moves_its_items() {
        let rule = |from, to| ShelfRule {
            moment: DeskMoment::CheckIn,
            branch: BranchId(1),
            from,
            to,
        };
        let (new, stacks) = (SublocationId(1), SublocationId(2));
        for (from, to) in [
            (PlaceHad::At(new), PlaceGiven::At(stacks)),
            (PlaceHad::At(new), PlaceGiven::Own),
            (PlaceHad::Any, PlaceGiven::Own),
            (PlaceHad::Nowhere, PlaceGiven::Passing(new)),
        ] {
            assert_eq!(checked(&rule(from, to)), Ok(()));
        }
        for (from, to) in [
            (PlaceHad::At(new), PlaceGiven::At(new)),
            (PlaceHad::At(new), PlaceGiven::Passing(new)),
            (PlaceHad::Nowhere, PlaceGiven::Nowhere),
        ] {
            assert_eq!(checked(&rule(from, to)), Err(ShelfRuleRefusal::SamePlace));
        }
    }
}
