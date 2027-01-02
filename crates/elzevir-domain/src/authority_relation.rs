// SPDX-License-Identifier: GPL-3.0-or-later
//! How one authority leads to another (docs/specs/catalog/authorities.md, items 74 to 80).

use serde::{Deserialize, Serialize};

/// What the target of a link between authorities is to its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorityRelation {
    /// A "see also", with no direction said (`madsrdf:hasRelatedAuthority`).
    #[default]
    Related,
    /// The target takes in the source (`madsrdf:hasBroaderAuthority`).
    Broader,
    /// The source takes in the target (`madsrdf:hasNarrowerAuthority`).
    Narrower,
}

impl AuthorityRelation {
    /// The name the store keeps.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Related => "related",
            Self::Broader => "broader",
            Self::Narrower => "narrower",
        }
    }

    /// The same relation told from the target: what the source is to it.
    #[must_use]
    pub const fn turned(self) -> Self {
        match self {
            Self::Related => Self::Related,
            Self::Broader => Self::Narrower,
            Self::Narrower => Self::Broader,
        }
    }

    /// The relation of a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Related, Self::Broader, Self::Narrower]
            .into_iter()
            .find(|relation| relation.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_relation_reads_its_own_name() {
        for relation in [
            AuthorityRelation::Related,
            AuthorityRelation::Broader,
            AuthorityRelation::Narrower,
        ] {
            assert_eq!(
                AuthorityRelation::from_name(relation.name()),
                Some(relation)
            );
        }
        assert_eq!(AuthorityRelation::from_name("earlier"), None);
    }
}
