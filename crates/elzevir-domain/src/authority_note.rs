// SPDX-License-Identifier: GPL-3.0-or-later
//! What a library writes of an authority: notes, and facts of who it names
//! (docs/specs/catalog/authorities.md, items 108 and 109).

use serde::{Deserialize, Serialize};

use crate::author_facts::FactKind;

/// What a note is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AuthorityNoteKind {
    /// Where the information comes from.
    Source,
    /// The life of a person, or the history of an organization.
    Biography,
    /// When to use the authority.
    Scope,
    /// For the staff only.
    Staff,
    /// A fact of a person, a family, an organization or an event.
    Fact(FactKind),
}

impl AuthorityNoteKind {
    /// Every kind the library writes, in the order of the page. The identifiers have a field
    /// of their own (item 65).
    pub const ALL: [Self; 12] = [
        Self::Source,
        Self::Biography,
        Self::Scope,
        Self::Staff,
        Self::Fact(FactKind::Activity),
        Self::Fact(FactKind::Occupation),
        Self::Fact(FactKind::Group),
        Self::Fact(FactKind::BirthPlace),
        Self::Fact(FactKind::DeathPlace),
        Self::Fact(FactKind::Address),
        Self::Fact(FactKind::Email),
        Self::Fact(FactKind::Web),
    ];

    /// Its stable name, in storage, in the log and in the form.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Biography => "biography",
            Self::Scope => "scope",
            Self::Staff => "staff",
            Self::Fact(fact) => fact.name(),
        }
    }

    /// The kind with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether only an authority that is an agent has notes of this kind.
    #[must_use]
    pub const fn of_agents(self) -> bool {
        matches!(self, Self::Fact(_))
    }
}

impl Serialize for AuthorityNoteKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for AuthorityNoteKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_name(&name)
            .ok_or_else(|| serde::de::Error::custom(format_args!("no such kind of note: {name}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_is_kept_by_its_name() {
        for kind in AuthorityNoteKind::ALL {
            assert_eq!(AuthorityNoteKind::from_name(kind.name()), Some(kind));
            let written = serde_json::to_string(&kind).unwrap();
            assert_eq!(
                serde_json::from_str::<AuthorityNoteKind>(&written).unwrap(),
                kind
            );
        }
        assert_eq!(AuthorityNoteKind::from_name("identifiers"), None);
    }
}
