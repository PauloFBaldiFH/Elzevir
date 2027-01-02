// SPDX-License-Identifier: GPL-3.0-or-later
//! Booking: an Item kept for a patron between two moments
//! (docs/specs/circulation/bookings.md; ADR 0042; evolution card H-01b).

use jiff::ToSpan as _;
use jiff::civil::{Date, DateTime, Time};
use serde::{Deserialize, Serialize};

use elzevir_data::RuleKind;

use crate::catalog::ItemId;
use crate::checkout::perl_whole;
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};

/// Identifier of a booking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BookingId(pub i64);

/// The first and the last moment of a booking, both inside it, by the library's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookedPeriod {
    /// The first moment.
    pub from: DateTime,
    /// The last moment.
    pub to: DateTime,
}

impl BookedPeriod {
    /// The whole days from `first` to `last`.
    #[must_use]
    pub const fn days(first: Date, last: Date) -> Self {
        Self {
            from: first.at(0, 0, 0, 0),
            to: last.at(23, 59, 0, 0),
        }
    }

    /// From one hour of `first` to another of `last`. The last hour is not part of it, so that
    /// the next one may begin there; midnight is the end of `last`.
    #[must_use]
    pub fn hours((first, from): (Date, Time), (last, until): (Date, Time)) -> Self {
        let to = if until == Time::midnight() {
            last.at(23, 59, 0, 0)
        } else {
            last.to_datetime(until).saturating_sub(1.minute())
        };
        Self {
            from: first.to_datetime(from),
            to,
        }
    }

    /// Whether it is of whole days, and not of hours.
    #[must_use]
    pub fn is_of_days(&self) -> bool {
        *self == Self::days(self.from.date(), self.to.date())
    }

    /// When it is over, as people say it: the end of its last day, or the hour the next one may
    /// begin.
    #[must_use]
    pub fn until(&self) -> DateTime {
        end_of(self.to)
    }

    /// Whether the two have a moment in common, the ends included.
    ///
    /// Koha: `Koha::Item::check_booking`
    #[must_use]
    pub fn meets(&self, other: &Self) -> bool {
        self.from <= other.to && other.from <= self.to
    }

    /// The same period with days before and after it.
    fn around(&self, before: u32, after: u32) -> Self {
        Self {
            from: self.from.saturating_sub(i64::from(before).days()),
            to: self.to.saturating_add(i64::from(after).days()),
        }
    }
}

/// The hour after the last minute `to`, which stays the end of the day when it is that.
fn end_of(to: DateTime) -> DateTime {
    if to.time() >= Time::constant(23, 59, 0, 0) {
        to
    } else {
        to.saturating_add(1.minute())
    }
}

/// The days an Item needs between two bookings (`bookings_lead_period` and
/// `bookings_trail_period`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preparation {
    /// Before a booking begins.
    pub before: u32,
    /// After it ends.
    pub after: u32,
}

impl Preparation {
    /// The days the rules give at `at`; none without a rule.
    #[must_use]
    pub fn of(rules: &[CirculationRule], at: &RuleScopeKey) -> Self {
        let days = |kind| effective_rule(rules, kind, at).map_or(0, |rule| perl_whole(&rule.value));
        Self {
            before: days(RuleKind::BookingsLeadPeriod),
            after: days(RuleKind::BookingsTrailPeriod),
        }
    }

    /// The first day the Item is wanted back for a booking, its days of preparation included.
    #[must_use]
    pub fn begins(self, booking: &BookedPeriod) -> Date {
        booking.around(self.before, 0).from.date()
    }

    /// Whether two bookings of the same Item leave the days both need: those after the first
    /// and those before the second, one after the other.
    ///
    /// Koha: `place_booking.js` alone; `Koha::Item::check_booking` does not read the rule.
    fn apart(self, one: &BookedPeriod, other: &BookedPeriod) -> bool {
        !one.around(self.before, self.after)
            .meets(&other.around(self.before, self.after))
    }
}

