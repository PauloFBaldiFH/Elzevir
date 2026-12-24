// SPDX-License-Identifier: GPL-3.0-or-later
//! Advisory checks for shared call numbers and the neighbors of a call number on the
//! shelf. Never allocate a shelf position.

use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::shelf_order::{Placement, ShelfMark, ShelfScheme};
use serde::{Deserialize, Serialize};

/// Where another Item could share this mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShelfArea {
    /// All home branches.
    Library,
    /// The owning branch.
    #[default]
    Branch,
    /// One collection within the owning branch.
    Collection,
    /// Local policy allows arbitrary sharing.
    Off,
}

/// One distinct comparison, after discarding irrelevant location fields.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShelfProbe {
    /// Generated call number.
    pub number: String,
    /// None for library-wide comparison.
    pub branch: Option<i64>,
    /// Whether to compare the collection, including an unassigned collection.
    pub within_collection: bool,
    /// None for an unassigned collection.
    pub collection: Option<i64>,
}

impl ShelfProbe {
    /// The area `number` is compared in for an Item of `branch` and `collection`, or `None`
    /// when the policy allows sharing.
    #[must_use]
    pub fn of(area: ShelfArea, number: &str, branch: i64, collection: Option<i64>) -> Option<Self> {
        let within_collection = area == ShelfArea::Collection;
        Some(Self {
            number: number.trim_matches(' ').to_ascii_uppercase(),
            branch: match area {
                ShelfArea::Off => return None,
                ShelfArea::Library => None,
                ShelfArea::Branch | ShelfArea::Collection => Some(branch),
            },
            within_collection,
            collection: collection.filter(|_| within_collection),
        })
    }
}

/// Why a different Instance deserves review.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShelfKind {
    /// Another Instance of the same Work.
    Instance,
    /// Different Works linked to the same primary agent.
    Agent,
    /// Other Works, including unknown agents.
    Work,
}

/// Count and one representative per kind. Copies do not inflate the count.
#[derive(Clone, Debug, Serialize)]
pub struct ShelfMatch {
    /// Relationship to the current Instance.
    pub kind: ShelfKind,
    /// Distinct other Instances.
    pub count: i64,
    /// Example Instance identifier.
    pub instance: i64,
    /// Title proper.
    pub title: String,
    /// Edition statement if known.
    pub edition: Option<String>,
}

/// Which shelf to look at, and for which call number (call-number.md, section 22).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShelfQuery {
    /// The call number and the area of the profile.
    pub area: ShelfProbe,
    /// The rule the shelf is ordered by.
    pub scheme: ShelfScheme,
    /// The saved Item the call number is for, which is not its own neighbor.
    pub item: Option<ItemId>,
}

/// An Item standing on the shelf.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShelfItem {
    /// The Item.
    pub item: ItemId,
    /// Its Instance.
    pub instance: InstanceId,
    /// Its call number.
    pub number: String,
    /// Title proper of the Instance.
    pub title: String,
}

/// Where a call number stands among the saved Items of an area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfPlace {
    /// The call number does not read by the scheme, or the scheme has no known order.
    Unknown,
    /// Between two Items.
    Between {
        /// The Item right before it, or `None` when it is the first. Items with the very
        /// same call number come before.
        before: Option<ShelfItem>,
        /// The Item right after it, or `None` when it is the last.
        after: Option<ShelfItem>,
        /// Items of the area left out because their call number does not read by the
        /// scheme.
        unread: u64,
    },
}

/// Finds the neighbors of a call number among Items offered in any order.
#[derive(Clone, Debug)]
pub struct Neighbors {
    candidate: ShelfMark,
    scheme: ShelfScheme,
    before: Option<(ShelfMark, ItemId)>,
    after: Option<(ShelfMark, ItemId)>,
    unread: u64,
}

impl Neighbors {
    /// Starts the search, or `None` when `number` has no certain place on the shelf.
    #[must_use]
    pub fn of(number: &str, scheme: ShelfScheme) -> Option<Self> {
        let candidate = ShelfMark::read(number, scheme)
            .filter(|mark| mark.placement() == Placement::ByScheme)?;
        Some(Self {
            candidate,
            scheme,
            before: None,
            after: None,
            unread: 0,
        })
    }

