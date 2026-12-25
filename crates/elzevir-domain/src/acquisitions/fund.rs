// SPDX-License-Identifier: GPL-3.0-or-later
//! A fund: a part of a budget's money, in a tree such as "Books > Children", and who
//! may spend it (docs/specs/acquisitions/budgets.md, items 9 to 13). Koha calls it a
//! budget (`aqbudgets`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::amount::{Amount, DecimalMark, NumberRefusal, parse_scaled};
use crate::catalog::BranchId;

/// The longest code, in characters (Koha: `budget_code varchar(30)`).
pub const MAX_CODE: usize = 30;
/// The longest name, in characters (Koha: `budget_name varchar(80)`).
pub const MAX_NAME: usize = 80;
/// The longest notes, in characters.
pub const MAX_NOTES: usize = 10_000;
/// The largest warning percentage, in hundredths: 1,000%.
pub const MAX_PERCENT: i64 = 100_000;

/// Internal identifier of a fund.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FundId(pub i64);

/// A fund's code, 1 to 30 characters, used once in its budget: the year close and the
/// switch match funds by code.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FundCode(String);

impl TryFrom<String> for FundCode {
    type Error = FundRefusal;

    fn try_from(code: String) -> Result<Self, Self::Error> {
        Self::parse(&code)
    }
}

impl From<FundCode> for String {
    fn from(code: FundCode) -> Self {
        code.0
    }
}

impl FundCode {
    /// The code staff typed, trimmed.
    ///
    /// # Errors
    /// [`FundRefusal::CodeLength`] when empty, longer than 30 characters or holding
    /// control characters.
    pub fn parse(code: &str) -> Result<Self, FundRefusal> {
        let code = code.trim();
        let length = code.chars().count();
        if !(1..=MAX_CODE).contains(&length) || code.chars().any(char::is_control) {
            return Err(FundRefusal::CodeLength { length });
        }
        Ok(Self(code.to_owned()))
    }

    /// The code as typed.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The code as compared: Koha's database columns compare without case, so `LIV` and
    /// `liv` are the same fund code.
    #[must_use]
    pub fn key(&self) -> String {
        self.0.to_lowercase()
    }
}

/// A warning threshold as a percentage, in hundredths: 90% is 9,000.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
pub struct Percent(i64);

impl TryFrom<i64> for Percent {
    type Error = NumberRefusal;

    fn try_from(hundredths: i64) -> Result<Self, Self::Error> {
        Self::from_hundredths(hundredths)
    }
}

impl From<Percent> for i64 {
    fn from(percent: Percent) -> Self {
        percent.0
    }
}

impl Percent {
    /// The share at which a fund without a warning of its own is near its limit: 90%.
    pub const NEAR_LIMIT: Self = Self(9_000);

    /// A percentage of `hundredths`, above zero and at most 1,000%.
    ///
    /// # Errors
    /// [`NumberRefusal::TooLarge`] outside that range.
    pub const fn from_hundredths(hundredths: i64) -> Result<Self, NumberRefusal> {
        if hundredths > 0 && hundredths <= MAX_PERCENT {
            Ok(Self(hundredths))
        } else {
            Err(NumberRefusal::TooLarge)
        }
    }

    /// A percentage typed by staff with at most 2 decimal places; zero or empty means
    /// none, as Koha's default of 0.
    ///
    /// # Errors
    /// As [`parse_scaled`].
    pub fn parse(text: &str, mark: DecimalMark) -> Result<Option<Self>, NumberRefusal> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        match parse_scaled(text, 2, mark, MAX_PERCENT)? {
            0 => Ok(None),
            hundredths => Self::from_hundredths(hundredths).map(Some),
        }
    }

    /// The percentage in hundredths, as stored.
    #[must_use]
    pub const fn hundredths(self) -> i64 {
        self.0
    }
}

/// Who may order from a fund (item 12; Koha: `budget_permission`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FundAccess {
    /// Anyone with the acquisitions permissions (0).
    Anyone,
    /// Only its owner, or anyone when it has none (1).
    Owner,
    /// Its owner, its users, and staff whose desk is the fund's branch (2).
    OwnerUsersBranch,
    /// Its owner and its users (3).
    OwnerUsers,
}

