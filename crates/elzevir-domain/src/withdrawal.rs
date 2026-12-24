// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether an Item may be withdrawn while it is on loan or in transit
//! (docs/specs/circulation/lost-items.md, item 6).

use serde::{Deserialize, Serialize};

/// What keeps an Item from being withdrawn (Koha: a status of
/// `PreventWithdrawingItemsStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WithdrawalBlock {
    /// The Item is on loan (`checkedout`).
    OnLoan,
    /// The Item is on its way to another branch (`intransit`).
    InTransit,
}

impl WithdrawalBlock {
    /// Every status, in the order they are looked at.
    pub const ALL: [Self; 2] = [Self::OnLoan, Self::InTransit];

    /// The status for Koha's name; `const` so the registry's default resolves at compile
    /// time.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"checkedout" => Some(Self::OnLoan),
            b"intransit" => Some(Self::InTransit),
            _ => None,
        }
    }

    /// Koha's name of the status.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::OnLoan => "checkedout",
            Self::InTransit => "intransit",
        }
    }
}

/// The statuses that keep an Item from being withdrawn, as the library chose them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WithdrawalBlocks {
    on_loan: bool,
    in_transit: bool,
}

impl WithdrawalBlocks {
    /// No status: Koha's default.
    pub const NONE: Self = Self {
        on_loan: false,
        in_transit: false,
    };

    /// The set with `status` added.
    #[must_use]
    pub const fn with(mut self, status: WithdrawalBlock) -> Self {
        match status {
            WithdrawalBlock::OnLoan => self.on_loan = true,
            WithdrawalBlock::InTransit => self.in_transit = true,
        }
        self
    }

    /// Whether `status` is in the set.
    #[must_use]
    pub const fn contains(self, status: WithdrawalBlock) -> bool {
        match status {
            WithdrawalBlock::OnLoan => self.on_loan,
            WithdrawalBlock::InTransit => self.in_transit,
        }
    }

    /// The statuses of the set, in order.
    pub fn iter(self) -> impl Iterator<Item = WithdrawalBlock> {
        WithdrawalBlock::ALL
            .into_iter()
            .filter(move |status| self.contains(*status))
    }

    /// The set of Koha's `names`, one each; a name Koha does not know is left out.
    #[must_use]
    pub const fn from_names(names: &[&str]) -> Self {
        let mut set = Self::NONE;
        let mut rest = names;
        while let [name, others @ ..] = rest {
            if let Some(status) = WithdrawalBlock::from_koha(name) {
                set = set.with(status);
            }
            rest = others;
        }
        set
    }

    /// The set for Koha's text, names joined by commas; a name Koha does not know is left
    /// out.
    #[must_use]
    pub fn from_koha(value: &str) -> Self {
        value
            .split(',')
            .filter_map(WithdrawalBlock::from_koha)
            .fold(Self::NONE, Self::with)
    }

    /// What keeps an Item that is `on_loan` or `in_transit` from being withdrawn, the loan
    /// first, or nothing. The number the withdrawn status had does not matter: Koha looks
    /// each time it changes to a number other than 0.
    ///
    /// Koha: `Koha::Item::store` (`onloan_cannot_withdraw`, `intransit_cannot_withdraw`).
    #[must_use]
    pub fn found(self, on_loan: bool, in_transit: bool) -> Option<WithdrawalBlock> {
        self.iter().find(|status| match status {
            WithdrawalBlock::OnLoan => on_loan,
            WithdrawalBlock::InTransit => in_transit,
        })
    }
}
