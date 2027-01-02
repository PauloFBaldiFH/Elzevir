// SPDX-License-Identifier: GPL-3.0-or-later
//! What an authority record says of a person or an organization, and which of it the OPAC
//! shows with their titles (docs/specs/catalog/authorities.md, items 85 to 89; Koha:
//! `OPACAuthorIdentifiersAndInformation`).

/// A kind of fact about who contributes to a Work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FactKind {
    /// The life of a person, or the history of an organization: a biographical note.
    History,
    /// A web address that names the person elsewhere: ORCID, VIAF, ISNI, Wikidata.
    Identifiers,
    /// What they work on.
    Activity,
    /// What they do.
    Occupation,
    /// The institution or group they belong to.
    Group,
    /// Where they were born.
    BirthPlace,
    /// Where they died.
    DeathPlace,
    /// Their postal address.
    Address,
    /// Their e-mail address.
    Email,
    /// Their page.
    Web,
}

impl FactKind {
    /// Every kind, in the order the OPAC shows them.
    pub const ALL: [Self; 10] = [
        Self::History,
        Self::Identifiers,
        Self::Activity,
        Self::Occupation,
        Self::Group,
        Self::BirthPlace,
        Self::DeathPlace,
        Self::Address,
        Self::Email,
        Self::Web,
    ];

    /// Its stable name, in storage and in the choice.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::History => "biography",
            Self::Identifiers => "identifiers",
            Self::Activity => "activity",
            Self::Occupation => "occupation",
            Self::Group => "associated_group",
            Self::BirthPlace => "place_of_birth",
            Self::DeathPlace => "place_of_death",
            Self::Address => "address",
            Self::Email => "email_address",
            Self::Web => "uri",
        }
    }

    /// The kind with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// Some kinds of fact: none at first, as in Koha.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShownFacts(u16);

impl ShownFacts {
    /// The kinds joined by commas, as the institution row and Koha keep them; one that is no
    /// kind is left out.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let kinds = text
            .split(',')
            .filter_map(|name| FactKind::from_name(name.trim()));
        Self(kinds.fold(0, |set, kind| set | kind.bit()))
    }

    /// Whether the OPAC shows facts of this kind.
    #[must_use]
    pub const fn has(self, kind: FactKind) -> bool {
        self.0 & kind.bit() != 0
    }

    /// Whether the OPAC shows none.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The names of the kinds, in the order of [`FactKind::ALL`].
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        FactKind::ALL
            .into_iter()
            .filter(move |kind| self.has(*kind))
            .map(FactKind::name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_is_kept_by_its_name() {
        let shown = ShownFacts::from_text("uri, activity,no such kind");
        assert_eq!(shown.names().collect::<Vec<_>>(), ["activity", "uri"]);
        assert!(shown.has(FactKind::Web) && !shown.has(FactKind::Email));
        assert!(ShownFacts::from_text("").is_empty());
        let all: Vec<&str> = FactKind::ALL.map(FactKind::name).to_vec();
        assert_eq!(
            ShownFacts::from_text(&all.join(","))
                .names()
                .collect::<Vec<_>>(),
            all
        );
    }
}
