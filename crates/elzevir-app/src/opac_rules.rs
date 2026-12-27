// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules that hide copies from the public (docs/specs/catalog/opac-visibility.md,
//! items 8 to 17). The database decides which Items and Instances they hide; this module
//! says what a rule is and how the set is changed.

use std::collections::BTreeMap;

use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use serde::{Deserialize, Serialize};

use crate::search::SearchScope;
use crate::staff::StaffId;

/// Most rules a library keeps (item 16).
pub const MAX_RULES: usize = 500;

/// A status of an Item that a rule reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    /// Lost.
    Lost,
    /// Damaged.
    Damaged,
    /// Withdrawn.
    Withdrawn,
    /// Not for loan.
    NotForLoan,
    /// Restricted.
    Restricted,
}

impl RuleStatus {
    /// Every status, in the order the page lists them.
    pub const ALL: [Self; 5] = [
        Self::Lost,
        Self::Damaged,
        Self::Withdrawn,
        Self::NotForLoan,
        Self::Restricted,
    ];

    /// The code of a rule about the status.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Lost => "lost",
            Self::Damaged => "damaged",
            Self::Withdrawn => "withdrawn",
            Self::NotForLoan => "not_for_loan",
            Self::Restricted => "restricted",
        }
    }
}

/// One rule: the Items it hides from the public (item 8).
///
/// Koha: one field and one value of `OpacHiddenItems`, and `hidelostitems`
/// (`Koha::Item::hidden_in_opac`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemRule {
    /// Items with this status number, or with any number but 0 when `number` is `None`.
    Status {
        /// The status.
        status: RuleStatus,
        /// The number the library gave the status, never 0.
        number: Option<i64>,
    },
    /// Items of this home branch.
    HomeBranch(BranchId),
    /// Items now at this branch.
    HoldingBranch(BranchId),
    /// Items of this shelving place.
    Sublocation(SublocationId),
    /// Items of this collection.
    Collection(CollectionId),
    /// Items of this circulation policy.
    Policy(PolicyId),
}

impl ItemRule {
    /// The rule as stored and posted: what it reads, and the status number or the row of
    /// the registry; `None` is any status number but 0.
    #[must_use]
    pub const fn parts(self) -> (&'static str, Option<i64>) {
        match self {
            Self::Status { status, number } => (status.code(), number),
            Self::HomeBranch(id) => ("home_branch", Some(id.0)),
            Self::HoldingBranch(id) => ("holding_branch", Some(id.0)),
            Self::Sublocation(id) => ("sublocation", Some(id.0)),
            Self::Collection(id) => ("collection", Some(id.0)),
            Self::Policy(id) => ("policy", Some(id.0)),
        }
    }

    /// The rule [`Self::parts`] wrote; `None` for a criterion this build does not know, or
    /// for a registry without its row.
    #[must_use]
    pub fn from_parts(criterion: &str, value: Option<i64>) -> Option<Self> {
        if let Some(status) = RuleStatus::ALL
            .into_iter()
            .find(|status| status.code() == criterion)
        {
            return Some(Self::Status {
                status,
                number: value,
            });
        }
        let id = value?;
        match criterion {
            "home_branch" => Some(Self::HomeBranch(BranchId(id))),
            "holding_branch" => Some(Self::HoldingBranch(BranchId(id))),
            "sublocation" => Some(Self::Sublocation(SublocationId(id))),
            "collection" => Some(Self::Collection(CollectionId(id))),
            "policy" => Some(Self::Policy(PolicyId(id))),
            _ => None,
        }
    }
}

/// Who looks at the OPAC (item 26).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpacSight {
    /// Anyone: the rules hold.
    #[default]
    Public,
    /// A signed-in patron of a category the library lets see what the rules hide. A
    /// record hidden by its own flag stays hidden from them too.
    Exempt,
    /// A reader at a computer where the library shows the records hidden by their own flag
    /// (item 31): the rules about Items hold.
    Inside,
    /// Both: an exempt patron at one of those computers.
    InsideExempt,
}

impl OpacSight {
    /// The search of who looks.
    #[must_use]
    pub const fn scope(self) -> SearchScope {
        match self {
            Self::Public => SearchScope::Public,
            Self::Exempt => SearchScope::Exempt,
            Self::Inside => SearchScope::Inside,
            Self::InsideExempt => SearchScope::InsideExempt,
        }
    }

    /// The same reader at a computer that shows the records hidden by their flag, or not.
    #[must_use]
    pub const fn at(self, inside: bool) -> Self {
        match (self, inside) {
            (Self::Public | Self::Inside, true) => Self::Inside,
            (Self::Exempt | Self::InsideExempt, true) => Self::InsideExempt,
            (Self::Public | Self::Inside, false) => Self::Public,
            (Self::Exempt | Self::InsideExempt, false) => Self::Exempt,
        }
    }

    /// Whether the rules about Items do not hold for them.
    #[must_use]
    pub const fn is_exempt(self) -> bool {
        matches!(self, Self::Exempt | Self::InsideExempt)
    }

    /// Whether they see the records hidden by their own flag.
    #[must_use]
    pub const fn is_inside(self) -> bool {
        matches!(self, Self::Inside | Self::InsideExempt)
    }

    /// Whether they see an Item, `hidden` by a rule or not.
    #[must_use]
    pub const fn sees_item(self, hidden: bool) -> bool {
        !hidden || self.is_exempt()
    }

    /// Whether they see an Instance that `hiding` keeps out of the public catalogue.
    #[must_use]
    pub const fn sees_instance(self, hiding: Option<Hiding>) -> bool {
        match hiding {
            None => true,
            Some(Hiding::Rule) => self.is_exempt(),
            Some(Hiding::Flag) => self.is_inside(),
        }
    }
}