/// An open booking of the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenBooking {
    /// The booking.
    pub id: BookingId,
    /// The Item it has now; none when no copy is left for it.
    pub item: Option<ItemId>,
    /// When.
    pub period: BookedPeriod,
}

/// An Item of the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookableItem {
    /// The Item.
    pub item: ItemId,
    /// Whether it may be booked: the mark, and nothing that keeps it out of circulation.
    pub bookable: bool,
    /// When the loan it has is due.
    pub on_loan_until: Option<DateTime>,
    /// The days it needs between two bookings.
    pub preparation: Preparation,
}

/// What somebody asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WantedBooking {
    /// The booking being changed, which does not stand in its own way.
    pub booking: Option<BookingId>,
    /// When the booking being changed begins now: one that already began may keep that day.
    pub begins_now: Option<DateTime>,
    /// The Item, or any copy.
    pub item: Option<ItemId>,
    /// When.
    pub period: BookedPeriod,
}

/// What the check reads of the record.
#[derive(Debug, Clone, Copy)]
pub struct BookingFacts<'a> {
    /// The library's time.
    pub now: DateTime,
    /// The Items of the record.
    pub items: &'a [BookableItem],
    /// The open bookings of the record.
    pub bookings: &'a [OpenBooking],
}

/// Why a booking may not be made or changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BookingRefusal {
    /// It ends before it begins.
    #[error("the booking ends before it begins")]
    EndsBeforeItBegins,
    /// Its first day, or its last hour, is over.
    #[error("the booking begins in the past")]
    InThePast,
    /// The Item, or every one of the record, is not for booking.
    #[error("nothing of the record may be booked")]
    NotForBooking,
    /// Every Item it could take is on loan or booked in those days.
    #[error("no copy is free from {} to {}", wanted.from, wanted.to)]
    Taken {
        /// The days asked for.
        wanted: BookedPeriod,
        /// From when as many days, or as many hours, are free, when there is such a moment.
        free_from: Option<DateTime>,
    },
}

/// The Item a booking gets, or why it gets none.
///
/// Koha: `Koha::Booking::store`, which accepts a period in the past or turned around.
///
/// # Errors
///
/// Returns the first reason in the order of bookings.md, item 7.
pub fn check_booking(
    facts: &BookingFacts<'_>,
    wanted: &WantedBooking,
) -> Result<ItemId, BookingRefusal> {
    if wanted.period.to < wanted.period.from {
        return Err(BookingRefusal::EndsBeforeItBegins);
    }
    let over = if wanted.period.is_of_days() {
        wanted.period.from.date() < facts.now.date()
    } else {
        wanted.period.to < facts.now
    };
    if over && wanted.begins_now != Some(wanted.period.from) {
        return Err(BookingRefusal::InThePast);
    }
    let could: Vec<&BookableItem> = facts
        .items
        .iter()
        .filter(|item| item.bookable && wanted.item.is_none_or(|one| one == item.item))
        .collect();
    if could.is_empty() {
        return Err(BookingRefusal::NotForBooking);
    }
    let best = could
        .iter()
        .filter(|item| free(facts, wanted.booking, item, &wanted.period))
        // The one free for longest after the booking, so that the others stay for whoever
        // needs few days; the first registered when they tie.
        .min_by_key(|item| {
            let next = next_booking(facts, wanted, item.item);
            (next.is_some(), std::cmp::Reverse(next), item.item)
        });
    best.map(|item| item.item)
        .ok_or_else(|| BookingRefusal::Taken {
            wanted: wanted.period,
            free_from: free_from(facts, wanted, &could),
        })
}

/// Whether the Item is free in the period: back from its loan, and apart from its bookings.
///
/// Koha: `Koha::Item::check_booking`
fn free(
    facts: &BookingFacts<'_>,
    changed: Option<BookingId>,
    item: &BookableItem,
    period: &BookedPeriod,
) -> bool {
    item.on_loan_until.is_none_or(|due| due < period.from)
        && others(facts, changed, item.item)
            .all(|booking| item.preparation.apart(period, &booking.period))
}

