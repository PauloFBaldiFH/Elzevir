// SPDX-License-Identifier: GPL-3.0-or-later
//! Automatic profile selection uses the owning branch, even for items on loan.

use super::Profile;
use std::collections::BTreeMap;

/// A single automatic destination, encoded as a stable form value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Explicit selection only.
    Manual,
    /// Library fallback.
    Library,
    /// All collections in this branch.
    Branch(i64),
    /// A collection belonging to the given branch.
    Collection(i64, i64),
}

impl Scope {
    /// Read a canonical destination. Reject aliases so equality is unambiguous.
    #[must_use]
    pub fn parse(key: &str) -> Option<Self> {
        let id = |s: &str| {
            s.parse::<i64>()
                .ok()
                .filter(|n| *n > 0 && n.to_string() == s)
        };
        match key {
            "" => Some(Self::Manual),
            "*" => Some(Self::Library),
            _ => match key.split_once('/') {
                Some((home, collection)) => Some(Self::Collection(id(home)?, id(collection)?)),
                None => Some(Self::Branch(id(key)?)),
            },
        }
    }
}

/// Resolve against a snapshot of saved profiles. Never infer a default from name order.
#[must_use]
pub fn automatic_profile<'a>(
    profiles: &'a BTreeMap<String, Profile>,
    home: &str,
    collection: &str,
) -> Option<(&'a String, &'a Profile)> {
    let home = home.parse::<i64>().ok();
    let collection = collection.parse::<i64>().ok();
    let find = |scope| {
        profiles
            .iter()
            .find(|(_, p)| Scope::parse(&p.scope) == Some(scope))
    };
    home.and_then(|h| {
        collection
            .and_then(|c| find(Scope::Collection(h, c)))
            .or_else(|| find(Scope::Branch(h)))
    })
    .or_else(|| find(Scope::Library))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_specific_scope_wins_independently_of_name_order() {
        let mut profiles = BTreeMap::new();
        for (name, scope) in [("A", ""), ("B", "*"), ("C", "2"), ("D", "2/8")] {
            profiles.insert(
                name.to_owned(),
                Profile {
                    scope: scope.into(),
                    ..Profile::default()
                },
            );
        }
        for (home, collection, want) in [
            ("2", "8", "D"),
            ("2", "", "C"),
            ("2", "9", "C"),
            ("1", "8", "B"),
            ("", "", "B"),
        ] {
            assert_eq!(
                automatic_profile(&profiles, home, collection).unwrap().0,
                want
            );
        }
        profiles.remove("B");
        assert!(automatic_profile(&profiles, "1", "8").is_none());
        for bad in ["01", "0", "2/0", "1//3", "2/+3", "*/*"] {
            assert!(Scope::parse(bad).is_none());
        }
    }
}
