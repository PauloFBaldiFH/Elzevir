// SPDX-License-Identifier: GPL-3.0-or-later
//! Patrons who serve themselves (docs/specs/circulation/self-service.md).

/// Whether a patron borrows by themselves on a phone or computer of their own, and the branch
/// the loan is made at (item 19).
///
/// Koha: `OpacTrustedCheckout`, whose loan is always at the patron's branch
/// (`Koha::REST::V1::Auth::_set_userenv`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OwnDeviceLoans {
    /// Nobody does.
    #[default]
    Off,
    /// At the branch where the Item is.
    ItemBranch,
    /// At the branch of the patron, as in Koha.
    PatronBranch,
}

impl OwnDeviceLoans {
    /// What the library had in Koha, which lends at the patron's branch (item 19).
    ///
    /// Koha: `OpacTrustedCheckout`.
    #[must_use]
    pub const fn from_koha(on: bool) -> Self {
        if on { Self::PatronBranch } else { Self::Off }
    }

    /// Every option, in the order of the choice.
    pub const ALL: [Self; 3] = [Self::Off, Self::ItemBranch, Self::PatronBranch];

    /// Its name in the choices and in the database.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::ItemBranch => "item_branch",
            Self::PatronBranch => "patron_branch",
        }
    }

    /// The option of this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_option_is_read_back_by_its_name() {
        for option in OwnDeviceLoans::ALL {
            assert_eq!(OwnDeviceLoans::from_name(option.name()), Some(option));
        }
        assert_eq!(OwnDeviceLoans::from_name("1"), None);
    }
}
