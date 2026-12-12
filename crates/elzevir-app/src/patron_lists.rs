// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's own lists, as commands and a read port (docs/specs/opac/lists.md, items 15
//! to 18, 20 and, for sharing, 22 to 25). A patron list is private: its owner and the patrons it is shared with
//! see it, and no one else learns it exists.
//!
//! Who may do what is pure, in [`elzevir_domain::record_list::may`]; the writer finds how
//! the patron stands to the list, checks names against their other lists and counts
//! entries and lists in the command's transaction.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::record_list::{ListName, ListRefusal, ListSort, ListStanding, WhoMayChange};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::record_lists::{ListEntry, ListId};

/// `opac.change_patron_list`: one change a signed-in patron makes to their lists (item
/// 20), at `at`. It runs with no staff member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatronListCommand {
    /// The signed-in patron.
    pub patron: PatronId,
    /// What changes.
    pub change: PatronListChange,
    /// When, kept as the moment the list's contents last changed when they do.
    pub at: Timestamp,
}

/// What a patron list command changes (items 15 and 18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatronListChange {
    /// A new list of the patron's, only they may change, holding these Instances.
    Create {
        /// Its name.
        name: ListName,
        /// Its sort.
        sort: ListSort,
        /// Its first entries, in the order chosen.
        instances: Vec<InstanceId>,
    },
    /// The list gets another name; the owner's only.
    Rename {
        /// The list.
        list: ListId,
        /// The new name.
        name: ListName,
    },
    /// The list gets another sort; the owner's only.
    SetSort {
        /// The list.
        list: ListId,
        /// The new sort.
        sort: ListSort,
    },
    /// Who may add and remove titles; the owner's only.
    SetWhoMayChange {
        /// The list.
        list: ListId,
        /// The choice.
        who: WhoMayChange,
    },
    /// Instances added; those already there stay as they were (item 1).
    Add {
        /// The list.
        list: ListId,
        /// The Instances.
        instances: Vec<InstanceId>,
    },
    /// Instances taken out of the list.
    Remove {
        /// The list.
        list: ListId,
        /// The Instances.
        instances: Vec<InstanceId>,
    },
    /// The list, its entries and its shares are gone; the owner's only.
    Delete {
        /// The list.
        list: ListId,
    },
    /// A new invitation link to the list, working for 14 days from the command's moment;
    /// the owner's only (item 22). The server keeps only the key's hash.
    Invite {
        /// The list.
        list: ListId,
        /// SHA-256 of the link's key, in lowercase hexadecimal.
        key_hash: String,
    },
    /// Every link of the list that waits stops working; the owner's only (item 22).
    CancelInvitations {
        /// The list.
        list: ListId,
    },
    /// The patron accepts the link whose key has this hash and shares its list (item 23).
    Accept {
        /// SHA-256 of the link's key, in lowercase hexadecimal.
        key_hash: String,
    },
    /// The list is no longer shared with this patron; the owner's only (item 24).
    RemoveSharee {
        /// The list.
        list: ListId,
        /// The sharee.
        sharee: PatronId,
    },
    /// The patron stops sharing the list; a sharee's only (item 24).
    Leave {
        /// The list.
        list: ListId,
    },
    /// The list passes to one of its sharees, and its owner becomes one; the owner's only
    /// (item 25).
    Transfer {
        /// The list.
        list: ListId,
        /// The sharee who becomes its owner.
        to: PatronId,
    },
}

impl PatronListChange {
    /// The list changed, `None` for a new one and for a link accepted, which names only
    /// its key's hash.
    #[must_use]
    pub const fn list(&self) -> Option<ListId> {
        match self {
            Self::Create { .. } | Self::Accept { .. } => None,
            Self::Rename { list, .. }
            | Self::Invite { list, .. }
            | Self::CancelInvitations { list }
            | Self::RemoveSharee { list, .. }
            | Self::Leave { list }
            | Self::Transfer { list, .. }
            | Self::SetSort { list, .. }
            | Self::SetWhoMayChange { list, .. }
            | Self::Add { list, .. }
            | Self::Remove { list, .. }
            | Self::Delete { list } => Some(*list),
        }
    }

