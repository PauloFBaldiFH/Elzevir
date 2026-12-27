// SPDX-License-Identifier: GPL-3.0-or-later
//! What a patron whose enrolment ended no longer does alone
//! (docs/specs/opac/patron-account.md, item 23a).

use serde::{Deserialize, Serialize};

/// Something a patron does without the desk (Koha: an action of
/// `BlockExpiredPatronOpacActions`). The third is of the interlibrary
/// loans, while the library uses them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OwnAction {
    /// Placing a hold (`hold`).
    Hold,
    /// Renewing a loan, also by itself (`renew`).
    Renew,
    /// Asking for a book of another library (`ill_request`).
    AskElsewhere,
}

impl OwnAction {
    /// Every action, in Koha's order.
    pub const ALL: [Self; 3] = [Self::Hold, Self::Renew, Self::AskElsewhere];

    /// The action for Koha's name; `const` so the registry's default resolves at compile
    /// time.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"hold" => Some(Self::Hold),
            b"renew" => Some(Self::Renew),
            b"ill_request" => Some(Self::AskElsewhere),
            _ => None,
        }
    }

    /// Koha's name of the action.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Hold => "hold",
            Self::Renew => "renew",
            Self::AskElsewhere => "ill_request",
        }
    }
}

/// The actions closed to a patron whose enrolment ended, as the library chose them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExpiredPatronBlocks {
    hold: bool,
    renew: bool,
    ask_elsewhere: bool,
}

impl ExpiredPatronBlocks {
    /// No action: Koha's default.
    pub const NONE: Self = Self {
        hold: false,
        renew: false,
        ask_elsewhere: false,
    };

    /// The set with `action` added.
    #[must_use]
    pub const fn with(mut self, action: OwnAction) -> Self {
        match action {
            OwnAction::Hold => self.hold = true,
            OwnAction::Renew => self.renew = true,
            OwnAction::AskElsewhere => self.ask_elsewhere = true,
        }
        self
    }

    /// Whether `action` is in the set.
    #[must_use]
    pub const fn contains(self, action: OwnAction) -> bool {
        match action {
            OwnAction::Hold => self.hold,
            OwnAction::Renew => self.renew,
            OwnAction::AskElsewhere => self.ask_elsewhere,
        }
    }

    /// The actions of the set, in order.
    pub fn iter(self) -> impl Iterator<Item = OwnAction> {
        OwnAction::ALL
            .into_iter()
            .filter(move |action| self.contains(*action))
    }

    /// The set of Koha's `names`, one each; a name Elzevir does not know is left out.
    #[must_use]
    pub const fn from_names(names: &[&str]) -> Self {
        let mut set = Self::NONE;
        let mut rest = names;
        while let [name, others @ ..] = rest {
            if let Some(action) = OwnAction::from_koha(name) {
                set = set.with(action);
            }
            rest = others;
        }
        set
    }

    /// The set for Koha's text, names joined by commas, with spaces around them or not
    /// (Koha: `effective_BlockExpiredPatronOpacActions_contains`).
    #[must_use]
    pub fn from_koha(value: &str) -> Self {
        value
            .split(',')
            .filter_map(|name| OwnAction::from_koha(name.trim()))
            .fold(Self::NONE, Self::with)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn koha_s_text_gives_the_actions() {
        let every = OwnAction::ALL
            .into_iter()
            .fold(ExpiredPatronBlocks::NONE, ExpiredPatronBlocks::with);
        for text in [
            "hold,renew,ill_request",
            "renew , hold,ill_request",
            "ill_request,hold,renew",
        ] {
            assert_eq!(ExpiredPatronBlocks::from_koha(text), every, "{text}");
        }
        for text in ["", "ill", "1", "holds"] {
            assert_eq!(
                ExpiredPatronBlocks::from_koha(text),
                ExpiredPatronBlocks::NONE,
                "{text}"
            );
        }
        assert!(
            every
                .iter()
                .map(OwnAction::koha_name)
                .eq(["hold", "renew", "ill_request"])
        );
        assert_eq!(
            ExpiredPatronBlocks::from_names(&["renew"]).iter().count(),
            1
        );
    }
}
