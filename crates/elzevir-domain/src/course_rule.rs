// SPDX-License-Identifier: GPL-3.0-or-later
//! What changes about an Item while it is set aside for a course, and for how long
//! (docs/specs/circulation/course-reserves.md, section 1; ADR 0039). The Item is never
//! rewritten: the day decides whether its own values or the course's are the current ones.

use jiff::civil::Date;

use crate::catalog::{CollectionId, PolicyId, SublocationId};

/// An offering of a course: the course in one period.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct OfferingId(pub i64);

/// The values of an Item that a course may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemValues {
    /// Its circulation policy.
    pub policy: PolicyId,
    /// Its location.
    pub location: Option<SublocationId>,
    /// Its collection.
    pub collection: Option<CollectionId>,
}

/// What a course changes about an Item. What it leaves out stays the Item's own.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub struct CourseChange {
    /// The policy it is lent by.
    pub policy: Option<PolicyId>,
    /// The location it stands in.
    pub location: Option<SublocationId>,
    /// The collection it belongs to.
    pub collection: Option<CollectionId>,
}

/// One of the values a course may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangedValue {
    /// The circulation policy.
    Policy,
    /// The location.
    Location,
    /// The collection.
    Collection,
}

impl CourseChange {
    /// Whether it changes nothing, which is no rule (item 1).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The first value that both change and do not say the same about.
    #[must_use]
    pub fn disagrees(&self, other: &Self) -> Option<ChangedValue> {
        fn differ<T: PartialEq>(one: Option<T>, other: Option<T>) -> bool {
            matches!((one, other), (Some(one), Some(other)) if one != other)
        }
        if differ(self.policy, other.policy) {
            Some(ChangedValue::Policy)
        } else if differ(self.location, other.location) {
            Some(ChangedValue::Location)
        } else if differ(self.collection, other.collection) {
            Some(ChangedValue::Collection)
        } else {
            None
        }
    }
}

/// The days a course rule holds, the first and the last included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CourseDays {
    first: Date,
    last: Option<Date>,
}

impl CourseDays {
    /// The days from `first` to `last`, or with no end while the library gives none.
    ///
    /// Returns `None` when the last day comes before the first.
    #[must_use]
    pub fn new(first: Date, last: Option<Date>) -> Option<Self> {
        last.is_none_or(|last| first <= last)
            .then_some(Self { first, last })
    }

    /// The first day.
    #[must_use]
    pub const fn first(self) -> Date {
        self.first
    }

    /// The last day, when it was given.
    #[must_use]
    pub const fn last(self) -> Option<Date> {
        self.last
    }

    /// Whether `day` is one of them.
    #[must_use]
    pub fn hold_on(self, day: Date) -> bool {
        self.first <= day && self.last.is_none_or(|last| day <= last)
    }

    /// Whether some day is in both.
    #[must_use]
    pub fn meet(self, other: Self) -> bool {
        self.last.is_none_or(|last| other.first <= last)
            && other.last.is_none_or(|last| self.first <= last)
    }
}

/// The rule of an Item set aside for an offering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CourseRule {
    /// The offering it comes from.
    pub offering: OfferingId,
    /// The days it holds.
    pub days: CourseDays,
    /// What it changes.
    pub change: CourseChange,
}

/// Why an Item is not set aside for an offering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CourseRuleRefusal {
    /// It changes nothing.
    #[error("the course rule changes nothing about the Item")]
    ChangesNothing,
    /// The Item has a rule of that offering already.
    #[error("the Item is set aside for this offering already")]
    AlreadyInOffering,
    /// Another offering says something else on a day of both.
    #[error("offering {} asks for another {value:?} on the same days", .with.0)]
    Disagrees {
        /// The other offering.
        with: OfferingId,
        /// Its days.
        days: CourseDays,
        /// The value they do not agree about.
        value: ChangedValue,
    },
}

/// Whether `new` may stand beside the rules the Item `has` (item 8).
///
/// # Errors
///
/// Returns [`CourseRuleRefusal`] when it changes nothing, repeats an offering, or disagrees
/// with another one on a day of both.
pub fn admit(new: &CourseRule, has: &[CourseRule]) -> Result<(), CourseRuleRefusal> {
    if new.change.is_empty() {
        return Err(CourseRuleRefusal::ChangesNothing);
    }
    for other in has {
        if other.offering == new.offering {
            return Err(CourseRuleRefusal::AlreadyInOffering);
        }
        if let Some(value) = new.change.disagrees(&other.change)
            && new.days.meet(other.days)
        {
            return Err(CourseRuleRefusal::Disagrees {
                with: other.offering,
                days: other.days,
                value,
            });
        }
    }
    Ok(())
}