    /// Short, stable name of the kind of change, for the audit log (item 20).
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Create { .. } => "create",
            Self::Rename { .. } => "rename",
            Self::SetSort { .. } => "sort",
            Self::SetWhoMayChange { .. } => "who_may_change",
            Self::Add { .. } => "add",
            Self::Remove { .. } => "remove",
            Self::Delete { .. } => "delete",
            Self::Invite { .. } => "invite",
            Self::CancelInvitations { .. } => "cancel_invitations",
            Self::Accept { .. } => "accept",
            Self::RemoveSharee { .. } => "remove_sharee",
            Self::Leave { .. } => "leave",
            Self::Transfer { .. } => "transfer",
        }
    }
}

impl PatronListCommand {
    /// Short, stable name for the audit log (item 20).
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        "opac.change_patron_list"
    }

    /// What the audit log keeps: the patron, the list and the kind of change, never the
    /// list's name or its records, since a reading list says something about the person
    /// (item 20).
    #[must_use]
    pub const fn audited(&self) -> (PatronId, Option<ListId>, &'static str) {
        (self.patron, self.change.list(), self.change.code())
    }
}

/// What a patron list command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatronListOutput {
    /// The list is saved.
    Saved(ListId),
    /// The list is gone.
    Deleted(ListId),
}

/// Why a patron list command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PatronListRefusal {
    /// The change breaks a rule of items 2 and 4.
    #[error(transparent)]
    Invalid(#[from] ListRefusal),
    /// The patron neither owns the list nor shares it, or it does not exist: the two
    /// answer alike, so a list's existence is not told to strangers (item 17).
    #[error("there is no list {} of this patron", .0.0)]
    Unknown(ListId),
    /// The patron shares the list but may not make this change (item 18).
    #[error("only the owner may make this change to list {}", .0.0)]
    OwnerOnly(ListId),
    /// No Instance the OPAC shows has this number (item 19).
    #[error("there is no Instance {}", .0.0)]
    UnknownInstance(InstanceId),
    /// No link has this key, or it was used or is past its time (item 23).
    #[error("the link no longer works")]
    LinkGone,
    /// The patron accepting a link owns its list (item 23).
    #[error("list {} is the patron's own", .0.0)]
    OwnList(ListId),
    /// The patron accepting a link shares its list already (item 23).
    #[error("list {} is shared with the patron already", .0.0)]
    AlreadyShared(ListId),
    /// The patron named does not share the list (items 24 and 25).
    #[error("patron {} does not share the list", .0.0)]
    NotSharee(PatronId),
    /// The owner asked to leave their own list (item 24).
    #[error("the owner cannot leave list {}", .0.0)]
    OwnerStays(ListId),
}

impl PatronListRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Invalid(refusal) => refusal.message_key(),
            Self::Unknown(_) => "list-error-unknown",
            Self::OwnerOnly(_) => "list-error-owner-only",
            Self::UnknownInstance(_) => "list-error-unknown-instance",
            Self::LinkGone => "list-error-link-gone",
            Self::OwnList(_) => "list-error-own-list",
            Self::AlreadyShared(_) => "list-error-already-shared",
            Self::NotSharee(_) => "list-error-not-sharee",
            Self::OwnerStays(_) => "list-error-owner-stays",
        }
    }
}

/// A storage failure, or a refusal, while reading or changing patron lists.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatronListsError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] PatronListRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("patron lists unavailable: {0}")]
    Unavailable(String),
}

/// One line of a patron's "My lists" (item 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronListLine {
    /// The list.
    pub id: ListId,
    /// Its name.
    pub name: String,
    /// Its sort.
    pub sort: ListSort,
    /// Whether the patron owns it or it is shared with them.
    pub standing: ListStanding,
    /// Who may add and remove titles.
    pub who_may_change: WhoMayChange,
    /// The owner's given name, for a list shared with the patron.
    pub owner_name: Option<String>,
    /// Its entries, those hidden from the OPAC included; the pages count what readers see.
    pub entries: u32,
}

/// A patron list with its entries, as one of its patrons may see it (item 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronList {
    /// The list.
    pub id: ListId,
    /// Its name.
    pub name: String,
    /// Its sort.
    pub sort: ListSort,
    /// Who may add and remove titles.
    pub who_may_change: WhoMayChange,
    /// How the reading patron stands to it: owner or sharee.
    pub standing: ListStanding,
    /// The owner's given name, for a list shared with the reading patron.
    pub owner_name: Option<String>,
    /// When it was created.
    pub created_at: Timestamp,
    /// When its entries last changed.
    pub changed_at: Timestamp,
    /// Its entries, the one added last first, as stored; the pages sort them.
    pub entries: Vec<ListEntry>,
    /// The patrons it is shared with, by given name, for its owner; empty for a sharee
    /// (item 24).
    pub sharees: Vec<ListSharee>,
}

