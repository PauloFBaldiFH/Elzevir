// SPDX-License-Identifier: GPL-3.0-or-later
//! Items the staff take to another place for some days
//! (docs/specs/catalog/temporary-places.md): what is asked, what each Item answers, and the
//! list of those that are away.

use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, SublocationId};
use elzevir_domain::course_rule::CourseDays;
use elzevir_domain::temporary_place::{TemporaryPlace, TemporaryPlaceId, reason};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::item_list::{ListRefusal, MAX_LIST};

/// How many Items the page lists at once (item 9).
pub const PLACES_PAGE_SIZE: usize = 50;

/// A change of where Items are for some days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporaryPlaceCommand {
    /// Takes Items somewhere (item 8).
    Take(TakenItems),
    /// Gives these places another last day, or none (item 10).
    SetLastDay {
        /// The places, by number.
        places: Vec<i64>,
        /// The last day.
        last: Option<Date>,
    },
    /// Gives their Items back to their own places from today on (item 10).
    End {
        /// The places, by number.
        places: Vec<i64>,
    },
    /// Says that the Item is back on its shelf (item 11).
    PutBack(ItemId),
}

/// Items taken to one place, for one reason and the same days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenItems {
    /// The Items, each once.
    pub items: Vec<ItemId>,
    /// Where to.
    pub location: SublocationId,
    /// Why, in words.
    pub reason: String,
    /// The first day.
    pub first: Date,
    /// The last one; `None` until somebody ends it.
    pub last: Option<Date>,
}

/// Why nothing was done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporaryPlaceRefusal {
    /// The list is empty or too long.
    #[error(transparent)]
    List(ListRefusal),
    /// The reason says nothing or is too long.
    #[error("the reason must have 1 to 200 characters")]
    Reason,
    /// The days end before they begin, or begin or end in the past.
    #[error("the days must begin today or later and not end before they begin")]
    Days,
    /// The location is not there.
    #[error("the location does not exist")]
    UnknownLocation,
    /// The account changes only some fields of Items, and the location is not one of them.
    #[error("this account does not change the location of Items")]
    NotForAccount,
}

/// What came of one Item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporaryPlaceResult {
    /// It was taken.
    Taken,
    /// Its last day changed.
    Changed,
    /// It goes back to its own place.
    Ended,
    /// It is back on its shelf.
    PutBack,
    /// It is not there any more.
    Gone,
    /// It is of a branch outside the account's reach.
    OutOfReach,
    /// The location is not of its home branch.
    OfAnotherBranch,
    /// It is lost or withdrawn: nobody can take it.
    OutOfUse,
    /// Its own place is that one already.
    SamePlace,
    /// It is, or will be, somewhere else on those days.
    InTheWay {
        /// The name of that place.
        location: String,
        /// Its first day.
        first: Date,
        /// Its last one.
        last: Option<Date>,
    },
}

impl TemporaryPlaceResult {
    /// Whether something was written.
    #[must_use]
    pub const fn is_done(&self) -> bool {
        matches!(
            self,
            Self::Taken | Self::Changed | Self::Ended | Self::PutBack
        )
    }
}

/// An Item with what came of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporaryPlaceOutcome {
    /// The Item.
    pub item: ItemId,
    /// Its Instance; `None` when it is gone.
    pub instance: Option<InstanceId>,
    /// Its barcode, or its number.
    pub label: String,
    /// What came of it.
    pub result: TemporaryPlaceResult,
}

impl TakenItems {
    /// What is asked, checked before the Items are looked at (items 1 and 8 and edge cases 1
    /// and 2): the days, and the Items each once.
    ///
    /// # Errors
    ///
    /// [`TemporaryPlaceRefusal`], for the first thing that is wrong.
    pub fn checked(&self, today: Date) -> Result<(Vec<ItemId>, CourseDays), TemporaryPlaceRefusal> {
        let mut items = self.items.clone();
        let mut seen = std::collections::BTreeSet::new();
        items.retain(|item| seen.insert(item.0));
        if items.is_empty() {
            return Err(TemporaryPlaceRefusal::List(ListRefusal::Empty));
        }
        if items.len() > MAX_LIST {
            return Err(TemporaryPlaceRefusal::List(ListRefusal::TooMany {
                count: items.len(),
                max: MAX_LIST,
            }));
        }
        if reason(&self.reason).is_none() {
            return Err(TemporaryPlaceRefusal::Reason);
        }
        let days = CourseDays::new(self.first, self.last)
            .filter(|days| days.first() >= today)
            .ok_or(TemporaryPlaceRefusal::Days)?;
        Ok((items, days))
    }
}