/// The current values of an Item on `today`: those of its course rules that hold that day,
/// and its `own` for the rest (item 4). Rules that [`admit`] let in never disagree, so their
/// order changes nothing.
///
/// Koha: `C4::CourseReserves::_SwapAllFields`, which rewrites the Item instead.
#[must_use]
pub fn in_force(own: ItemValues, rules: &[CourseRule], today: Date) -> ItemValues {
    rules
        .iter()
        .filter(|rule| rule.days.hold_on(today))
        .fold(own, |values, rule| ItemValues {
            policy: rule.change.policy.unwrap_or(values.policy),
            location: rule.change.location.or(values.location),
            collection: rule.change.collection.or(values.collection),
        })
}

/// Where an Item stands on `today`, given its `own` location and collection: the same as
/// [`in_force`], for who does not read the policy.
#[must_use]
pub fn place_on(
    own: (Option<SublocationId>, Option<CollectionId>),
    rules: &[CourseRule],
    today: Date,
) -> (Option<SublocationId>, Option<CollectionId>) {
    rules.iter().filter(|rule| rule.days.hold_on(today)).fold(
        own,
        |(location, collection), rule| {
            (
                rule.change.location.or(location),
                rule.change.collection.or(collection),
            )
        },
    )
}

/// Whether an Item that stands where `ended`, the rule of a course that ended, put it goes
/// somewhere else on `today` (item 26b): the same place given by its `own` values or by
/// another of its `rules` leaves nothing to carry.
#[must_use]
pub fn goes_back(
    own: (Option<SublocationId>, Option<CollectionId>),
    ended: &CourseChange,
    rules: &[CourseRule],
    today: Date,
) -> bool {
    let stands = (ended.location.or(own.0), ended.collection.or(own.1));
    stands != place_on(own, rules, today)
}

/// How many places each copy serves, rounded up; `None` without a copy (item 26g).
#[must_use]
pub fn places_for_each(places: u32, copies: u64) -> Option<u64> {
    (copies > 0).then(|| u64::from(places).div_ceil(copies))
}

#[cfg(test)]
mod tests {
    use jiff::ToSpan as _;
    use jiff::civil::date;
    use proptest::prelude::*;

    use super::*;

    const OWN: ItemValues = ItemValues {
        policy: PolicyId(1),
        location: Some(SublocationId(10)),
        collection: None,
    };

    fn rule(offering: i64, days: (Date, Option<Date>), change: CourseChange) -> CourseRule {
        CourseRule {
            offering: OfferingId(offering),
            days: CourseDays::new(days.0, days.1).unwrap(),
            change,
        }
    }

    fn short_loan() -> CourseChange {
        CourseChange {
            policy: Some(PolicyId(2)),
            ..CourseChange::default()
        }
    }

    #[test]
    fn the_day_after_the_last_one_the_item_is_what_it_was() {
        let term = (date(2026, 3, 1), Some(date(2026, 7, 12)));
        let rules = [rule(1, term, short_loan())];
        let policy = |day| in_force(OWN, &rules, day).policy;
        assert_eq!(policy(date(2026, 2, 28)), PolicyId(1));
        assert_eq!(policy(date(2026, 3, 1)), PolicyId(2));
        assert_eq!(policy(date(2026, 7, 12)), PolicyId(2));
        assert_eq!(policy(date(2026, 7, 13)), PolicyId(1));
        // What the course does not name is the Item's own.
        assert_eq!(
            in_force(OWN, &rules, term.0).location,
            Some(SublocationId(10))
        );
    }

    #[test]
    fn days_that_end_before_they_begin_are_refused() {
        let day = date(2026, 3, 1);
        assert_eq!(CourseDays::new(day, Some(date(2026, 2, 28))), None);
        assert!(CourseDays::new(day, Some(day)).unwrap().hold_on(day));
        assert!(
            CourseDays::new(day, None)
                .unwrap()
                .hold_on(date(2099, 1, 1))
        );
    }