/// A patron a list is shared with, as its owner sees them (item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListSharee {
    /// The patron.
    pub patron: PatronId,
    /// Their given name.
    pub name: Option<String>,
    /// When they accepted.
    pub accepted_at: Timestamp,
}

/// A list as an invitation link shows it to the patron who opens it (item 23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    /// The list.
    pub list: ListId,
    /// Its name.
    pub name: String,
    /// Its owner's given name.
    pub owner_name: Option<String>,
}

/// Patrons' own lists, read and changed.
pub trait PatronLists: Send + Sync {
    /// The lists `patron` owns, then those shared with them, each by name without regard
    /// to case, then by number (item 15).
    ///
    /// # Errors
    /// [`PatronListsError::Unavailable`] when storage fails.
    fn patron_lists(&self, patron: PatronId) -> Result<Vec<PatronListLine>, PatronListsError>;

    /// List `id` as `patron` sees it, or `None` when they neither own nor share it or it
    /// does not exist (item 17).
    ///
    /// # Errors
    /// [`PatronListsError::Unavailable`] when storage fails.
    fn patron_list(
        &self,
        patron: PatronId,
        id: ListId,
    ) -> Result<Option<PatronList>, PatronListsError>;

    /// How many links of list `id` wait at `at`, when `patron` owns it; 0 otherwise
    /// (item 22).
    ///
    /// # Errors
    /// [`PatronListsError::Unavailable`] when storage fails.
    fn waiting_links(
        &self,
        patron: PatronId,
        id: ListId,
        at: Timestamp,
    ) -> Result<usize, PatronListsError>;

    /// The list of the link whose key has hash `key_hash`, when the link still works at
    /// `at` (item 23).
    ///
    /// # Errors
    /// [`PatronListsError::Unavailable`] when storage fails.
    fn invitation(
        &self,
        key_hash: &str,
        at: Timestamp,
    ) -> Result<Option<Invitation>, PatronListsError>;

    /// Applies `command` for its patron, waiting for the writer.
    ///
    /// # Errors
    /// [`PatronListsError::Refused`] with the reason, [`PatronListsError::Busy`] or
    /// [`PatronListsError::Unavailable`].
    fn change_patron_list(
        &self,
        command: PatronListCommand,
    ) -> Result<PatronListOutput, PatronListsError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_audit_keeps_the_patron_the_list_and_the_kind_of_change_only() {
        let command = PatronListCommand {
            patron: PatronId(7),
            change: PatronListChange::Add {
                list: ListId(3),
                instances: vec![InstanceId(40)],
            },
            at: Timestamp::UNIX_EPOCH,
        };
        assert_eq!(command.kind(), "opac.change_patron_list");
        assert_eq!(command.audited(), (PatronId(7), Some(ListId(3)), "add"));
        let created = PatronListCommand {
            change: PatronListChange::Create {
                name: ListName::parse("Para as férias").unwrap(),
                sort: ListSort::Title,
                instances: vec![InstanceId(40)],
            },
            ..command
        };
        assert_eq!(created.audited(), (PatronId(7), None, "create"));
        let accepted = PatronListCommand {
            change: PatronListChange::Accept {
                key_hash: "ab".repeat(32),
            },
            ..created
        };
        assert_eq!(accepted.audited(), (PatronId(7), None, "accept"));
    }

    #[test]
    fn every_refusal_has_its_own_message() {
        let refusals = [
            PatronListRefusal::Invalid(ListRefusal::NameTaken),
            PatronListRefusal::Unknown(ListId(1)),
            PatronListRefusal::OwnerOnly(ListId(1)),
            PatronListRefusal::UnknownInstance(InstanceId(1)),
            PatronListRefusal::LinkGone,
            PatronListRefusal::OwnList(ListId(1)),
            PatronListRefusal::AlreadyShared(ListId(1)),
            PatronListRefusal::NotSharee(PatronId(1)),
            PatronListRefusal::OwnerStays(ListId(1)),
        ];
        let keys: std::collections::BTreeSet<_> = refusals
            .iter()
            .map(|refusal| refusal.message_key())
            .collect();
        assert_eq!(keys.len(), refusals.len());
    }
}
