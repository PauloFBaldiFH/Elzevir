// SPDX-License-Identifier: GPL-3.0-or-later
//! The place the staff took an Item to for some days
//! (docs/specs/catalog/temporary-places.md; ADR 0039): the Item keeps its own, and the days
//! say which of the two answers.

use jiff::civil::Date;

use crate::catalog::{CollectionId, SublocationId};
use crate::course_rule::{CourseDays, CourseRule};

/// Most characters of the reason.
pub const MAX_REASON_CHARS: usize = 200;

/// Identifies a temporary place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TemporaryPlaceId(pub i64);

/// Where an Item is for some days.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporaryPlace {
    /// Its number.
    pub id: TemporaryPlaceId,
    /// The location.
    pub location: SublocationId,
    /// Why, in the words of the staff.
    pub reason: String,
    /// The days it holds.
    pub days: CourseDays,
    /// Whether the search by location finds the Item there: it was told when the place began,
    /// and is told when it ends (item 14).
    pub in_search: bool,
}

/// The reason as it is kept: without spaces around it. `None` when it says nothing or is
/// too long (item 1).
#[must_use]
pub fn reason(typed: &str) -> Option<&str> {
    let reason = typed.trim();
    (!reason.is_empty() && reason.chars().count() <= MAX_REASON_CHARS).then_some(reason)
}

/// The place that holds on `day` (item 5: there is one at most).
#[must_use]
pub fn holding(taken: &[TemporaryPlace], day: Date) -> Option<&TemporaryPlace> {
    taken.iter().find(|place| place.days.hold_on(day))
}

/// The one of `taken` that meets `days`, which is in the way of another (item 5).
#[must_use]
pub fn in_the_way(taken: &[TemporaryPlace], days: CourseDays) -> Option<&TemporaryPlace> {
    taken.iter().find(|place| place.days.meet(days))
}

/// Where an Item stands on `today`, given its `own` location and collection: where the staff
/// took it, else where a course has it, else its own (items 3 and 4). The Item that a rule
/// of the desk sent to the cart is the caller's to tell: it has nothing in `taken`.
///
/// Koha: `items.location`, which the staff change and change back.
#[must_use]
pub fn place_on(
    own: (Option<SublocationId>, Option<CollectionId>),
    courses: &[CourseRule],
    taken: &[TemporaryPlace],
    today: Date,
) -> (Option<SublocationId>, Option<CollectionId>) {
    let (location, collection) = crate::course_rule::place_on(own, courses, today);
    let location = holding(taken, today).map_or(location, |place| Some(place.location));
    (location, collection)
}

#[cfg(test)]
mod tests {
    use jiff::ToSpan as _;
    use jiff::civil::date;
    use proptest::prelude::*;

    use super::*;
    use crate::course_rule::{CourseChange, OfferingId};

    const OWN: (Option<SublocationId>, Option<CollectionId>) =
        (Some(SublocationId(3)), Some(CollectionId(1)));

    fn taken(location: i64, first: Date, last: Option<Date>) -> TemporaryPlace {
        TemporaryPlace {
            id: TemporaryPlaceId(location),
            location: SublocationId(location),
            reason: "Exposição de outubro".to_owned(),
            days: CourseDays::new(first, last).unwrap(),
            in_search: false,
        }
    }

    #[test]
    fn the_place_given_by_hand_comes_before_the_one_of_a_course_and_ends_by_itself() {
        let october = [taken(9, date(2026, 10, 1), Some(date(2026, 10, 31)))];
        let course = [CourseRule {
            offering: OfferingId(1),
            days: CourseDays::new(date(2026, 8, 1), None).unwrap(),
            change: CourseChange {
                location: Some(SublocationId(5)),
                collection: Some(CollectionId(2)),
                ..CourseChange::default()
            },
        }];
        let at = |day| place_on(OWN, &course, &october, day);
        let of_course = (Some(SublocationId(5)), Some(CollectionId(2)));
        assert_eq!(at(date(2026, 9, 30)), of_course);
        // The collection goes on being the one of the course.
        assert_eq!(
            at(date(2026, 10, 1)),
            (Some(SublocationId(9)), Some(CollectionId(2)))
        );
        assert_eq!(at(date(2026, 10, 31)).0, Some(SublocationId(9)));
        assert_eq!(at(date(2026, 11, 1)), of_course);
        assert_eq!(place_on(OWN, &[], &october, date(2026, 11, 1)), OWN);
    }

    #[test]
    fn a_second_place_on_the_same_days_is_in_the_way_and_a_later_one_is_not() {
        let october = [taken(9, date(2026, 10, 1), Some(date(2026, 10, 31)))];
        let days = |first, last| CourseDays::new(first, last).unwrap();
        let met = days(date(2026, 10, 31), None);
        assert_eq!(in_the_way(&october, met), october.first());
        let later = days(date(2026, 11, 1), None);
        assert_eq!(in_the_way(&october, later), None);
    }

    #[test]
    fn a_reason_says_something_and_fits() {
        assert_eq!(reason("  Conserto "), Some("Conserto"));
        assert_eq!(reason(" \n"), None);
        assert_eq!(
            reason(&"é".repeat(MAX_REASON_CHARS)).map(str::len),
            Some(400)
        );
        assert_eq!(reason(&"é".repeat(MAX_REASON_CHARS + 1)), None);
    }

    proptest! {
        #[test]
        fn on_the_day_after_the_last_one_the_item_is_where_it_was(
            start in 0_i32..400, length in 0_i32..400, after in 1_i32..400,
        ) {
            let first = date(2026, 1, 1).saturating_add(start.days());
            let last = first.saturating_add(length.days());
            let places = [taken(9, first, Some(last))];
            prop_assert_eq!(place_on(OWN, &[], &places, last).0, Some(SublocationId(9)));
            let day = last.saturating_add(after.days());
            prop_assert_eq!(place_on(OWN, &[], &places, day), OWN);
        }
    }
}
