// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation rule a new library starts with, so that its first loan works before
//! anyone opens the rules screen (docs/specs/circulation/rules.md, items 20 to 24).
//!
//! These are values the installation writes once, as rules the staff see and change. They
//! are not defaults of the engine: a loan no rule covers still has the limit of 0.

use elzevir_data::RuleKind;

/// What a new library lends, for any branch, patron category and circulation policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartingRules {
    /// Items a patron may have on loan at once.
    pub loans: u8,
    /// Days of a loan, and of each renewal.
    pub days: u8,
    /// Times a loan may be renewed.
    pub renewals: u8,
    /// Holds a patron may have at once.
    pub holds: u8,
}

impl StartingRules {
    /// A public or university library, and one whose kind was not given.
    pub const GENERAL: Self = Self {
        loans: 5,
        days: 14,
        renewals: 3,
        holds: 5,
    };

    /// A school library.
    pub const SCHOOL: Self = Self {
        loans: 3,
        days: 14,
        renewals: 3,
        holds: 3,
    };

    /// The rules to store, all of them at the scope "any".
    #[must_use]
    pub fn values(&self) -> [(RuleKind, String); 8] {
        [
            (RuleKind::Maxissueqty, self.loans.to_string()),
            (RuleKind::Issuelength, self.days.to_string()),
            (RuleKind::Lengthunit, "days".to_owned()),
            (RuleKind::Renewalsallowed, self.renewals.to_string()),
            (RuleKind::Renewalperiod, self.days.to_string()),
            (RuleKind::Reservesallowed, self.holds.to_string()),
            (RuleKind::HoldsPerRecord, "1".to_owned()),
            // Items on the shelf may be held, as Koha's onboarding offers.
            (RuleKind::Onshelfholds, "1".to_owned()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circulation_rules::{RuleEffect, RuleScopeKey, checked_value, rule_effect};

    #[test]
    fn every_starting_value_is_one_the_rules_screen_takes_and_applies() {
        for rules in [StartingRules::GENERAL, StartingRules::SCHOOL] {
            for (kind, value) in rules.values() {
                assert_eq!(
                    checked_value(kind, &RuleScopeKey::default(), Some(&value)),
                    Ok(Some(value.clone())),
                    "{kind:?}"
                );
                assert_eq!(rule_effect(kind), RuleEffect::Decides, "{kind:?}");
            }
        }
    }
}
