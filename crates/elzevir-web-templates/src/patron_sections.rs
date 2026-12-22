// SPDX-License-Identifier: GPL-3.0-or-later
//! The sections of the patron record's third zone
//! (`docs/UI_BIBFRAME_INTERACTION_SPEC.md`, §24.2, item 8).

/// One section of "everything else" on the patron record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatronSection {
    /// The patron's open holds, and the form to place one.
    Holds,
    /// Debts, credits and payments.
    Account,
    /// What the patron was told, and what they asked to be told about.
    Notices,
    /// What was recorded about the patron.
    History,
    /// Contact, identification, enrolment and card.
    Registration,
}

impl PatronSection {
    /// Every section, in the order the record lists them.
    const ALL: [Self; 5] = [
        Self::Holds,
        Self::Account,
        Self::Notices,
        Self::History,
        Self::Registration,
    ];

    /// The section's name in the record's address, `?secao=`.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Holds => "reservas",
            Self::Account => "conta",
            Self::Notices => "avisos",
            Self::History => "historico",
            Self::Registration => "cadastro",
        }
    }

    /// The section an address names; `None` for a name the record does not know.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.slug() == slug)
    }

    /// The sections this record has: one without anything to show or do is left out. The
    /// account is always there, even with no entry (account.md, item 43), and History and
    /// Registration always have something.
    #[must_use]
    pub fn present(holds: bool, notices: bool) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|section| match section {
                Self::Holds => holds,
                Self::Notices => notices,
                Self::Account | Self::History | Self::Registration => true,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_section_is_found_by_the_name_in_its_address() {
        for section in PatronSection::ALL {
            assert_eq!(PatronSection::from_slug(section.slug()), Some(section));
        }
        assert_eq!(PatronSection::from_slug("outra"), None);
        assert_eq!(PatronSection::from_slug(""), None);
    }

    #[test]
    fn an_empty_section_is_left_out() {
        assert_eq!(
            PatronSection::present(false, false),
            [
                PatronSection::Account,
                PatronSection::History,
                PatronSection::Registration
            ]
        );
        assert_eq!(PatronSection::present(true, true), PatronSection::ALL);
    }
}