/// What keeps an Instance out of the public catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hiding {
    /// Its own flag, whatever the rules say.
    Flag,
    /// The rules, which hide every Item it has.
    Rule,
}

impl Hiding {
    /// From its own flag and from the database's word on whether it is `hidden` at all.
    #[must_use]
    pub const fn of(flagged: bool, hidden: bool) -> Option<Self> {
        match (flagged, hidden) {
            (true, _) => Some(Self::Flag),
            (false, true) => Some(Self::Rule),
            (false, false) => None,
        }
    }
}

/// What a set of rules hides from the public (item 18), besides the records hidden by
/// their own flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HiddenCount {
    /// Items hidden.
    pub copies: u64,
    /// Instances that leave the OPAC with their Items.
    pub records: u64,
}

/// The rules in force.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpacRules {
    /// The rules, in a stable order; an Item is hidden when any of them matches it.
    pub rules: Vec<ItemRule>,
    /// Whether a record whose Items are all hidden is hidden too, as chosen; `None` until
    /// the library chooses (item 10).
    pub hide_emptied_records: Option<bool>,
    /// The patron categories that see what the rules hide (item 26), in order.
    pub exempt_categories: Vec<PatronCategoryId>,
    /// The version, for an edit.
    pub row_version: i64,
}

impl OpacRules {
    /// Whether a record left without copies leaves the OPAC: the choice, else yes.
    ///
    /// Koha: `OpacHiddenItemsHidesRecord`, on by default.
    #[must_use]
    pub fn hides_emptied_records(&self) -> bool {
        self.hide_emptied_records.unwrap_or(true)
    }
}

/// A change to the rules (item 16).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpacRulesCommand {
    /// Replaces the whole set; a rule given twice is kept once.
    Save {
        /// The rules.
        rules: Vec<ItemRule>,
        /// Whether a record left without copies is hidden; `None` leaves the default.
        hide_emptied_records: Option<bool>,
        /// The patron categories that see what the rules hide.
        exempt_categories: Vec<PatronCategoryId>,
        /// The version the person read.
        row_version: i64,
    },
}

impl OpacRulesCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Save { .. } => "opac_rules.save",
        }
    }
}

/// Why a change to the rules was refused. Nothing was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OpacRulesRefusal {
    /// Someone saved the rules since they were read.
    #[error("the OPAC rules changed meanwhile")]
    Stale,
    /// More rules than the program keeps.
    #[error("{given} rules given, at most {limit} are kept")]
    TooMany {
        /// Rules given.
        given: usize,
        /// The most kept.
        limit: usize,
    },
    /// A rule names a branch, shelving place, collection or policy that does not exist.
    #[error("a rule names a registration that does not exist: {0:?}")]
    Unregistered(ItemRule),
    /// A patron category that does not exist was named.
    #[error("no patron category {}", .0.0)]
    UnknownCategory(PatronCategoryId),
    /// Status 0 is a normal Item: a rule over it would hide what has nothing wrong.
    #[error("status number 0 means no status: {0:?}")]
    NoStatus(RuleStatus),
}

/// The rules could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpacRulesError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] OpacRulesRefusal),
    /// The account may not change the rules.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("OPAC rules unavailable: {0}")]
    Unavailable(String),
}

/// Port: the rules, read and changed. The store implements it.
pub trait OpacRulesStore: Send + Sync {
    /// The rules in force.
    ///
    /// # Errors
    ///
    /// [`OpacRulesError::Unavailable`] when storage fails.
    fn opac_rules(&self) -> Result<OpacRules, OpacRulesError>;

    /// What `rules` would hide now, decided as the database decides for the rules in
    /// force, without saving them.
    ///
    /// # Errors
    ///
    /// [`OpacRulesError::Unavailable`] when storage fails.
    fn hidden_by(
        &self,
        rules: &[ItemRule],
        hide_emptied_records: Option<bool>,
    ) -> Result<HiddenCount, OpacRulesError>;

    /// How many Items each rule that matches one now would hide by itself.
    ///
    /// # Errors
    ///
    /// [`OpacRulesError::Unavailable`] when storage fails.
    fn copies_by_rule(&self) -> Result<BTreeMap<ItemRule, u64>, OpacRulesError>;

    /// How the signed-in `patron` sees the OPAC, by their category now (item 26).
    ///
    /// # Errors
    ///
    /// [`OpacRulesError::Unavailable`] when storage fails.
    fn sight_of(&self, patron: PatronId) -> Result<OpacSight, OpacRulesError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    ///
    /// [`OpacRulesError`] when it is refused or storage fails.
    fn change_opac_rules(
        &self,
        actor: StaffId,
        command: OpacRulesCommand,
    ) -> Result<(), OpacRulesError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_reads_back_from_its_parts() {
        let rules = RuleStatus::ALL
            .into_iter()
            .flat_map(|status| [None, Some(2)].map(|number| ItemRule::Status { status, number }))
            .chain([
                ItemRule::HomeBranch(BranchId(1)),
                ItemRule::HoldingBranch(BranchId(2)),
                ItemRule::Sublocation(SublocationId(3)),
                ItemRule::Collection(CollectionId(4)),
                ItemRule::Policy(PolicyId(5)),
            ]);
        for rule in rules {
            let (criterion, value) = rule.parts();
            assert_eq!(ItemRule::from_parts(criterion, value), Some(rule));
        }
        assert_eq!(ItemRule::from_parts("policy", None), None);
        assert_eq!(ItemRule::from_parts("shelf", Some(1)), None);
    }
}
