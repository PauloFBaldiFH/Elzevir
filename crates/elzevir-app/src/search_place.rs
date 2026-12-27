// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a search looks for Items: one branch, a group of branches, or everywhere
//! (docs/specs/opac/branches.md, items 5 to 9).
//!
//! An address says it with one filter, `f=place:3`, `f=place:g2` or `f=place:all`. The
//! index knows neither the groups nor the choice of the library, so [`placed`] writes the
//! branches the filter stands for before the index is asked.

use elzevir_domain::catalog::BranchId;
use elzevir_domain::opac_policy::ItemPlace;

use crate::branch_groups::{BranchGroupId, StoredGroup};
use crate::catalog::CodeLists;
use crate::search::{Facet, Filter};

/// The value of an address that asks for every branch.
const EVERYWHERE: &str = "all";
/// Stands before the branch an Item belongs to, as the index is asked.
pub const BELONGS: &str = "home:";
/// Stands before the branch an Item is at now, as the index is asked.
pub const IS_NOW: &str = "now:";

/// Where to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchPlace {
    /// Every branch, said on purpose.
    Everywhere,
    /// One branch.
    Branch(BranchId),
    /// The branches of a group.
    Group(BranchGroupId),
}

impl SearchPlace {
    /// The place `value` names in an address.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value == EVERYWHERE {
            return Some(Self::Everywhere);
        }
        match value.strip_prefix('g') {
            Some(group) => group.parse().ok().map(|id| Self::Group(BranchGroupId(id))),
            None => value.parse().ok().map(|id| Self::Branch(BranchId(id))),
        }
    }

    /// The filter an address carries for it.
    #[must_use]
    pub fn filter(self) -> Filter {
        Filter {
            facet: Facet::Place,
            value: match self {
                Self::Everywhere => EVERYWHERE.to_owned(),
                Self::Branch(branch) => branch.0.to_string(),
                Self::Group(group) => format!("g{}", group.0),
            },
        }
    }

    /// The place `filters` name, the last one winning. One that cannot be read is `Err`: it
    /// narrows to nothing instead of being ignored.
    #[must_use]
    pub fn of(filters: &[Filter]) -> Option<Result<Self, ()>> {
        filters
            .iter()
            .rev()
            .find(|filter| filter.facet == Facet::Place)
            .map(|filter| Self::parse(&filter.value).ok_or(()))
    }

    /// Its name, while it is on record; `None` for every branch too.
    #[must_use]
    pub fn name(self, codes: &CodeLists) -> Option<&str> {
        match self {
            Self::Everywhere => None,
            Self::Branch(branch) => (codes.branches.iter())
                .find(|entry| entry.id == branch)
                .map(|entry| entry.name.as_str()),
            Self::Group(group) => group_of(group, codes).map(|group| group.content.name.as_str()),
        }
    }

    /// Its branches; none when it is not on record any more.
    fn branches(self, codes: &CodeLists) -> &[BranchId] {
        match self {
            Self::Everywhere | Self::Branch(_) => &[],
            Self::Group(group) => {
                group_of(group, codes).map_or(&[], |group| group.content.branches.as_slice())
            }
        }
    }
}

fn group_of(group: BranchGroupId, codes: &CodeLists) -> Option<&StoredGroup> {
    codes.groups.iter().find(|stored| stored.id == group)
}

/// `filters` as the index is asked: the place becomes its branches, each where the library
/// chose to look `by`. A place that is not on record any more finds nothing.
///
/// Koha: `C4::Search::buildQuery`, with `SearchLimitLibrary` and `multibranchlimit`
#[must_use]
pub fn placed(filters: &[Filter], codes: &CodeLists, by: ItemPlace) -> Vec<Filter> {
    let mut asked: Vec<Filter> = filters
        .iter()
        .filter(|filter| filter.facet != Facet::Place)
        .cloned()
        .collect();
    let place = match SearchPlace::of(filters) {
        None | Some(Ok(SearchPlace::Everywhere)) => return asked,
        Some(place) => place,
    };
    let one = match place {
        Ok(SearchPlace::Branch(branch)) => Some(branch),
        _ => None,
    };
    let group = place.map_or(&[][..], |place| place.branches(codes));
    let before = asked.len();
    for branch in one.iter().chain(group) {
        for (side, counts) in [(BELONGS, by.home()), (IS_NOW, by.holding())] {
            if counts {
                asked.push(Filter {
                    facet: Facet::Place,
                    value: format!("{side}{}", branch.0),
                });
            }
        }
    }
    if asked.len() == before {
        asked.push(Filter {
            facet: Facet::Place,
            value: String::new(),
        });
    }
    asked
}

/// The branches a [`placed`] `value` stands for: the one of where the Item belongs, or the
/// one of where it is.
#[must_use]
pub fn side(value: &str) -> Option<(ItemPlace, &str)> {
    value
        .strip_prefix(BELONGS)
        .map(|branch| (ItemPlace::Home, branch))
        .or_else(|| {
            value
                .strip_prefix(IS_NOW)
                .map(|branch| (ItemPlace::Holding, branch))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::branch_groups::GroupContent;

    fn codes() -> CodeLists {
        CodeLists {
            groups: vec![StoredGroup {
                id: BranchGroupId(2),
                content: GroupContent {
                    name: "Downtown".to_owned(),
                    holds: false,
                    returns: false,
                    public_search: true,
                    staff_search: false,
                    patrons_seen: false,
                    items_changed: false,
                    branches: vec![BranchId(1), BranchId(3)],
                },
            }],
            ..CodeLists::default()
        }
    }

    fn asked(value: &str, by: ItemPlace) -> Vec<String> {
        let filters = Filter::parse([("place", value), ("language", "por")]);
        placed(&filters, &codes(), by)
            .into_iter()
            .map(|filter| format!("{}={}", filter.facet.name(), filter.value))
            .collect()
    }

    #[test]
    fn a_place_becomes_its_branches_where_the_library_looks() {
        assert_eq!(
            asked("3", ItemPlace::Home),
            ["language=por", "place=home:3"]
        );
        assert_eq!(
            asked("g2", ItemPlace::Holding),
            ["language=por", "place=now:1", "place=now:3"]
        );
        assert_eq!(
            asked("3", ItemPlace::Both),
            ["language=por", "place=home:3", "place=now:3"]
        );
        assert_eq!(asked("all", ItemPlace::Both), ["language=por"]);
    }

    #[test]
    fn a_place_not_on_record_finds_nothing_instead_of_everything() {
        for gone in ["g9", "x", "home:3"] {
            assert_eq!(asked(gone, ItemPlace::Home), ["language=por", "place="]);
        }
    }

    #[test]
    fn an_address_says_the_place_and_the_last_one_wins() {
        for place in [
            SearchPlace::Everywhere,
            SearchPlace::Branch(BranchId(3)),
            SearchPlace::Group(BranchGroupId(2)),
        ] {
            assert_eq!(SearchPlace::parse(&place.filter().value), Some(place));
        }
        let filters = Filter::parse([("place", "1"), ("place", "g2")]);
        let last = SearchPlace::of(&filters).unwrap().unwrap();
        assert_eq!(last.name(&codes()), Some("Downtown"));
        assert!(SearchPlace::of(&[]).is_none());
    }
}
