// SPDX-License-Identifier: GPL-3.0-or-later
//! The shelf an Item stands on, as a reader walks along it
//! (docs/specs/opac/next-shelf.md): its neighbors by call number, in the order the shelf
//! has, and how far the shelf goes.

use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, ItemId, SublocationId};
use elzevir_domain::shelf_order::{Placement, ShelfMark, ShelfScheme};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// Titles shown on each side of the Item (item 4).
pub const EACH_SIDE: usize = 6;

/// Titles read on each side: some may be hidden from the public.
const READ_EACH_SIDE: usize = 60;

/// A part of the choice about the next shelf (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShelfPart {
    /// The OPAC offers the next shelf.
    Shown,
    /// It stays within the Item's home branch.
    Branch,
    /// It stays within the Item's shelving location.
    Location,
    /// It stays within the Item's collection.
    Collection,
}

impl ShelfPart {
    /// Every part, in the order the screen offers them.
    pub const ALL: [Self; 4] = [Self::Shown, Self::Branch, Self::Location, Self::Collection];

    /// Its name in the choice registry and in the database.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shown => "shown",
            Self::Branch => "branch",
            Self::Location => "location",
            Self::Collection => "collection",
        }
    }

    const fn bit(self) -> u8 {
        match self {
            Self::Shown => 1,
            Self::Branch => 2,
            Self::Location => 4,
            Self::Collection => 8,
        }
    }
}

/// Whether the OPAC offers the next shelf, and what a shelf is.
///
/// Koha: `OPACShelfBrowser`, `ShelfBrowserUsesHomeBranch`, `ShelfBrowserUsesLocation` and
/// `ShelfBrowserUsesCcode`, all on in a new Koha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NextShelf(u8);

impl Default for NextShelf {
    fn default() -> Self {
        Self::ALL
    }
}

impl NextShelf {
    /// Every part on, as in a new Koha.
    pub const ALL: Self = Self(
        ShelfPart::Shown.bit()
            | ShelfPart::Branch.bit()
            | ShelfPart::Location.bit()
            | ShelfPart::Collection.bit(),
    );

    /// The choice with `parts`.
    #[must_use]
    pub fn of(parts: impl IntoIterator<Item = ShelfPart>) -> Self {
        Self(parts.into_iter().fold(0, |set, part| set | part.bit()))
    }

    /// Whether it has `part`.
    #[must_use]
    pub const fn has(self, part: ShelfPart) -> bool {
        self.0 & part.bit() != 0
    }

    /// The names of its parts, joined by commas, as the database keeps them.
    #[must_use]
    pub fn as_text(self) -> String {
        ShelfPart::ALL
            .into_iter()
            .filter(|part| self.has(*part))
            .map(ShelfPart::name)
            .collect::<Vec<_>>()
            .join(",")
    }

    /// The choice written as `text`; `None` when it names something else.
    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        text.split(',')
            .filter(|name| !name.is_empty())
            .map(|name| ShelfPart::ALL.into_iter().find(|part| part.name() == name))
            .collect::<Option<Vec<_>>>()
            .map(Self::of)
    }
}

/// An Item with a call number and where it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandingItem {
    /// The Item.
    pub item: ItemId,
    /// Its Instance.
    pub instance: InstanceId,
    /// Its call number.
    pub number: String,
    /// Its home branch.
    pub branch: BranchId,
    /// Its shelving location.
    pub location: Option<SublocationId>,
    /// Its collection.
    pub collection: Option<CollectionId>,
}

/// The shelf around an Item: the Items next to it, each title once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfAround {
    /// The Item in the middle.
    pub here: StandingItem,
    /// Those before it, in the shelf's order: the last is the nearest.
    pub before: Vec<StandingItem>,
    /// Those after it, in the shelf's order: the first is the nearest.
    pub after: Vec<StandingItem>,
}

