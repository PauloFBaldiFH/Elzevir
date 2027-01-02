// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeping an Item for a patron between two days (docs/specs/circulation/bookings.md;
//! ADR 0042).

pub use elzevir_domain::booking::{BookedPeriod, BookingId, BookingRefusal};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::{Date, DateTime, Time};
use serde::{Deserialize, Serialize};

use crate::hold_reasons::CancellationReasonId;

/// The days, the Item and the branch of a booking, as somebody asks for them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingWish {
    /// The Item, or any copy.
    pub item: Option<ItemId>,
    /// The first day.
    pub first: Date,
    /// The last day.
    pub last: Date,
    /// From which hour of the first day until which of the last; `None` for whole days
    /// (item 30).
    #[serde(default)]
    pub hours: Option<(Time, Time)>,
    /// Where it is picked up.
    pub pickup: BranchId,
}

impl BookingWish {
    /// When it is.
    #[must_use]
    pub fn period(&self) -> BookedPeriod {
        match self.hours {
            Some((from, until)) => BookedPeriod::hours((self.first, from), (self.last, until)),
            None => BookedPeriod::days(self.first, self.last),
        }
    }
}

/// A write about bookings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookingCommand {
    /// Keeps a copy of the title for the patron (item 4).
    Make {
        /// For whom.
        patron: PatronId,
        /// The title.
        instance: InstanceId,
        /// What they ask for.
        wish: BookingWish,
        /// Now.
        at: Zoned,
    },
    /// Changes the days, the Item or the branch (item 10).
    Change {
        /// The booking.
        booking: BookingId,
        /// The version the page showed, so that a change made meanwhile is not lost.
        row_version: i64,
        /// What it is to be.
        wish: BookingWish,
        /// Now.
        at: Zoned,
    },
    /// Ends it before it is collected (item 10).
    Cancel {
        /// The booking.
        booking: BookingId,
        /// Why, from the reasons of the holds.
        reason: Option<CancellationReasonId>,
        /// Now.
        at: Zoned,
    },
    /// The patron ends their own booking (item 28).
    OwnCancel {
        /// The booking.
        booking: BookingId,
        /// Whose it is; `None` once the history forgot them.
        patron: Option<PatronId>,
        /// Now.
        at: Zoned,
    },
    /// Ends the bookings nobody collected by their last day, and gives another copy to those
    /// whose Item cannot be there (items 5 and 9).
    Close {
        /// Now.
        at: Zoned,
    },
    /// Says of which policies the Items are for booking (item 2).
    SetPolicies {
        /// Those of the policies whose Items are.
        policies: Vec<PolicyId>,
        /// Now.
        at: Zoned,
    },
    /// Says it of one Item, whatever its policy says; `None` leaves it to the policy (item 2).
    SetItem {
        /// The Item.
        item: ItemId,
        /// Whether it is for booking.
        bookable: Option<bool>,
        /// Now.
        at: Zoned,
    },
}

impl BookingCommand {
    /// The permission it needs (staff-profiles.md, item 41).
    ///
    /// Koha: `circulate.manage_bookings`, and `parameters.manage_itemtypes` for what may be
    /// booked. The daily run needs none.
    #[must_use]
    pub const fn permission(&self) -> crate::staff::Permission {
        match self {
            Self::SetPolicies { .. } | Self::SetItem { .. } | Self::Close { .. } => {
                crate::staff::Permission::CirculationPolicy
            }
            Self::Make { .. }
            | Self::Change { .. }
            | Self::Cancel { .. }
            | Self::OwnCancel { .. } => crate::staff::Permission::ManageBookings,
        }
    }

    /// The patron it names; `None` where only the booking is known, or it is of no patron.
    #[must_use]
    pub const fn patron(&self) -> Option<PatronId> {
        match self {
            Self::Make { patron, .. } => Some(*patron),
            Self::OwnCancel { patron, .. } => *patron,
            Self::Change { .. }
            | Self::Cancel { .. }
            | Self::Close { .. }
            | Self::SetPolicies { .. }
            | Self::SetItem { .. } => None,
        }
    }

    /// The kind of the write in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Make { .. } => "bookings.make",
            Self::Change { .. } => "bookings.change",
            Self::Cancel { .. } | Self::OwnCancel { .. } => "bookings.cancel",
            Self::Close { .. } => "bookings.close",
            Self::SetPolicies { .. } => "bookings.set_policies",
            Self::SetItem { .. } => "bookings.set_item",
        }
    }
}

/// A booking a write made, changed or ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingDone {
    /// The booking.
    pub booking: BookingId,
    /// Whose it is.
    pub patron: PatronId,
    /// The title.
    pub instance: InstanceId,
    /// The Item it has now.
    pub item: Option<ItemId>,
    /// The Item it had before.
    pub had: Option<ItemId>,
    /// When.
    pub period: BookedPeriod,
}