    #[test]
    fn two_offerings_that_disagree_on_one_day_are_refused_with_the_other_named() {
        let first = rule(1, (date(2026, 3, 1), Some(date(2026, 7, 12))), short_loan());
        let hours = CourseChange {
            policy: Some(PolicyId(3)),
            location: Some(SublocationId(20)),
            ..CourseChange::default()
        };
        let same_day = rule(2, (date(2026, 7, 12), None), hours);
        assert_eq!(
            admit(&same_day, &[first]),
            Err(CourseRuleRefusal::Disagrees {
                with: OfferingId(1),
                days: first.days,
                value: ChangedValue::Policy,
            })
        );
        // On the day after there is nothing to disagree about.
        assert_eq!(
            admit(&rule(2, (date(2026, 7, 13), None), hours), &[first]),
            Ok(())
        );
        // The same policy, and a location only one of them names.
        let shelf = CourseChange {
            location: Some(SublocationId(20)),
            ..short_loan()
        };
        let beside = rule(2, (date(2026, 4, 1), None), shelf);
        assert_eq!(admit(&beside, &[first]), Ok(()));
        assert_eq!(
            in_force(OWN, &[first, beside], date(2026, 5, 1)),
            ItemValues {
                policy: PolicyId(2),
                location: Some(SublocationId(20)),
                collection: None,
            }
        );
        assert_eq!(
            admit(&first, &[first]),
            Err(CourseRuleRefusal::AlreadyInOffering)
        );
        assert_eq!(
            admit(
                &rule(3, (date(2026, 4, 1), None), CourseChange::default()),
                &[]
            ),
            Err(CourseRuleRefusal::ChangesNothing)
        );
    }

    fn any_change() -> impl Strategy<Value = CourseChange> {
        let some = || proptest::option::of(1_i64..4);
        (some(), some(), some()).prop_map(|(policy, location, collection)| CourseChange {
            policy: policy.map(PolicyId),
            location: location.map(SublocationId),
            collection: collection.map(CollectionId),
        })
    }

    fn any_rule() -> impl Strategy<Value = CourseRule> {
        (
            1_i64..5,
            0_i32..60,
            proptest::option::of(0_i32..60),
            any_change(),
        )
            .prop_map(|(offering, first, length, change)| {
                let first = date(2026, 1, 1).saturating_add(first.days());
                let last = length.map(|length| first.saturating_add(length.days()));
                rule(offering, (first, last), change)
            })
    }

    proptest! {
        /// Rules let in one by one give the same values in any order, on any day; and after
        /// the last day of all of them, the Item's own.
        #[test]
        fn rules_let_in_never_depend_on_their_order(
            tried in proptest::collection::vec(any_rule(), 0..5),
            day in 0_i32..130,
        ) {
            let mut kept: Vec<CourseRule> = Vec::new();
            for new in tried {
                if admit(&new, &kept).is_ok() {
                    kept.push(new);
                }
            }
            let today = date(2026, 1, 1).saturating_add(day.days());
            let values = in_force(OWN, &kept, today);
            let over = kept.iter().all(|rule| rule.days.last().is_some_and(|last| last < today));
            kept.reverse();
            prop_assert_eq!(in_force(OWN, &kept, today), values);
            if over {
                prop_assert_eq!(values, OWN);
            }
        }
    }

    #[test]
    fn a_book_goes_back_when_the_place_of_today_is_another() {
        let shelf = CourseChange {
            location: Some(SublocationId(20)),
            ..CourseChange::default()
        };
        let policy = CourseChange {
            policy: Some(PolicyId(2)),
            ..CourseChange::default()
        };
        let own = (OWN.location, OWN.collection);
        let today = date(2026, 7, 13);
        let next = |first| rule(2, (first, None), shelf);
        assert!(goes_back(own, &shelf, &[], today));
        assert!(goes_back(own, &shelf, &[next(date(2026, 8, 1))], today));
        // Another course keeps it on the same shelf, and one that moved nothing.
        assert!(!goes_back(own, &shelf, &[next(today)], today));
        assert!(!goes_back(own, &policy, &[], today));
    }

    #[test]
    fn the_places_of_a_copy_are_rounded_up() {
        assert_eq!(places_for_each(40, 3), Some(14));
        assert_eq!(places_for_each(40, 40), Some(1));
        assert_eq!(places_for_each(40, 0), None);
    }
}
