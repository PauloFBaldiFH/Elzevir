// SPDX-License-Identifier: GPL-3.0-or-later
//! The record of a removed previous copy: the database, index and settings a restore
//! moved aside before replacing them (docs/specs/operations/backup.md, "The previous
//! copy"; decision D8 of the v7.5 audit).

use serde::{Deserialize, Serialize};

/// Why a previous copy was removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "cause")]
pub enum RemovalCause {
    /// The operator named it and confirmed the removal.
    Confirmed,
    /// It was older than the retention in force, in days.
    Retention {
        /// The retention that applied, in days.
        days: u16,
    },
}

/// One removed previous copy. It names the copy, not its contents: the copy held patron
/// data, which stays out of the audit log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviousCopyRemoval {
    /// The copy's 32-digit hexadecimal identity, the end of its folder name.
    pub id: String,
    /// When the restore made it, RFC 3339 in UTC.
    pub created_at: String,
    /// The bytes it held.
    pub bytes: u64,
    /// Why it was removed.
    #[serde(flatten)]
    pub cause: RemovalCause,
}

/// A previous copy put back in place of the institution's current state. Like a
/// removal, it names the copy and the saved file, never their contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviousCopyPutBack {
    /// The copy's 32-digit hexadecimal identity.
    pub id: String,
    /// When the restore made it, RFC 3339 in UTC.
    pub created_at: String,
    /// The full backup of the state it replaced, made just before.
    pub replaced_state_backup: String,
}

/// Folders that interrupted restores left beside the institution, removed on the
/// operator's confirmation. It names the folders, never their contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreLeftoversRemoval {
    /// The folder names, as `backup leftovers` listed them.
    pub folders: Vec<String>,
    /// The bytes they held.
    pub bytes: u64,
}
