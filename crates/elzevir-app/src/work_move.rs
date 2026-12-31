// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving a Work to another Hub or out of its own (docs/specs/catalog/moving.md, §5b).

use elzevir_domain::catalog::{HubId, WorkId};
use serde::{Deserialize, Serialize};

use crate::block_deletion::Neighbor;

/// `catalog.move_work`: a Work, read at `version`, goes to the Hub `to`, or to none; `emptied`
/// says what becomes of its Hub if it was the last Work (item 33).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkMove {
    /// The Work.
    pub work: WorkId,
    /// The Work's `row_version` when the screen read it.
    pub version: i64,
    /// The destination Hub; `None` takes the Work out of its Hub.
    pub to: Option<HubId>,
    /// What to do with the Hub it leaves if the move leaves it without Works.
    pub emptied: EmptiedHub,
}

/// What becomes of a Hub without Works (item 34).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmptiedHub {
    /// The Hub stays, without Works.
    Keep,
    /// The Hub goes to the bin.
    Remove,
}

/// What the dialog shows of the Work before it moves (item 42).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovingWork {
    /// The Work.
    pub work: WorkId,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// Its title.
    pub title: String,
    /// Its main agent, as the heading reads.
    pub agent: Option<String>,
    /// The Hub it is in.
    pub from: Option<LeftHub>,
}

/// The Hub a Work would leave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftHub {
    /// The Hub.
    pub hub: HubId,
    /// Its title.
    pub title: String,
    /// Whether the Work is its only one, so the move empties it.
    pub last: bool,
    /// Another block that links to it, which keeps it in the catalog.
    pub kept_by: Option<Neighbor>,
}