/// The shelf could not be read.
#[derive(Debug, thiserror::Error)]
#[error("the shelf could not be read")]
pub struct ShelfReadError(#[source] pub Box<dyn std::error::Error + Send + Sync>);

/// Reads the shelves the public walks along.
pub trait PublicShelves: Send + Sync {
    /// The shelf around `item`, as far as `extent` goes, in the order [`shelf_scheme`]
    /// gives, as the Items stand on `today` (course-reserves.md, item 23), without the Items the public does not see, the lost and the withdrawn. `None`
    /// when the public does not see `item`, or it has no call number.
    ///
    /// # Errors
    ///
    /// When the database cannot be read.
    fn around(
        &self,
        item: ItemId,
        extent: NextShelf,
        library: ShelfScheme,
        today: Date,
    ) -> Result<Option<ShelfAround>, ShelfReadError>;
}

/// The rule that orders the shelf where `number` stands: the one the library's call number
/// layout names, when it reads the number, or else the first that does (item 3).
#[must_use]
pub fn shelf_scheme(number: &str, library: ShelfScheme) -> ShelfScheme {
    [
        library,
        ShelfScheme::Dewey,
        ShelfScheme::Udc,
        ShelfScheme::LibraryOfCongress,
    ]
    .into_iter()
    .find(|scheme| {
        ShelfMark::read(number, *scheme).is_some_and(|mark| mark.placement() == Placement::ByScheme)
    })
    .unwrap_or(ShelfScheme::Other)
}

/// The nearest Items on each side of `here` among `shelf`, given in any order. Copies of a
/// title that stand on both sides, or in a row, are one title: the nearest copy.
#[must_use]
pub fn around(here: StandingItem, shelf: Vec<StandingItem>, library: ShelfScheme) -> ShelfAround {
    let scheme = shelf_scheme(&here.number, library);
    let place = |item: &StandingItem| ShelfMark::read(&item.number, scheme).map(|m| (m, item.item));
    let middle = place(&here);
    let mut marked: Vec<_> = shelf
        .into_iter()
        .filter(|item| item.instance != here.instance)
        .filter_map(|item| place(&item).map(|at| (at, item)))
        .collect();
    marked.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let split = marked.partition_point(|(at, _)| Some(at) < middle.as_ref());
    let after = nearest(marked.split_off(split).into_iter());
    let mut before = nearest(marked.into_iter().rev());
    before.reverse();
    ShelfAround {
        here,
        before,
        after,
    }
}

/// The first Items of `side`, which starts at the nearest, each title once.
fn nearest<P>(side: impl Iterator<Item = (P, StandingItem)>) -> Vec<StandingItem> {
    let mut kept: Vec<StandingItem> = Vec::new();
    for (_, item) in side {
        if kept.len() >= READ_EACH_SIDE {
            break;
        }
        if !kept.iter().any(|one| one.instance == item.instance) {
            kept.push(item);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing(item: i64, instance: i64, number: &str) -> StandingItem {
        StandingItem {
            item: ItemId(item),
            instance: InstanceId(instance),
            number: number.to_owned(),
            branch: BranchId(1),
            location: None,
            collection: None,
        }
    }

    fn walk(shelf: &[(i64, i64, &str)]) -> (Vec<i64>, Vec<i64>) {
        let here = standing(100, 100, "869.3 M");
        let shelf = shelf
            .iter()
            .map(|(item, instance, number)| standing(*item, *instance, number))
            .collect();
        let found = around(here, shelf, ShelfScheme::Dewey);
        let items = |side: Vec<StandingItem>| side.into_iter().map(|one| one.item.0).collect();
        (items(found.before), items(found.after))
    }

    #[test]
    fn the_neighbors_come_in_the_order_of_the_shelf() {
        let shelf = [
            (1, 1, "870 A"),
            (2, 2, "869.1 Z"),
            (3, 3, "869.3 A"),
            (4, 4, "869.3 N"),
            // Not a number of the rule: after every one that is.
            (5, 5, "9 B"),
        ];
        assert_eq!(walk(&shelf), (vec![2, 3], vec![4, 1, 5]));
        assert_eq!(walk(&[]), (vec![], vec![]));
    }

    #[test]
    fn a_title_is_there_once_and_the_item_is_not_its_own_neighbor() {
        let shelf = [
            (1, 1, "869.3 A"),
            (2, 1, "869.3 B"),
            (3, 100, "869.3 M"),
            (4, 2, "869.3 N"),
            (5, 2, "869.3 O"),
            // The very same number: after, by its identifier.
            (101, 3, "869.3 M"),
        ];
        assert_eq!(walk(&shelf), (vec![2], vec![101, 4]));
    }

    #[test]
    fn the_shelf_is_ordered_by_the_library_s_rule_when_it_reads_the_number() {
        let read = |number| shelf_scheme(number, ShelfScheme::Other);
        assert_eq!(read("869.3 A848d"), ShelfScheme::Dewey);
        assert_eq!(read("(?)"), ShelfScheme::Other);
        assert_eq!(
            shelf_scheme("869.3 A848d", ShelfScheme::Udc),
            ShelfScheme::Udc
        );
    }

    #[test]
    fn the_choice_is_written_by_the_names_of_its_parts() {
        assert_eq!(
            NextShelf::default().as_text(),
            "shown,branch,location,collection"
        );
        let some = NextShelf::of([ShelfPart::Shown, ShelfPart::Location]);
        assert_eq!(some.as_text(), "shown,location");
        assert_eq!(NextShelf::from_text("location,shown"), Some(some));
        assert_eq!(NextShelf::from_text(""), Some(NextShelf::of([])));
        assert_eq!(NextShelf::from_text("shown,floor"), None);
        assert!(!some.has(ShelfPart::Branch));
    }
}
