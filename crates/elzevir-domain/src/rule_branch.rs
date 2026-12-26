// SPDX-License-Identifier: GPL-3.0-or-later
//! Which branch supplies the rule (docs/specs/circulation/branch-rules.md).
//!
//! In a network an Item, its patron and the desk may be of three branches, each with its own
//! rules. The network chooses whose rules decide, and every channel asks this module, so the
//! desk, the OPAC, the API and SIP2 get one answer. With one branch every choice gives the
//! same one.

use crate::catalog::BranchId;

/// The two branches of an Item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemPlaces {
    /// The branch it belongs to.
    pub home: BranchId,
    /// The branch it is at, or was at when it was lent.
    pub holding: BranchId,
}

/// Which of the two branches of an Item stands for it (Koha: `HomeOrHoldingBranch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ItemBranch {
    /// The one it belongs to.
    Home,
    /// The one it is at.
    #[default]
    Holding,
}

impl ItemBranch {
    /// Koha's name of the value.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Home => "homebranch",
            Self::Holding => "holdingbranch",
        }
    }

    /// The value of Koha's `name`.
    #[must_use]
    pub fn from_koha(name: &str) -> Option<Self> {
        [Self::Home, Self::Holding]
            .into_iter()
            .find(|branch| branch.koha_name() == name)
    }
}

impl ItemPlaces {
    /// The branch that stands for the Item.
    #[must_use]
    pub const fn branch(self, which: ItemBranch) -> BranchId {
        match which {
            ItemBranch::Home => self.home,
            ItemBranch::Holding => self.holding,
        }
    }
}

/// Whose rules decide a loan (Koha: `CircControl`) or what a lost Item costs (Koha:
/// `LostChargesControl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoanRules {
    /// Those of the Item's branch (Koha: `ItemHomeLibrary`, whatever its name says).
    #[default]
    Item,
    /// Those of the patron's branch.
    Patron,
    /// Those of the branch of the desk (Koha: `PickupLibrary`).
    Desk,
}

impl LoanRules {
    /// Koha's name of the value.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Item => "ItemHomeLibrary",
            Self::Patron => "PatronLibrary",
            Self::Desk => "PickupLibrary",
        }
    }

    /// The value of Koha's `name`.
    #[must_use]
    pub fn from_koha(name: &str) -> Option<Self> {
        [Self::Item, Self::Patron, Self::Desk]
            .into_iter()
            .find(|rules| rules.koha_name() == name)
    }
}

/// Whose rules decide a hold (Koha: `ReservesControlBranch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HoldRules {
    /// Those of the patron's branch.
    #[default]
    Patron,
    /// Those of the branch the Item belongs to.
    ItemHome,
}

/// Whose rules say where a returned Item goes (Koha: `CircControlReturnsBranch`) or what a
/// found Item gives back (Koha: `RefundLostOnReturnControl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnRules {
    /// Those of the branch the Item belongs to.
    ItemHome,
    /// Those of the branch the Item is at.
    ItemHolding,
    /// Those of the branch that takes the return.
    Desk,
}

/// At which branch a loan may be returned (Koha: `AllowReturnToBranch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReturnAt {
    /// At any.
    #[default]
    Anywhere,
    /// Only at the one the Item belongs to.
    Home,
    /// Only at the one the Item is at.
    Holding,
    /// Only at one of the two.
    HomeOrHolding,
}

/// The branch a renewal without a desk is counted for (Koha: `OpacRenewalBranch` and
/// `RESTAPIRenewalBranch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewalCounted {
    /// None: only the channel is known.
    Channel,
    /// The one the Item belongs to.
    ItemHome,
    /// The patron's.
    Patron,
    /// The one that lent the Item.
    Loan,
    /// The one of the account that asks, which only the API has.
    Account,
}

/// The branches of what is about to happen to an Item and a patron.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Places {
    /// The Item's.
    pub item: ItemPlaces,
    /// The patron's.
    pub patron: BranchId,
    /// The one of who is signed in, the patron's own in the OPAC; `None` for a job of the
    /// server.
    pub desk: Option<BranchId>,
}

