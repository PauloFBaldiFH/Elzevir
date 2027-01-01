// SPDX-License-Identifier: GPL-3.0-or-later
//! The kinds of debt that do not count to the limit of loans
//! (docs/specs/circulation/account.md, item 8a).

use crate::account::DebitType;
use crate::policy::{CirculationPolicy, Resolved};

/// The kinds of debt the library lends in spite of (Koha: `restricts_checkouts` off on a debit
/// type).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UncountedDebts(u32);

impl UncountedDebts {
    /// No kind: every debt counts.
    pub const NONE: Self = Self(0);

    /// The set with `kind` added.
    #[must_use]
    pub const fn with(self, kind: DebitType) -> Self {
        Self(self.0 | 1 << kind as u32)
    }

    /// Whether a debt of `kind` is left out of the limit.
    #[must_use]
    pub const fn contains(self, kind: DebitType) -> bool {
        self.0 & 1 << kind as u32 != 0
    }

    /// The kinds of the set, in the order of the codes.
    pub fn iter(self) -> impl Iterator<Item = DebitType> {
        DebitType::ALL
            .into_iter()
            .filter(move |kind| self.contains(*kind))
    }

    /// The set of a saved text, codes joined by commas; a code that is no kind is left out.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        text.split(',')
            .filter_map(DebitType::from_code)
            .fold(Self::NONE, Self::with)
    }

    /// The codes between commas, with one before the first and after the last, so a search for
    /// `,RENT,` never finds `RENT_DAILY`.
    #[must_use]
    pub fn between_commas(self) -> String {
        self.iter().fold(String::from(","), |mut text, kind| {
            text.push_str(kind.code());
            text.push(',');
            text
        })
    }
}

impl CirculationPolicy {
    /// The kinds of debt that do not count to the limit of loans and renewals
    /// (docs/specs/circulation/account.md, item 8a).
    #[must_use]
    pub const fn debts_not_counted(&self) -> Resolved<UncountedDebts> {
        self.debts_not_counted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kinds_chosen_are_kept_by_their_codes() {
        let set = UncountedDebts::from_text("RENT,RAFFLE,ACCOUNT");
        assert_eq!(
            set.iter().collect::<Vec<_>>(),
            [DebitType::Account, DebitType::Rent]
        );
        assert_eq!(set.between_commas(), ",ACCOUNT,RENT,");
        assert_eq!(UncountedDebts::from_text(""), UncountedDebts::NONE);
        assert_eq!(UncountedDebts::NONE.between_commas(), ",");
        for kind in DebitType::ALL {
            let one = UncountedDebts::NONE.with(kind);
            assert!(one.iter().eq([kind]) && one.contains(kind));
            assert_eq!(UncountedDebts::from_text(kind.code()), one);
        }
    }
}
