// SPDX-License-Identifier: GPL-3.0-or-later
//! Routing lists, as a command and a read port (docs/specs/serials/routing-lists.md, items
//! 1 to 7): the patrons who read a subscription's issues in order, and the note printed on
//! every slip. The command names patrons by number only, so the audit log keeps no name or
//! card number.

use elzevir_domain::patron::PatronId;
use serde::{Deserialize, Serialize};

use crate::subscriptions::SubscriptionId;

/// `routing_lists.change`: one change to a subscription's list, or the holds of its slip, sent with the version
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
    /// The routing list page's "Save" (item 9): each move in turn, as [`Self::Move`]
    /// would make it, then the note.
    Save {
        /// The patrons whose position box changed, from the top of the page down.
        moves: Vec<RoutingMove>,
        /// The note as typed; empty clears it.
        note: String,
    },
    /// Every patron and the note go (item 4).
    Delete,
    /// Printing the slip places holds in the list's order, while
    /// the library chose that a slip places holds (items 14 to 16); the list itself is unchanged.
    PlaceHolds {
        /// When, in the library's time zone: the day the holds are placed.
        at: jiff::Zoned,
    },
}

/// One patron's new position, as the routing list page sends it (item 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingMove {
    /// Who moves.
    pub patron: PatronId,
    /// Where to, from 1; past the end means last.
    pub position: u32,
}

/// The moves of the routing list page's "Save" (item 9): for each patron of `list`, from
/// the top down, the position typed in their box when it is not the one shown. A patron
/// with no box, or a box left empty, unreadable or at 0, stays.
#[must_use]
pub fn typed_moves(list: &[PatronId], typed: &[(PatronId, &str)]) -> Vec<RoutingMove> {
    list.iter()
        .zip(1_u32..)
        .filter_map(|(patron, shown)| {
            let (_, text) = typed.iter().find(|(it, _)| it == patron)?;
            let position: u32 = text.trim().parse().ok()?;
            (position != 0 && position != shown).then_some(RoutingMove {
                patron: *patron,
                position,
            })
        })
        .collect()
}

impl RoutingListCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self.change {
            RoutingChange::PlaceHolds { .. } => "routing_lists.place_holds",
            _ => "routing_lists.change",
        }
    }
}

/// What printing a slip did to the holds (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RoutingHoldsOutput {
    /// Holds placed for patrons who had none on the record.
    pub placed: usize,
    /// Record-level holds waiting in the queue that moved to the patron's list position.
    pub moved: usize,
    /// Patrons whose holds on the record were left as they were: held for one Item, or
    /// set aside.
    pub left: usize,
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
    /// What printing the slip did to the holds (item 15).
    pub holds: RoutingHoldsOutput,
}

/// Why a routing list command was refused (items 2, 5 and 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RoutingListRefusal {
    /// There is no such subscription.
    #[error("there is no subscription {}", .0.0)]
    UnknownSubscription(SubscriptionId),
    /// It is of a branch where the account does not work, and the library keeps each branch
    /// apart (staff-profiles.md, item 42e).
    #[error("the subscription belongs to a branch where this account does not work")]
    OtherBranch,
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
            Self::OtherBranch => "subscription-other-branch",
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

/// A routing list that names a patron, as the patron and staff see it (items 17 and 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronRoutingList {
    /// The subscription whose list it is.
    pub subscription: SubscriptionId,
    /// The subscription's record.
    pub instance: elzevir_domain::catalog::InstanceId,
    /// The record's title.
    pub title: String,
    /// The subscription's branch name.
    pub branch: String,
    /// The patron's place on the list, from 1.
    pub position: u32,
    /// Whether the record is hidden from the OPAC, which then shows the title unlinked.
    pub opac_hidden: bool,
}

/// Routing lists, read and changed.
pub trait RoutingLists: Send + Sync {
    /// The routing list of `subscription`; an empty one with version 0 when it has none.
    ///
    /// # Errors
    /// [`RoutingListsError::Unavailable`] when storage fails.
    fn routing_list(&self, subscription: SubscriptionId) -> Result<RoutingList, RoutingListsError>;

    /// The branch a routing slip of `subscription` names: the holding branch of its
    /// record's first Item, in the order of the issues the Items belong to, or the
    /// subscription's branch when the record has none (item 12); `None` when there is no
    /// such subscription.
    ///
    /// Koha: `serials/routing-preview.pl` (the first of `$biblio->items->search_ordered`,
    /// which for a serial sorts by `serialid.publisheddate`, else the subscription's
    /// `branchcode`).
    ///
    /// # Errors
    /// [`RoutingListsError::Unavailable`] when storage fails.
    fn slip_branch(
        &self,
        subscription: SubscriptionId,
    ) -> Result<Option<elzevir_domain::catalog::BranchId>, RoutingListsError>;

    /// The lists that name `patron`, by title (items 17 and 18).
    ///
    /// Koha: `Koha::Patron::get_routing_lists`.
    ///
    /// # Errors
    /// [`RoutingListsError::Unavailable`] when storage fails.
    fn patron_routing_lists(
        &self,
        patron: PatronId,
    ) -> Result<Vec<PatronRoutingList>, RoutingListsError>;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_changed_boxes_move_from_the_top_down() {
        let list = [PatronId(1), PatronId(2), PatronId(3)];
        let typed = [
            (PatronId(3), "1"),
            (PatronId(1), " 3 "),
            (PatronId(2), "2"),
            (PatronId(9), "1"),
        ];
        let moves = typed_moves(&list, &typed);
        assert_eq!(
            moves,
            [
                RoutingMove {
                    patron: PatronId(1),
                    position: 3
                },
                RoutingMove {
                    patron: PatronId(3),
                    position: 1
                },
            ]
        );
        let unreadable = [(PatronId(1), ""), (PatronId(2), "x"), (PatronId(3), "0")];
        assert!(typed_moves(&list, &unreadable).is_empty());
    }
}
