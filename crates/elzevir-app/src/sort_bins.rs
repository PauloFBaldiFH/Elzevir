// SPDX-License-Identifier: GPL-3.0-or-later
//! The bins of a sorter, and the ordered rules that say which one a returned Item falls in
//! (docs/specs/circulation/sip2.md, items 49 to 52).

use elzevir_domain::catalog::BranchId;
pub use elzevir_domain::sort_bin::{
    ClassEnd, ClassNumber, MAX_BIN_NAME, SortTests, SortedItem, Test, bin_of,
};
use serde::{Deserialize, Serialize};

use crate::sip_terminals::{TerminalId, TerminalRefusal};

/// The most rules a library keeps.
pub const MAX_SORT_RULES: usize = 500;

/// A rule of a sorter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SortRuleId(pub i64);

/// The terminals a rule is for. A terminal that has rules of its own uses only them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SortScope {
    /// Every terminal of the branch that has none of its own (Koha: `SIP2SortBinMapping`).
    Branch(BranchId),
    /// One terminal (Koha: `sip_account_sort_bin_mappings`).
    Terminal(TerminalId),
}

/// What the library says in a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortRule {
    /// Whose it is.
    pub scope: SortScope,
    /// The bin, as the sorter knows it.
    pub bin: String,
    /// The Items that fall in it.
    pub tests: SortTests,
}

/// A rule as the database holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptSortRule {
    /// The rule.
    pub id: SortRuleId,
    /// Its version.
    pub row_version: i64,
    /// What it says.
    pub rule: SortRule,
}

/// A change of the rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortRuleCommand {
    /// Adds one, after the others.
    Add(SortRule),
    /// Says one another way, in its place.
    Change {
        /// The rule.
        id: SortRuleId,
        /// The version the change was made over.
        row_version: i64,
        /// What it becomes.
        rule: SortRule,
    },
    /// Puts one before the one it comes after; the first stays.
    Raise {
        /// The rule.
        id: SortRuleId,
        /// The version the page showed.
        row_version: i64,
        /// Its bin, for the History.
        bin: String,
    },
    /// Takes one away.
    Remove {
        /// The rule.
        id: SortRuleId,
        /// The version the page showed.
        row_version: i64,
        /// Its bin, for the History.
        bin: String,
    },
}

impl SortRuleCommand {
    /// The command's name in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "sip_terminals.add_bin",
            Self::Change { .. } => "sip_terminals.change_bin",
            Self::Raise { .. } => "sip_terminals.raise_bin",
            Self::Remove { .. } => "sip_terminals.remove_bin",
        }
    }

    /// The bin it is about.
    #[must_use]
    pub fn bin(&self) -> &str {
        match self {
            Self::Add(rule) | Self::Change { rule, .. } => &rule.bin,
            Self::Raise { bin, .. } | Self::Remove { bin, .. } => bin,
        }
    }
}

/// Why a rule cannot be kept as it was said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SortRuleRefusal {
    /// The name of the bin is empty, too long, or has a character SIP2 cannot carry.
    #[error("the bin must have 1 to {MAX_BIN_NAME} characters and no |")]
    Bin,
    /// It says nothing of the Items.
    #[error("the rule says nothing of the items")]
    SaysNothing,
    /// No class number is in its range.
    #[error("no class number is in the range")]
    EmptyRange,
    /// Something it names is gone.
    #[error("something the rule names is gone")]
    NamesGone,
    /// The library keeps as many as it may.
    #[error("there are {MAX_SORT_RULES} rules already")]
    TooMany,
}

impl SortRule {
    /// The rule as it is kept, with its bin trimmed.
    ///
    /// # Errors
    ///
    /// The bin or what is said of the Items cannot be kept.
    pub fn checked(&self) -> Result<Self, TerminalRefusal> {
        let bin = self.bin.trim();
        let length = bin.chars().count();
        let carried = |character: char| character != '|' && !character.is_control();
        let refusal = if length == 0 || length > MAX_BIN_NAME || !bin.chars().all(carried) {
            SortRuleRefusal::Bin
        } else if self.tests.is_empty() {
            SortRuleRefusal::SaysNothing
        } else if self.tests.has_empty_range() {
            SortRuleRefusal::EmptyRange
        } else {
            return Ok(Self {
                bin: bin.to_owned(),
                ..self.clone()
            });
        };
        Err(TerminalRefusal::SortRule(refusal))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_has_a_bin_and_says_something_of_the_items() {
        let home = Some(Test {
            is: true,
            value: BranchId(2),
        });
        let rule = |bin: &str, tests| SortRule {
            scope: SortScope::Branch(BranchId(1)),
            bin: bin.to_owned(),
            tests,
        };
        let some = || SortTests {
            home,
            ..SortTests::default()
        };
        assert_eq!(rule(" 1 ", some()).checked().unwrap().bin, "1");
        for bin in ["", " ", "1|2", "a\rb", &"9".repeat(MAX_BIN_NAME + 1)] {
            assert_eq!(
                rule(bin, some()).checked(),
                Err(TerminalRefusal::SortRule(SortRuleRefusal::Bin))
            );
        }
        assert_eq!(
            rule("1", SortTests::default()).checked(),
            Err(TerminalRefusal::SortRule(SortRuleRefusal::SaysNothing))
        );
        let end = |number: &str| {
            Some(ClassEnd {
                number: ClassNumber::parse(number).unwrap(),
                included: false,
            })
        };
        let backwards = SortTests {
            from: end("400"),
            to: end("300"),
            ..some()
        };
        assert_eq!(
            rule("1", backwards).checked(),
            Err(TerminalRefusal::SortRule(SortRuleRefusal::EmptyRange))
        );
    }
}
