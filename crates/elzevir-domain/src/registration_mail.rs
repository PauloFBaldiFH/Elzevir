// SPDX-License-Identifier: GPL-3.0-or-later
//! Who hears that people registered themselves on the OPAC
//! (docs/specs/opac/patron-account.md, item 40e).

/// Who the server tells of the people who registered themselves.
///
/// Koha: `EmailPatronRegistrations`, whose names these are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RegistrationMail {
    /// Nobody: the list of what waits shows them.
    #[default]
    Nobody,
    /// The branch each person chose.
    Branch,
    /// The library's own address, where answers to its messages go.
    Library,
    /// The address chosen for the registrations.
    Address,
}

impl RegistrationMail {
    const ALL: [Self; 4] = [Self::Nobody, Self::Branch, Self::Library, Self::Address];

    /// The name it is kept with.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Nobody => "none",
            Self::Branch => "BranchEmailAddress",
            Self::Library => "KohaAdminEmailAddress",
            Self::Address => "EmailAddressForPatronRegistrations",
        }
    }

    /// The one kept as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mail| mail.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_reads_back() {
        for mail in RegistrationMail::ALL {
            assert_eq!(RegistrationMail::from_name(mail.name()), Some(mail));
        }
        assert_eq!(RegistrationMail::from_name("someone"), None);
    }
}
