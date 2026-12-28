// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation rule a new library starts with, so that its first loan works before
//! anyone opens the rules screen (docs/specs/circulation/rules.md, items 20 to 24).
//!
//! These are values the installation writes once, as rules the staff see and change. They
//! are not defaults of the engine: a loan no rule covers still has the limit of 0. The
//! values are data, in `data/elzevir/library-profiles.json`.

use elzevir_data::RuleKind;
use elzevir_data::library_profile::{LibraryProfile, STARTING_RULES};

/// What a new library lends, for any branch, patron category and circulation policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartingRules(&'static [(RuleKind, &'static str)]);

impl StartingRules {
    /// The rules of a library that starts from `profile`, or whose kind was not given.
    #[must_use]
    pub const fn of(profile: Option<LibraryProfile>) -> Self {
        Self(match profile {
            Some(profile) => profile.info().rules,
            None => STARTING_RULES,
        })
    }

    /// The rules to store, all of them at the scope "any".
    #[must_use]
    pub const fn values(self) -> &'static [(RuleKind, &'static str)] {
        self.0
    }

    /// The number the rule of `kind` says; 0 when no rule of that kind is written, which is
    /// what its absence means to a loan.
    #[must_use]
    pub fn number(self, kind: RuleKind) -> u32 {
        self.0
            .iter()
            .find(|(written, _)| *written == kind)
            .and_then(|(_, value)| value.parse().ok())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circulation_rules::{RuleEffect, RuleScopeKey, checked_staff_value, rule_effect};

    fn every() -> impl Iterator<Item = (Option<LibraryProfile>, StartingRules)> {
        std::iter::once(None)
            .chain(LibraryProfile::ALL.into_iter().map(Some))
            .map(|profile| (profile, StartingRules::of(profile)))
    }

    #[test]
    fn every_starting_value_is_one_the_rules_screen_takes_and_applies() {
        for (profile, rules) in every() {
            for (kind, value) in rules.values() {
                assert_eq!(
                    checked_staff_value(*kind, &RuleScopeKey::default(), Some(value)),
                    Ok(Some((*value).to_owned())),
                    "{profile:?} {kind:?}"
                );
                assert_eq!(rule_effect(*kind), RuleEffect::Decides, "{kind:?}");
            }
        }
    }

    /// The first loan of any new library works: it has a limit and a due date
    /// (rules.md, item 20).
    #[test]
    fn every_profile_lends_for_some_days() {
        for (profile, rules) in every() {
            for kind in [
                RuleKind::Maxissueqty,
                RuleKind::Issuelength,
                RuleKind::Reservesallowed,
            ] {
                assert!(rules.number(kind) > 0, "{profile:?} {kind:?}");
            }
        }
    }

    #[test]
    fn a_school_lends_fewer_at_once() {
        let school = StartingRules::of(Some(LibraryProfile::School));
        assert_eq!(school.number(RuleKind::Maxissueqty), 3);
        assert_eq!(school.number(RuleKind::Issuelength), 14);
        assert_eq!(StartingRules::of(None).number(RuleKind::Maxissueqty), 5);
    }
}