impl FundAccess {
    /// Every rule, in the form's order.
    pub const ALL: [Self; 4] = [
        Self::Anyone,
        Self::Owner,
        Self::OwnerUsersBranch,
        Self::OwnerUsers,
    ];

    /// The name stored in the database and used in forms.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Anyone => "anyone",
            Self::Owner => "owner",
            Self::OwnerUsersBranch => "owner_users_branch",
            Self::OwnerUsers => "owner_users",
        }
    }

    /// The rule of a stored or posted name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|access| access.as_str() == name)
    }

    /// The rule of Koha's `budget_permission`; any other number reads as 0, as Koha's
    /// `CanUserUseBudget` lets anyone use such a fund.
    #[must_use]
    pub const fn from_koha(permission: i64) -> Self {
        match permission {
            1 => Self::Owner,
            2 => Self::OwnerUsersBranch,
            3 => Self::OwnerUsers,
            _ => Self::Anyone,
        }
    }
}

/// A fund as the library keeps it, without its owner and users, which name staff
/// accounts outside the domain (item 9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fund {
    /// Its code, used once in its budget.
    pub code: FundCode,
    /// What staff call it, 1 to 80 characters.
    pub name: String,
    /// The fund it belongs to, in the same budget.
    pub parent: Option<FundId>,
    /// The branch it belongs to.
    pub branch: Option<BranchId>,
    /// The money it was given (allocated).
    pub allocated: Amount,
    /// Warn when ordered and spent pass this share of the allocated amount.
    pub warn_percent: Option<Percent>,
    /// Warn when ordered and spent pass this amount.
    pub warn_amount: Option<Amount>,
    /// Notes for staff.
    pub notes: String,
    /// Who may order from it.
    pub access: FundAccess,
}

impl Fund {
    /// The fund as staff filled it in, checked: the name and notes are trimmed, and a
    /// warning amount of zero means none, as Koha's default of 0.
    ///
    /// # Errors
    /// [`FundRefusal::NameLength`] or [`FundRefusal::NotesLength`].
    pub fn checked(mut self) -> Result<Self, FundRefusal> {
        let name = self.name.trim();
        let length = name.chars().count();
        if !(1..=MAX_NAME).contains(&length) || name.chars().any(char::is_control) {
            return Err(FundRefusal::NameLength { length });
        }
        self.name = name.to_owned();
        let notes = self.notes.trim();
        let length = notes.chars().count();
        if length > MAX_NOTES {
            return Err(FundRefusal::NotesLength { length });
        }
        self.notes = notes.to_owned();
        self.warn_amount = self.warn_amount.filter(|amount| *amount != Amount::ZERO);
        Ok(self)
    }
}

/// A fund's place in its budget's tree and what it was given: what the tree rules need.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FundNode {
    /// The fund.
    pub id: FundId,
    /// The fund it belongs to.
    pub parent: Option<FundId>,
    /// What it was given.
    pub allocated: Amount,
}

/// The funds of one budget, by id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FundTree(BTreeMap<FundId, FundNode>);

impl FromIterator<FundNode> for FundTree {
    fn from_iter<I: IntoIterator<Item = FundNode>>(nodes: I) -> Self {
        Self(nodes.into_iter().map(|node| (node.id, node)).collect())
    }
}

impl FundTree {
    /// What the children of `parent` (the top funds when `None`) were given together,
    /// leaving out `except`.
    #[must_use]
    pub fn given_under(&self, parent: Option<FundId>, except: Option<FundId>) -> i128 {
        Amount::sum(
            self.0
                .values()
                .filter(|node| node.parent == parent && Some(node.id) != except)
                .map(|node| &node.allocated),
        )
    }

    /// Whether `fund` has children (item 13).
    #[must_use]
    pub fn has_children(&self, fund: FundId) -> bool {
        self.0.values().any(|node| node.parent == Some(fund))
    }

