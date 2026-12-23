// SPDX-License-Identifier: GPL-3.0-or-later
//! The ages a patron category goes from and to
//! (docs/specs/circulation/category-ages.md, items 1 to 6).
//!
//! Koha: `Koha::Patron::is_valid_age` and the `dateofbirthrequired` and `upperagelimit` of
//! a category.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patron::{PatronCategoryId, age_on};

/// The greatest age a category may name.
pub const MAX_AGE: u32 = 150;

/// From which age to which a category goes, both included.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgeRange {
    /// The least age; none without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u32>,
    /// The greatest age; none without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<u32>,
}

/// The side of the ages someone is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgeSide {
    /// Under the least age.
    Under,
    /// Over the greatest age.
    Over,
}

/// Someone whose age is not one of the category's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideAges {
    /// Their age, in whole years.
    pub age: u32,
    /// Which side they are on.
    pub side: AgeSide,
    /// The ages of the category.
    pub range: AgeRange,
}

impl AgeRange {
    /// Whether the category names no age.
    #[must_use]
    pub const fn is_open(self) -> bool {
        self.from.is_none() && self.to.is_none()
    }

    /// The side `age` is on, or `None` when it is one of the category's.
    #[must_use]
    pub fn side(self, age: u32) -> Option<AgeSide> {
        if self.to.is_some_and(|to| age > to) {
            Some(AgeSide::Over)
        } else if self.from.is_some_and(|from| age < from) {
            Some(AgeSide::Under)
        } else {
            None
        }
    }

    /// Whether who was born on `born` is outside the ages on `day`; nobody is without a
    /// date of birth (item 7).
    #[must_use]
    pub fn outside(self, born: Option<Date>, day: Date) -> Option<OutsideAges> {
        let age = age_on(born?, day);
        self.side(age).map(|side| OutsideAges {
            age,
            side,
            range: self,
        })
    }
}

/// The ages of a category and where who grows past them goes (item 1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryAges {
    /// The ages.
    #[serde(default)]
    pub range: AgeRange,
    /// The category of who is over the greatest age; none proposes nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<PatronCategoryId>,
}

/// Why the ages of a category cannot be kept (item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum BadCategoryAges {
    /// An age over [`MAX_AGE`].
    #[error("an age goes from 0 to {MAX_AGE}")]
    Age,
    /// The least age is above the greatest.
    #[error("the least age is above the greatest")]
    Order,
    /// A next category without the greatest age that leads to it.
    #[error("the next category needs a greatest age")]
    NextWithoutLimit,
    /// The category itself, or the one registrations wait in.
    #[error("this category cannot come next")]
    Next,
}

impl CategoryAges {
    /// The ages of `category` as they are kept: a least age of zero is none (edge case 3).
    ///
    /// # Errors
    /// [`BadCategoryAges`] for the first limit passed.
    pub fn checked(self, category: PatronCategoryId) -> Result<Self, BadCategoryAges> {
        let AgeRange { from, to } = self.range;
        let from = from.filter(|from| *from > 0);
        if from.max(to).is_some_and(|age| age > MAX_AGE) {
            return Err(BadCategoryAges::Age);
        }
        if let (Some(from), Some(to)) = (from, to)
            && from > to
        {
            return Err(BadCategoryAges::Order);
        }
        if self.next.is_some() && to.is_none() {
            return Err(BadCategoryAges::NextWithoutLimit);
        }
        if self.next == Some(category) {
            return Err(BadCategoryAges::Next);
        }
        Ok(Self {
            range: AgeRange { from, to },
            next: self.next,
        })
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    const CHILD: PatronCategoryId = PatronCategoryId(1);
    const YOUTH: PatronCategoryId = PatronCategoryId(2);

    const fn range(from: Option<u32>, to: Option<u32>) -> AgeRange {
        AgeRange { from, to }
    }

    /// Edge cases 1 and 2, and Koha's `t/db_dependent/Koha/Patron.t`, `is_valid_age`: both
    /// ends are of the category.
    #[test]
    fn a_birthday_takes_the_patron_out() {
        let child = range(None, Some(12));
        let born = Some(date(2014, 5, 10));
        assert_eq!(child.outside(born, date(2027, 5, 9)), None);
        assert_eq!(
            child.outside(born, date(2027, 5, 10)),
            Some(OutsideAges {
                age: 13,
                side: AgeSide::Over,
                range: child,
            })
        );
        let leap = Some(date(2012, 2, 29));
        assert_eq!(child.outside(leap, date(2025, 2, 28)), None);
        assert!(child.outside(leap, date(2025, 3, 1)).is_some());

        let youth = range(Some(13), Some(17));
        for (age, side) in [
            (12, Some(AgeSide::Under)),
            (13, None),
            (17, None),
            (18, Some(AgeSide::Over)),
        ] {
            assert_eq!(youth.side(age), side, "{age}");
        }
    }

    #[test]
    fn nothing_is_outside_without_ages_or_a_date_of_birth() {
        assert!(range(None, None).is_open());
        assert_eq!(
            range(None, None).outside(Some(date(1900, 1, 1)), date(2026, 1, 1)),
            None
        );
        assert_eq!(range(Some(18), None).outside(None, date(2026, 1, 1)), None);
    }

    #[test]
    fn what_is_kept_has_its_limits() {
        let ages = |from, to, next| CategoryAges {
            range: range(from, to),
            next,
        };
        for (asked, kept) in [
            (
                ages(Some(0), Some(12), Some(YOUTH)),
                Ok(ages(None, Some(12), Some(YOUTH))),
            ),
            (ages(Some(18), None, None), Ok(ages(Some(18), None, None))),
            (
                ages(Some(12), Some(12), None),
                Ok(ages(Some(12), Some(12), None)),
            ),
            (ages(None, Some(151), None), Err(BadCategoryAges::Age)),
            (ages(Some(151), None, None), Err(BadCategoryAges::Age)),
            (ages(Some(13), Some(12), None), Err(BadCategoryAges::Order)),
            (
                ages(Some(13), None, Some(YOUTH)),
                Err(BadCategoryAges::NextWithoutLimit),
            ),
            (
                ages(None, Some(12), Some(CHILD)),
                Err(BadCategoryAges::Next),
            ),
        ] {
            assert_eq!(asked.checked(CHILD), kept);
        }
    }
}