    /// Offers an Item of the shelf. A blank call number has no place and does not count.
    pub fn offer(&mut self, item: ItemId, number: &str) {
        let Some(mark) = ShelfMark::read(number, self.scheme) else {
            return;
        };
        if mark.placement() == Placement::AsWritten {
            self.unread += 1;
            return;
        }
        let precedes = mark <= self.candidate;
        let place = if precedes {
            &mut self.before
        } else {
            &mut self.after
        };
        let found = (mark, item);
        // Items that share a call number stand by their identifier.
        let nearer = place.as_ref().is_none_or(|kept| {
            if precedes {
                found > *kept
            } else {
                found < *kept
            }
        });
        if nearer {
            *place = Some(found);
        }
    }

    /// The Item right before, the one right after, and how many did not read.
    #[must_use]
    pub fn found(&self) -> (Option<ItemId>, Option<ItemId>, u64) {
        let item = |place: &Option<(ShelfMark, ItemId)>| place.as_ref().map(|(_, item)| *item);
        (item(&self.before), item(&self.after), self.unread)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn neighbors(number: &str, shelf: &[&str]) -> Option<(Option<i64>, Option<i64>, u64)> {
        let mut search = Neighbors::of(number, ShelfScheme::Dewey)?;
        for (position, text) in (1..).zip(shelf) {
            search.offer(ItemId(position), text);
        }
        let (before, after, unread) = search.found();
        Some((before.map(|item| item.0), after.map(|item| item.0), unread))
    }

    #[test]
    fn a_number_stands_between_its_neighbors() {
        let shelf = [
            "869.3 B1",
            "869.3 A848d v. 10",
            "100 A1",
            "869.3 A848d v. 2",
        ];
        assert_eq!(
            neighbors("869.3 A848d v. 3", &shelf),
            Some((Some(4), Some(2), 0))
        );
        assert_eq!(neighbors("001 A1", &shelf), Some((None, Some(3), 0)));
        assert_eq!(neighbors("999 A1", &shelf), Some((Some(1), None, 0)));
        assert_eq!(neighbors("999 A1", &[]), Some((None, None, 0)));
    }

    #[test]
    fn a_shared_number_comes_right_before() {
        let shelf = ["100 A1", "100 A1", "100 A1", "200 A1"];
        assert_eq!(neighbors("100 A1", &shelf), Some((Some(3), Some(4), 0)));
    }

    #[test]
    fn what_does_not_read_is_counted_and_is_no_neighbor() {
        let shelf = ["100 A1", "82-31 A1", " ", "Estante 4"];
        // "Estante 4" is a word and a number that is no Dewey class.
        assert_eq!(neighbors("200 A1", &shelf), Some((Some(1), None, 2)));
        assert_eq!(neighbors("82-31 A1", &shelf), None);
        assert_eq!(neighbors("", &shelf), None);
        assert!(Neighbors::of("100 A1", ShelfScheme::Other).is_none());
    }

    proptest! {
        #[test]
        fn neighbors_agree_with_the_whole_shelf_in_order(
            shelf in proptest::collection::vec("[0-9]{2,3}(\\.[0-9])? [AB][0-9]{1,2}( v\\. [0-9]{1,2})?", 0..30),
            number in "[0-9]{3} [AB][0-9]{1,2}( v\\. [0-9]{1,2})?",
        ) {
            let texts: Vec<&str> = shelf.iter().map(String::as_str).collect();
            let candidate = ShelfMark::read(&number, ShelfScheme::Dewey).unwrap();
            let mut whole: Vec<(ShelfMark, i64)> = (1..)
                .zip(&texts)
                .filter_map(|(item, text)| Some((ShelfMark::read(text, ShelfScheme::Dewey)?, item)))
                .filter(|(mark, _)| mark.placement() == Placement::ByScheme)
                .collect();
            whole.sort();
            let after = whole.partition_point(|(mark, _)| *mark <= candidate);
            let item = |at: Option<usize>| at.and_then(|at| whole.get(at)).map(|(_, item)| *item);
            let unread = u64::try_from(texts.len() - whole.len()).unwrap();
            prop_assert_eq!(
                neighbors(&number, &texts),
                Some((item(after.checked_sub(1)), item(Some(after)), unread))
            );
        }
    }
}