    /// Whether `fund` may go under `parent` (item 11): the parent is a fund of this
    /// budget, and neither the fund itself nor one of its descendants.
    ///
    /// Koha: `C4::Budgets::CheckBudgetParent`.
    ///
    /// # Errors
    /// [`FundRefusal::ParentElsewhere`] or [`FundRefusal::ParentBelow`].
    pub fn check_parent(&self, fund: Option<FundId>, parent: FundId) -> Result<(), FundRefusal> {
        if !self.0.contains_key(&parent) {
            return Err(FundRefusal::ParentElsewhere);
        }
        let Some(fund) = fund else {
            return Ok(());
        };
        // Walk up from the new parent; meeting the fund means a loop. The walk stops
        // after as many steps as there are funds, so a stored loop cannot hang it.
        let mut step = Some(parent);
        for _ in 0..=self.0.len() {
            match step {
                Some(ancestor) if ancestor == fund => return Err(FundRefusal::ParentBelow),
                Some(ancestor) => step = self.0.get(&ancestor).and_then(|node| node.parent),
                None => return Ok(()),
            }
        }
        Err(FundRefusal::ParentBelow)
    }

    /// Whether `fund` (new when `None`) may be given `allocated` under `parent` (item
    /// 10): its siblings and it together stay within the parent's amount, or within the
    /// budget's `total` for a top fund, and it stays above what its own children were
    /// given. Editing a fund counts its old amount as free.
    ///
    /// Koha: `admin/check_parent_total.pl`, which only warns, and not when nothing is
    /// free; the Elzevir refuses.
    ///
    /// # Errors
    /// [`FundRefusal::OverFree`] with the amount free, or [`FundRefusal::BelowChildren`]
    /// with what the children were given.
    pub fn check_amount(
        &self,
        total: Option<Amount>,
        fund: Option<FundId>,
        parent: Option<FundId>,
        allocated: Amount,
    ) -> Result<(), FundRefusal> {
        let limit = match parent {
            Some(parent) => self.0.get(&parent).map(|node| node.allocated),
            None => total,
        };
        if let Some(limit) = limit {
            let free = i128::from(limit.millionths()) - self.given_under(parent, fund);
            if i128::from(allocated.millionths()) > free {
                return Err(FundRefusal::OverFree {
                    free: Amount::clamped(free),
                });
            }
        }
        if let Some(fund) = fund {
            let children = self.given_under(Some(fund), None);
            if children > i128::from(allocated.millionths()) {
                return Err(FundRefusal::BelowChildren {
                    given: Amount::clamped(children),
                });
            }
        }
        Ok(())
    }
}

/// A fund's spending rule and the people it names, for [`may_use`]; `S` is the staff
/// account's id.
#[derive(Debug, Clone, Copy)]
pub struct FundGuard<'a, S> {
    /// Who may order from it.
    pub access: FundAccess,
    /// Its owner.
    pub owner: Option<&'a S>,
    /// Its users.
    pub users: &'a [S],
    /// Its branch.
    pub branch: Option<BranchId>,
}

/// A staff member about to use or edit a fund.
#[derive(Debug, Clone, Copy)]
pub struct Spender<'a, S> {
    /// The staff account.
    pub id: &'a S,
    /// Holds the permission `all_funds`, which uses and edits every fund.
    pub all_funds: bool,
    /// Holds the permission `funds`, which edits the funds one may use.
    pub edits_funds: bool,
    /// The branch of the desk they work at.
    pub desk: Option<BranchId>,
}

/// Whether `who` may order from the fund (item 12). Being the owner or a user of a
/// fund with an owner-only rule does not help the users: only the owner counts, and a
/// fund with that rule and no owner is open to anyone (edge case 7).
///
/// Koha: `C4::Budgets::CanUserUseBudget`.
#[must_use]
pub fn may_use<S: Eq>(fund: &FundGuard<'_, S>, who: &Spender<'_, S>) -> bool {
    if who.all_funds {
        return true;
    }
    let owns = fund.owner == Some(who.id);
    let named = owns || fund.users.contains(who.id);
    match fund.access {
        FundAccess::Anyone => true,
        FundAccess::Owner => fund.owner.is_none() || owns,
        FundAccess::OwnerUsersBranch => named || fund.branch.is_none() || fund.branch == who.desk,
        FundAccess::OwnerUsers => named,
    }
}