/// Which Items the page lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlacesAsked {
    /// Those that are away or will be (item 9).
    #[default]
    Away,
    /// Those whose place ended and that nobody said are back (item 11).
    ToPutBack,
}

/// An Item in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedPlace {
    /// The Item.
    pub item: ItemId,
    /// Its Instance.
    pub instance: InstanceId,
    /// Its barcode.
    pub barcode: Option<String>,
    /// Its title.
    pub title: String,
    /// Its call number.
    pub call_number: Option<String>,
    /// The name of its home branch.
    pub branch: String,
    /// Where it is, and why and until when.
    pub place: TemporaryPlace,
    /// The name of that place.
    pub at: String,
    /// The name of where it goes back to; `None` without a location.
    pub goes: Option<String>,
    /// Whether it is on loan.
    pub on_loan: bool,
}

/// Which places to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacesWanted {
    /// Away, or to put back.
    pub asked: PlacesAsked,
    /// The day.
    pub today: Date,
    /// The home branch of the Items; `None` for every one.
    pub branch: Option<BranchId>,
    /// Only those of this location, for this reason.
    pub of: Option<(SublocationId, String)>,
}

/// The Items taken to one location for one reason (item 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceGroup {
    /// The location.
    pub location: SublocationId,
    /// Its name.
    pub at: String,
    /// The reason.
    pub reason: String,
    /// How many Items.
    pub count: usize,
}

/// A page of the list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlacesPage {
    /// How many there are.
    pub total: usize,
    /// Those of the page.
    pub items: Vec<ListedPlace>,
    /// Every location and reason of the branch, whatever the one asked for.
    pub groups: Vec<PlaceGroup>,
}

/// What a check-in says of an Item with a temporary place (item 11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceReturn {
    /// The name of the place it is taken to, or was.
    pub at: String,
    /// Why.
    pub reason: String,
    /// Its last day.
    pub last: Option<Date>,
    /// The name of the place it goes to now; `None` without a location.
    pub goes: Option<String>,
    /// Whether the days ended and it goes back.
    pub went_back: bool,
}

/// The numbers of `places`.
#[must_use]
pub fn numbers(places: &[TemporaryPlaceId]) -> Vec<i64> {
    places.iter().map(|place| place.0).collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn asked() -> TakenItems {
        TakenItems {
            items: vec![ItemId(2), ItemId(1), ItemId(2)],
            location: SublocationId(9),
            reason: "Conserto".to_owned(),
            first: date(2026, 10, 1),
            last: Some(date(2026, 10, 31)),
        }
    }

    #[test]
    fn each_item_is_taken_once_from_today_on() {
        let today = date(2026, 10, 1);
        let (items, days) = asked().checked(today).unwrap();
        assert_eq!(items, [ItemId(2), ItemId(1)]);
        assert_eq!(days.last(), Some(date(2026, 10, 31)));
        let refused = |change: fn(&mut TakenItems)| {
            let mut asked = asked();
            change(&mut asked);
            asked.checked(today).unwrap_err()
        };
        assert_eq!(
            refused(|asked| asked.items.clear()),
            TemporaryPlaceRefusal::List(ListRefusal::Empty)
        );
        assert_eq!(
            refused(|asked| asked.reason = "  ".to_owned()),
            TemporaryPlaceRefusal::Reason
        );
        assert_eq!(
            refused(|asked| asked.last = Some(date(2026, 9, 30))),
            TemporaryPlaceRefusal::Days
        );
        assert_eq!(
            refused(|asked| asked.first = date(2026, 9, 30)),
            TemporaryPlaceRefusal::Days
        );
    }
}