/// What a write about bookings did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookingOutput {
    /// It made, changed or cancelled this one.
    Booking(Box<BookingDone>),
    /// The daily run.
    Closed {
        /// Those nobody collected.
        ended: Vec<BookingDone>,
        /// Those whose Item changed, or that lost it.
        moved: Vec<BookingDone>,
    },
    /// What may be booked changed; the bookings that lost or got an Item by it.
    Bookable(Vec<BookingDone>),
}

impl BookingOutput {
    /// Every booking it touched.
    pub fn touched(&self) -> impl Iterator<Item = &BookingDone> {
        let (one, first, second): (_, &[_], &[_]) = match self {
            Self::Booking(done) => (Some(&**done), &[], &[]),
            Self::Closed { ended, moved } => (None, ended, moved),
            Self::Bookable(moved) => (None, moved, &[]),
        };
        one.into_iter().chain(first).chain(second)
    }
}

/// An open booking, as the lists show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingLine {
    /// The booking.
    pub booking: BookingId,
    /// Whose it is.
    pub patron: PatronId,
    /// Their name.
    pub patron_name: String,
    /// Their card.
    pub cardnumber: String,
    /// The title.
    pub instance: InstanceId,
    /// Its name.
    pub title: String,
    /// The Item it has now, with its barcode; `None` when no copy is left for it (item 9).
    pub item: Option<(ItemId, String)>,
    /// The Item the patron asked for; `None` for any copy.
    pub asked_item: Option<ItemId>,
    /// Where it is picked up.
    pub pickup: BranchId,
    /// The name of that branch.
    pub pickup_name: String,
    /// When.
    pub period: BookedPeriod,
    /// The version of the row.
    pub row_version: i64,
}

/// Which open bookings to list (item 18).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BookingFilter {
    /// Those that begin by this day, or began.
    pub by: Option<Date>,
    /// Those picked up at this branch.
    pub pickup: Option<BranchId>,
    /// Only those without a copy.
    pub without_copy: bool,
    /// Only those of this title.
    pub instance: Option<InstanceId>,
    /// Only those of this patron.
    pub patron: Option<PatronId>,
    /// Only this one.
    pub booking: Option<BookingId>,
}

/// A copy, as the page of a title's bookings lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingCopy {
    /// The Item.
    pub item: ItemId,
    /// Its barcode.
    pub barcode: String,
    /// Its branch.
    pub branch_name: String,
    /// Whether it may be booked now.
    pub bookable: bool,
    /// When it is due back.
    pub on_loan_until: Option<DateTime>,
    /// Whether it is lent by the hour, and so booked by the hour too (item 30).
    pub by_the_hour: bool,
}

/// What the page of a title's bookings reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleBookings {
    /// The title.
    pub instance: InstanceId,
    /// Its name.
    pub title: String,
    /// Its copies.
    pub copies: Vec<BookingCopy>,
    /// Its open bookings, by the day they begin.
    pub bookings: Vec<BookingLine>,
}

/// What may be booked (item 2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bookable {
    /// Every circulation policy, and whether its Items are for booking.
    pub policies: Vec<(PolicyId, String, bool)>,
    /// The Items that say so for themselves.
    pub items: Vec<BookableException>,
}

/// An Item that is, or is not, for booking whatever its policy says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookableException {
    /// The Item.
    pub item: ItemId,
    /// Its barcode.
    pub barcode: String,
    /// Its title.
    pub title: String,
    /// What it says.
    pub bookable: bool,
}

/// Why a write about bookings was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BookingRefused {
    /// The rules of the bookings refuse it.
    #[error(transparent)]
    Rules(#[from] BookingRefusal),
    /// No such patron.
    #[error("no such patron")]
    UnknownPatron,
    /// No such title, Item, or policy.
    #[error("no such title or item")]
    UnknownItem,
    /// What it asks for by the hour is lent by the day.
    #[error("the item is not lent by the hour")]
    NotByTheHour,
    /// Nothing is picked up at that branch.
    #[error("nothing is picked up at that branch")]
    NoPickupThere,
    /// The booking ended, or never was.
    #[error("the booking is not open")]
    NotOpen,
    /// It changed since the page showed it.
    #[error("the booking changed since it was shown")]
    Changed,
    /// The reason is not in the list.
    #[error("no such reason")]
    UnknownReason,
}

impl BookingRefused {
    /// The Fluent key of the refusal.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownPatron => "booking-error-no-patron",
            Self::UnknownItem => "booking-error-no-item",
            Self::NotByTheHour => "booking-error-not-by-the-hour",
            Self::NoPickupThere => "booking-error-no-pickup",
            Self::NotOpen => "booking-error-not-open",
            Self::Changed => "booking-error-changed",
            Self::UnknownReason => "booking-error-no-reason",
            Self::Rules(refusal) => match refusal {
                BookingRefusal::EndsBeforeItBegins => "booking-error-turned-around",
                BookingRefusal::InThePast => "booking-error-past",
                BookingRefusal::NotForBooking => "booking-error-not-for-booking",
                BookingRefusal::Taken {
                    free_from: None, ..
                } => "booking-error-taken",
                BookingRefusal::Taken { .. } => "booking-error-taken-until",
            },
        }
    }
}