/// Whether `who` may edit the fund (items 12 and 15): `all_funds`, or `funds` on a fund
/// they may use.
///
/// Koha: `C4::Budgets::CanUserModifyBudget`.
#[must_use]
pub fn may_edit<S: Eq>(fund: &FundGuard<'_, S>, who: &Spender<'_, S>) -> bool {
    who.all_funds || (who.edits_funds && may_use(fund, who))
}

/// Why a fund was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FundRefusal {
    /// The code is empty, longer than 30 characters or holds control characters.
    #[error("the code has {length} characters; it takes 1 to 30")]
    CodeLength {
        /// Characters given, after trimming.
        length: usize,
    },
    /// The name is empty, longer than 80 characters or holds control characters.
    #[error("the name has {length} characters; it takes 1 to 80")]
    NameLength {
        /// Characters given, after trimming.
        length: usize,
    },
    /// The notes are longer than 10,000 characters.
    #[error("the notes have {length} characters; they take at most 10,000")]
    NotesLength {
        /// Characters given, after trimming.
        length: usize,
    },
    /// The parent is not a fund of the same budget.
    #[error("the parent is not a fund of this budget")]
    ParentElsewhere,
    /// The parent is the fund itself or one of its descendants.
    #[error("a fund cannot go under itself or one of its own funds")]
    ParentBelow,
    /// The amount is more than its parent, or the budget, has free.
    #[error("only {free} is free")]
    OverFree {
        /// What is free.
        free: Amount,
    },
    /// The amount is less than its children were given.
    #[error("its funds were given {given}")]
    BelowChildren {
        /// What its children were given together.
        given: Amount,
    },
    /// The fund has funds under it, so it cannot be deleted (item 13).
    #[error("the fund has funds under it")]
    HasChildren,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn money(units: i64) -> Amount {
        Amount::from_millionths(units * 1_000_000).unwrap()
    }

    fn node(id: i64, parent: Option<i64>, units: i64) -> FundNode {
        FundNode {
            id: FundId(id),
            parent: parent.map(FundId),
            allocated: money(units),
        }
    }

    /// Books (1, 600) > Children (3, 200) > Picture books (4, 50); Periodicals (2, 300).
    fn tree() -> FundTree {
        [
            node(1, None, 600),
            node(2, None, 300),
            node(3, Some(1), 200),
            node(4, Some(3), 50),
        ]
        .into_iter()
        .collect()
    }

    #[test]
    fn codes_are_trimmed_and_compared_without_case() {
        let code = FundCode::parse("  LIV-Inf ").unwrap();
        assert_eq!(code.as_str(), "LIV-Inf");
        assert_eq!(code.key(), FundCode::parse("liv-inf").unwrap().key());
        assert_eq!(
            FundCode::parse(""),
            Err(FundRefusal::CodeLength { length: 0 })
        );
        assert!(FundCode::parse(&"x".repeat(30)).is_ok());
        assert!(FundCode::parse(&"x".repeat(31)).is_err());
        assert!(serde_json::from_str::<FundCode>("\"\"").is_err());
    }

    #[test]
    fn percentages_keep_two_decimal_places() {
        let percent = |text| Percent::parse(text, DecimalMark::Comma);
        assert_eq!(percent("90").unwrap().map(Percent::hundredths), Some(9_000));
        assert_eq!(
            percent("12,5").unwrap().map(Percent::hundredths),
            Some(1_250)
        );
        assert_eq!(percent(" "), Ok(None));
        assert_eq!(percent("0"), Ok(None));
        assert_eq!(
            percent("1000").unwrap().map(Percent::hundredths),
            Some(MAX_PERCENT)
        );
        assert_eq!(percent("1000,01"), Err(NumberRefusal::TooLarge));
        assert_eq!(
            percent("1,234"),
            Err(NumberRefusal::Malformed { places: 2 })
        );
    }

    #[test]
    fn koha_s_permission_numbers_name_the_rules() {
        let rules: Vec<FundAccess> = (0..5).map(FundAccess::from_koha).collect();
        assert_eq!(
            rules,
            [
                FundAccess::Anyone,
                FundAccess::Owner,
                FundAccess::OwnerUsersBranch,
                FundAccess::OwnerUsers,
                FundAccess::Anyone,
            ]
        );
        for access in FundAccess::ALL {
            assert_eq!(FundAccess::from_name(access.as_str()), Some(access));
        }
    }

    #[test]
    fn a_fund_has_a_name_and_short_notes() {
        let fund = Fund {
            code: FundCode::parse("LIV").unwrap(),
            name: " Livros ".to_owned(),
            parent: None,
            branch: None,
            allocated: money(10),
            warn_percent: None,
            warn_amount: Some(Amount::ZERO),
            notes: " ok ".to_owned(),
            access: FundAccess::Anyone,
        };
        let checked = fund.clone().checked().unwrap();
        assert_eq!(
            (
                checked.name.as_str(),
                checked.notes.as_str(),
                checked.warn_amount
            ),
            ("Livros", "ok", None)
        );
        let mut nameless = fund.clone();
        nameless.name = String::new();
        assert_eq!(
            nameless.checked(),
            Err(FundRefusal::NameLength { length: 0 })
        );
        let mut long = fund;
        long.notes = "n".repeat(MAX_NOTES + 1);
        assert_eq!(
            long.checked(),
            Err(FundRefusal::NotesLength {
                length: MAX_NOTES + 1
            })
        );
    }

    #[test]
    fn top_funds_stay_within_the_budget_total() {
        // Edge case 1: a total of 1,000.00 and two top funds of 300.00.
        let tree: FundTree = [node(1, None, 300), node(2, None, 300)]
            .into_iter()
            .collect();
        let total = Some(money(1_000));
        assert_eq!(
            tree.check_amount(total, None, None, money(500)),
            Err(FundRefusal::OverFree { free: money(400) })
        );
        assert_eq!(tree.check_amount(total, None, None, money(400)), Ok(()));
        assert_eq!(
            tree.check_amount(total, Some(FundId(1)), None, money(800)),
            Err(FundRefusal::OverFree { free: money(700) })
        );
        assert_eq!(
            tree.check_amount(total, Some(FundId(1)), None, money(700)),
            Ok(())
        );
        // Without a total, top funds take any amount.
        assert_eq!(tree.check_amount(None, None, None, money(9_999)), Ok(()));
    }

    #[test]
    fn children_stay_within_their_parent() {
        let tree = tree();
        // Edge case 2: Books has 400 free for a new child.
        assert_eq!(
            tree.check_amount(None, None, Some(FundId(1)), money(401)),
            Err(FundRefusal::OverFree { free: money(400) })
        );
        assert_eq!(
            tree.check_amount(None, None, Some(FundId(1)), money(400)),
            Ok(())
        );
        // Children (200) cannot go below Picture books (50).
        assert_eq!(
            tree.check_amount(None, Some(FundId(3)), Some(FundId(1)), money(49)),
            Err(FundRefusal::BelowChildren { given: money(50) })
        );
        // Children moving under Periodicals (300) fits; at 301 it does not.
        assert_eq!(
            tree.check_amount(None, Some(FundId(3)), Some(FundId(2)), money(300)),
            Ok(())
        );
        assert_eq!(
            tree.check_amount(None, Some(FundId(3)), Some(FundId(2)), money(301)),
            Err(FundRefusal::OverFree { free: money(300) })
        );
        // A parent already over-given (from the switch) shows nothing free.
        let over: FundTree = [node(1, None, 10), node(2, Some(1), 20)]
            .into_iter()
            .collect();
        assert_eq!(
            over.check_amount(None, None, Some(FundId(1)), money(1)),
            Err(FundRefusal::OverFree { free: Amount::ZERO })
        );
    }

    #[test]
    fn a_fund_cannot_go_under_itself_or_its_descendants() {
        let tree = tree();
        // Edge case 3: Books under Picture books.
        assert_eq!(
            tree.check_parent(Some(FundId(1)), FundId(4)),
            Err(FundRefusal::ParentBelow)
        );
        assert_eq!(
            tree.check_parent(Some(FundId(1)), FundId(1)),
            Err(FundRefusal::ParentBelow)
        );
        assert_eq!(tree.check_parent(Some(FundId(4)), FundId(2)), Ok(()));
        assert_eq!(tree.check_parent(None, FundId(4)), Ok(()));
        assert_eq!(
            tree.check_parent(Some(FundId(4)), FundId(9)),
            Err(FundRefusal::ParentElsewhere)
        );
        // A loop already stored ends the walk instead of hanging it.
        let looped: FundTree = [node(1, Some(2), 0), node(2, Some(1), 0), node(3, None, 0)]
            .into_iter()
            .collect();
        assert_eq!(
            looped.check_parent(Some(FundId(3)), FundId(1)),
            Err(FundRefusal::ParentBelow)
        );
        assert!(tree.has_children(FundId(3)));
        assert!(!tree.has_children(FundId(4)));
    }

    const OWNER: i64 = 1;
    const USER: i64 = 2;
    const OTHER: i64 = 3;
    const CENTRAL: BranchId = BranchId(1);
    const ANNEX: BranchId = BranchId(2);

    fn uses(access: FundAccess, owner: Option<i64>, who: i64, desk: Option<BranchId>) -> bool {
        let users = [USER];
        let fund = FundGuard {
            access,
            owner: owner.as_ref(),
            users: &users,
            branch: Some(CENTRAL),
        };
        let spender = Spender {
            id: &who,
            all_funds: false,
            edits_funds: true,
            desk,
        };
        may_use(&fund, &spender)
    }

    #[test]
    fn each_rule_names_who_may_use_the_fund() {
        use FundAccess::{Anyone, Owner, OwnerUsers, OwnerUsersBranch};
        let annex = Some(ANNEX);
        assert!(uses(Anyone, Some(OWNER), OTHER, annex));
        assert!(uses(Owner, Some(OWNER), OWNER, annex));
        assert!(!uses(Owner, Some(OWNER), USER, annex));
        // Edge case 7: owner only, without an owner.
        assert!(uses(Owner, None, OTHER, annex));
        assert!(uses(OwnerUsersBranch, Some(OWNER), USER, annex));
        assert!(uses(OwnerUsersBranch, Some(OWNER), OTHER, Some(CENTRAL)));
        assert!(!uses(OwnerUsersBranch, Some(OWNER), OTHER, annex));
        assert!(!uses(OwnerUsersBranch, None, OTHER, None));
        assert!(uses(OwnerUsers, Some(OWNER), OWNER, annex));
        assert!(uses(OwnerUsers, None, USER, annex));
        assert!(!uses(OwnerUsers, None, OTHER, Some(CENTRAL)));
    }

    #[test]
    fn a_fund_without_a_branch_is_open_to_every_desk() {
        let fund = FundGuard {
            access: FundAccess::OwnerUsersBranch,
            owner: Some(&OWNER),
            users: &[],
            branch: None,
        };
        let spender = Spender {
            id: &OTHER,
            all_funds: false,
            edits_funds: false,
            desk: None,
        };
        assert!(may_use(&fund, &spender));
    }

    #[test]
    fn all_funds_uses_and_edits_every_fund_and_funds_edits_the_usable_ones() {
        let fund = FundGuard {
            access: FundAccess::OwnerUsers,
            owner: Some(&OWNER),
            users: &[],
            branch: None,
        };
        let mut spender = Spender {
            id: &OTHER,
            all_funds: true,
            edits_funds: false,
            desk: None,
        };
        assert!(may_use(&fund, &spender) && may_edit(&fund, &spender));
        spender.all_funds = false;
        assert!(!may_use(&fund, &spender) && !may_edit(&fund, &spender));
        spender.id = &OWNER;
        assert!(may_use(&fund, &spender) && !may_edit(&fund, &spender));
        spender.edits_funds = true;
        assert!(may_edit(&fund, &spender));
    }
}
