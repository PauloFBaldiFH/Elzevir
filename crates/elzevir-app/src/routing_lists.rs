// SPDX-License-Identifier: GPL-3.0-or-later
//! Routing lists, as a command and a read port (docs/specs/serials/routing-lists.md, items
//! 1 to 7): the patrons who read a subscription's issues in order, and the note printed on
//! every slip. The command names patrons by number only, so the audit log keeps no name or
//! card number.

use elzevir_domain::patron::PatronId;
use serde::{Deserialize, Serialize};

use crate::subscriptions::SubscriptionId;

/// `routing_lists.change`: one change to a subscription's list, sent with the version
/// the person read (items 2 to 5 and 10); a subscription without a list has version 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingListCommand {
    /// Whose list.
    pub subscription: SubscriptionId,
    /// The list's version as read; 0 when it had none.
    pub row_version: i64,
    /// What changes.
    pub change: RoutingChange,
}

/// What a routing list command changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoutingChange {
    /// The patrons join the end of the list, in this order (item 2).
    Add(Vec<PatronId>),
    /// The patron moves to the position, from 1 (item 3).
    Move {
        /// Who moves.
        patron: PatronId,
        /// Where to; past the end means last.
        position: u32,
    },
    /// The patron leaves the list (item 4).
    Remove(PatronId),
    /// The list's note becomes this; empty clears it (item 5).
    Note(String),
    /// Every patron and the note go (item 4).
    Delete,
}

impl RoutingListCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        "routing_lists.change"
    }
}

/// What a routing list command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoutingListOutput {
    /// The list's version after the change; 0 once it is deleted.
    pub row_version: i64,
    /// How many patrons joined the list.
    pub joined: usize,
    /// How many were on it already and changed nothing.
    pub already: usize,
}

/// Why a routing list command was refused (items 2, 5 and 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RoutingListRefusal {
    /// There is no such subscription.
    #[error("there is no subscription {}", .0.0)]
    UnknownSubscription(SubscriptionId),
    /// The list changed since the person read it (item 10).
    #[error("the routing list changed since it was read")]
    Changed,
    /// No patron with this number, or one anonymized, which no list may name (item 2).
    #[error("there is no patron {}", .0.0)]
    UnknownPatron(PatronId),
    /// The list would hold more patrons than it may (item 2).
    #[error(
        "a routing list holds at most {} patrons",
        elzevir_domain::serial::routing::MAX_PATRONS
    )]
    TooMany,
    /// The patron is not on the list.
    #[error("patron {} is not on the routing list", .0.0)]
    NotOnList(PatronId),
    /// The note has this many characters, more than it may (item 5).
    #[error("the note has {0} characters")]
    NoteTooLong(usize),
}

impl RoutingListRefusal {
    /// The Fluent message that tells a person why.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownSubscription(_) => "routing-list-error-unknown-subscription",
            Self::Changed => "routing-list-error-changed",
            Self::UnknownPatron(_) => "routing-list-error-unknown-patron",
            Self::TooMany => "routing-list-error-too-many",
            Self::NotOnList(_) => "routing-list-error-not-on-list",
            Self::NoteTooLong(_) => "routing-list-error-note-too-long",
        }
    }
}

/// Why reading or changing a routing list failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RoutingListsError {
    /// The writer is busy; try again.
    #[error("the writer is busy")]
    Busy,
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] RoutingListRefusal),
    /// Storage failed.
    #[error("routing lists are unavailable: {0}")]
    Unavailable(String),
}

/// A subscription's routing list as staff read it (item 9).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoutingList {
    /// Its version, sent back with a change; 0 when the subscription has no list.
    pub row_version: i64,
    /// The note printed on every slip.
    pub note: Option<String>,
    /// The patrons, in order: the first is at position 1.
    pub patrons: Vec<RoutingPatron>,
}

/// A patron on a routing list, as staff read them (item 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingPatron {
    /// The patron.
    pub patron: PatronId,
    /// Their given names, as the slip prints them before the surname (item 12).
    pub given_names: String,
    /// Their surname.
    pub surname: String,
    /// Their card number.
    pub card: String,
    /// Their home branch's name.
    pub home_branch: String,
}

/// Routing lists, read and changed.
pub trait RoutingLists: Send + Sync {
    /// The routing list of `subscription`; an empty one with version 0 when it has none.
    ///
    /// # Errors
    /// [`RoutingListsError::Unavailable`] when storage fails.
    fn routing_list(&self, subscription: SubscriptionId) -> Result<RoutingList, RoutingListsError>;

    /// Sends `command` as `staff` (items 2 to 5).
    ///
    /// # Errors
    /// [`RoutingListsError::Refused`] with the reason, [`RoutingListsError::Busy`] or
    /// [`RoutingListsError::Unavailable`].
    fn change_routing_list(
        &self,
        staff: crate::staff::StaffId,
        command: RoutingListCommand,
    ) -> Result<RoutingListOutput, RoutingListsError>;
}