impl LoanRules {
    /// The branch whose rules decide a checkout, a renewal or a suspension at `at`. Without
    /// a desk, the Item's.
    ///
    /// Koha: `C4::Circulation::_GetCircControlBranch`.
    #[must_use]
    pub const fn now(self, item: ItemBranch, at: &Places) -> BranchId {
        match (self, at.desk) {
            (Self::Patron, _) => at.patron,
            (Self::Desk, Some(desk)) => desk,
            (Self::Item, _) | (Self::Desk, None) => at.item.branch(item),
        }
    }

    /// The branch a loan in progress belongs to: the one whose rules fine it, and whose
    /// limit it counts against. `lent_at` is the branch that lent the Item, which a desk
    /// elsewhere does not change.
    ///
    /// Koha: `C4::Circulation::_CalculateAndUpdateFine` and the loans that
    /// `C4::Circulation::TooMany` counts.
    #[must_use]
    pub const fn of_loan(
        self,
        item: ItemBranch,
        places: ItemPlaces,
        patron: BranchId,
        lent_at: BranchId,
    ) -> BranchId {
        match self {
            Self::Item => places.branch(item),
            Self::Patron => patron,
            Self::Desk => lent_at,
        }
    }

    /// The branch whose rules charge a lost Item, and the one of the charge. `None` is no
    /// branch: only the rules for every branch apply.
    ///
    /// Koha: `C4::Accounts::chargelostitem`.
    #[must_use]
    pub const fn of_loss(self, item: ItemBranch, at: &Places) -> Option<BranchId> {
        match self {
            Self::Item => Some(at.item.branch(item)),
            Self::Patron => Some(at.patron),
            Self::Desk => at.desk,
        }
    }
}

impl HoldRules {
    /// Koha's value.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Patron => "PatronLibrary",
            Self::ItemHome => "ItemHomeLibrary",
        }
    }

    /// The value of Koha's `name`.
    #[must_use]
    pub fn from_koha(name: &str) -> Option<Self> {
        [Self::Patron, Self::ItemHome]
            .into_iter()
            .find(|rules| rules.koha_name() == name)
    }

    /// The branch whose rules decide a hold of a patron of `patron` on an Item of `home`.
    ///
    /// Koha: `Koha::Policy::Holds::holds_control_library`.
    #[must_use]
    pub const fn branch(self, home: BranchId, patron: BranchId) -> BranchId {
        match self {
            Self::Patron => patron,
            Self::ItemHome => home,
        }
    }

    /// Whether a hold the patron already has counts against the limit of a new one, whose
    /// Item belongs to `home`. `held` is where the Item of the earlier hold belongs, `None`
    /// for a hold of any Item, which counts everywhere.
    ///
    /// Koha: `C4::Reserves::CanItemBeReserved`.
    #[must_use]
    pub fn counts(self, home: BranchId, held: Option<BranchId>) -> bool {
        match self {
            Self::Patron => true,
            Self::ItemHome => held.is_none_or(|held| held == home),
        }
    }
}

impl ReturnRules {
    /// Koha's value of `CircControlReturnsBranch`.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::ItemHome => "ItemHomeLibrary",
            Self::ItemHolding => "ItemHoldingLibrary",
            Self::Desk => "CheckInLibrary",
        }
    }

    /// The value of `CircControlReturnsBranch` that Koha names `name`.
    #[must_use]
    pub fn from_koha(name: &str) -> Option<Self> {
        [Self::ItemHome, Self::ItemHolding, Self::Desk]
            .into_iter()
            .find(|value| value.koha_name() == name)
    }

    /// Koha's value of `RefundLostOnReturnControl`.
    #[must_use]
    pub const fn koha_refund_name(self) -> &'static str {
        match self {
            Self::ItemHome => "ItemHomeBranch",
            Self::ItemHolding => "ItemHoldingBranch",
            Self::Desk => "CheckinLibrary",
        }
    }

    /// The value of `RefundLostOnReturnControl` that Koha names `name`.
    #[must_use]
    pub fn from_koha_refund(name: &str) -> Option<Self> {
        [Self::ItemHome, Self::ItemHolding, Self::Desk]
            .into_iter()
            .find(|value| value.koha_refund_name() == name)
    }

    /// The branch whose rules decide what happens to an Item returned at `desk`. Without a
    /// desk, the one the Item belongs to.
    ///
    /// Koha: `Koha::CirculationRules::get_return_branch_policy` and `get_lostreturn_policy`.
    #[must_use]
    pub const fn branch(self, item: ItemPlaces, desk: Option<BranchId>) -> BranchId {
        match (self, desk) {
            (Self::ItemHolding, _) => item.holding,
            (Self::Desk, Some(desk)) => desk,
            (Self::ItemHome, _) | (Self::Desk, None) => item.home,
        }
    }
}