/// The open bookings of the Item, but the one being changed.
fn others<'a>(
    facts: &BookingFacts<'a>,
    changed: Option<BookingId>,
    item: ItemId,
) -> impl Iterator<Item = &'a OpenBooking> {
    facts
        .bookings
        .iter()
        .filter(move |booking| booking.item == Some(item) && Some(booking.id) != changed)
}

/// When the Item is booked next, after the period.
///
/// Koha: `Koha::Booking::_select_optimal_item`
fn next_booking(
    facts: &BookingFacts<'_>,
    wanted: &WantedBooking,
    item: ItemId,
) -> Option<DateTime> {
    others(facts, wanted.booking, item)
        .map(|booking| booking.period.from)
        .filter(|from| *from > wanted.period.to)
        .min()
}

/// The first moment, from the one asked for on, from which as long is free: a day for whole
/// days, an hour for hours. It can only be the one after a loan or after a booking with its days
/// of preparation.
fn free_from(
    facts: &BookingFacts<'_>,
    wanted: &WantedBooking,
    could: &[&BookableItem],
) -> Option<DateTime> {
    let (first, of_days) = (wanted.period.from, wanted.period.is_of_days());
    let length = first.until(wanted.period.to).ok()?;
    let after = |over: DateTime| {
        let next = over.checked_add(1.minute()).ok()?;
        if of_days && next.time() != Time::midnight() {
            return Some(next.date().tomorrow().ok()?.to_datetime(Time::midnight()));
        }
        Some(next)
    };
    could
        .iter()
        .flat_map(|item| {
            let between = i64::from(item.preparation.before) + i64::from(item.preparation.after);
            let loan = item.on_loan_until.and_then(after);
            others(facts, wanted.booking, item.item)
                .filter_map(move |booking| {
                    after(booking.period.to.checked_add(between.days()).ok()?)
                })
                .chain(loan)
                .filter(|from| *from > first)
                .filter(|from| {
                    let Ok(to) = from.checked_add(length) else {
                        return false;
                    };
                    let period = BookedPeriod { from: *from, to };
                    free(facts, wanted.booking, item, &period)
                })
        })
        .min()
}

/// How a loan stands with the bookings of its Item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoanBesideBooking {
    /// No booking meets the loan.
    Free,
    /// The patron collects their own booking.
    Own(BookingId),
    /// The patron has it from a later moment on.
    OwnLater(BookingId),
    /// Another patron has it before the loan would end.
    AnothersLater {
        /// The booking.
        booking: BookingId,
        /// The last moment the loan may have, later than now: the end of the day before, for a
        /// booking of days.
        last: Option<DateTime>,
    },
    /// Another patron has it now.
    AnothersNow(BookingId),
}

/// The first booking of the Item that a loan from `now` to `due` meets, with the days of
/// preparation before it, by whether it is the patron's own (`mine`).
///
/// Koha: `Koha::Item::find_booking` and `C4::Circulation::CanBookBeIssued`, which refuses a loan
/// that ends in the days of preparation, as if the booking had begun (DEV-0104).
pub fn loan_beside<'a>(
    (now, due): (DateTime, DateTime),
    before: u32,
    bookings: impl IntoIterator<Item = &'a OpenBooking>,
    mine: impl Fn(BookingId) -> bool,
) -> LoanBesideBooking {
    let loan = BookedPeriod { from: now, to: due };
    let first = bookings
        .into_iter()
        .filter(|booking| booking.period.around(before, 0).meets(&loan))
        .min_by_key(|booking| (booking.period.from, booking.id));
    let Some(first) = first else {
        return LoanBesideBooking::Free;
    };
    let begun = first.period.from <= now;
    match (mine(first.id), begun) {
        (true, true) => LoanBesideBooking::Own(first.id),
        (true, false) => LoanBesideBooking::OwnLater(first.id),
        (false, true) => LoanBesideBooking::AnothersNow(first.id),
        (false, false) => LoanBesideBooking::AnothersLater {
            booking: first.id,
            last: (first.period.around(before, 0).from)
                .checked_sub(1.minute())
                .ok()
                .filter(|last| *last > now),
        },
    }
}

#[cfg(test)]
mod tests;