impl ReturnAt {
    /// Koha's value.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Anywhere => "anywhere",
            Self::Home => "homebranch",
            Self::Holding => "holdingbranch",
            Self::HomeOrHolding => "homeorholdingbranch",
        }
    }

    /// The value of Koha's `name`.
    #[must_use]
    pub fn from_koha(name: &str) -> Option<Self> {
        [
            Self::Anywhere,
            Self::Home,
            Self::Holding,
            Self::HomeOrHolding,
        ]
        .into_iter()
        .find(|value| value.koha_name() == name)
    }

    /// The branch to take the Item to instead, when `desk` may not take its return.
    ///
    /// Koha: `C4::Circulation::CanBookBeReturned`.
    #[must_use]
    pub fn refused(self, item: ItemPlaces, desk: BranchId) -> Option<BranchId> {
        let right = match self {
            Self::Anywhere => return None,
            Self::HomeOrHolding if desk == item.holding => return None,
            Self::Home | Self::HomeOrHolding => item.home,
            Self::Holding => item.holding,
        };
        (desk != right).then_some(right)
    }
}

impl RenewalCounted {
    /// Koha's value of `OpacRenewalBranch`.
    #[must_use]
    pub const fn koha_opac_name(self) -> &'static str {
        match self {
            Self::Channel => "opacrenew",
            other => other.koha_api_name(),
        }
    }

    /// Koha's value of `RESTAPIRenewalBranch`.
    #[must_use]
    pub const fn koha_api_name(self) -> &'static str {
        match self {
            Self::Channel => "apirenew",
            Self::ItemHome => "itemhomebranch",
            Self::Patron => "patronhomebranch",
            Self::Loan => "checkoutbranch",
            Self::Account => "apiuserbranch",
        }
    }

    /// The value of either preference that Koha names `name`. Its `none` leaves the branch
    /// empty where the other names of no branch write the channel, which Elzevir always keeps.
    #[must_use]
    pub fn from_koha(name: &str) -> Option<Self> {
        if matches!(name, "opacrenew" | "none") {
            return Some(Self::Channel);
        }
        [
            Self::Channel,
            Self::ItemHome,
            Self::Patron,
            Self::Loan,
            Self::Account,
        ]
        .into_iter()
        .find(|value| value.koha_api_name() == name)
    }

    /// The branch a renewal is counted for: `lent_at` lent the Item and `account` is the
    /// branch of the account that asks.
    ///
    /// Koha: `Koha::Item::renewal_branchcode`.
    #[must_use]
    pub const fn branch(
        self,
        home: BranchId,
        patron: BranchId,
        lent_at: BranchId,
        account: Option<BranchId>,
    ) -> Option<BranchId> {
        match self {
            Self::Channel => None,
            Self::ItemHome => Some(home),
            Self::Patron => Some(patron),
            Self::Loan => Some(lent_at),
            Self::Account => account,
        }
    }
}

/// The network's two choices about loans, as one: whose rules decide, and which branch
/// stands for an Item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LoanBranches {
    /// Whose rules decide.
    pub rules: LoanRules,
    /// Which branch stands for the Item.
    pub item: ItemBranch,
}

impl LoanBranches {
    /// [`LoanRules::now`].
    #[must_use]
    pub const fn now(self, at: &Places) -> BranchId {
        self.rules.now(self.item, at)
    }

    /// [`LoanRules::of_loan`].
    #[must_use]
    pub const fn of_loan(self, loan: &LoanPlaces) -> BranchId {
        self.rules
            .of_loan(self.item, loan.item, loan.patron, loan.lent_at)
    }
}

/// The branches of a loan in progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoanPlaces {
    /// The Item's.
    pub item: ItemPlaces,
    /// The patron's.
    pub patron: BranchId,
    /// The one that lent the Item.
    pub lent_at: BranchId,
}

impl LoanPlaces {
    /// The places of what is about to happen to the loan at `desk`.
    #[must_use]
    pub const fn at(&self, desk: Option<BranchId>) -> Places {
        Places {
            item: self.item,
            patron: self.patron,
            desk,
        }
    }
}

#[cfg(test)]
#[path = "rule_branch_oracle.rs"]
mod oracle;
