// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving an Instance to another Work (docs/specs/catalog/moving.md, §4 and §5).

use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use serde::{Deserialize, Serialize};

use crate::catalog::{CatalogReadError, CatalogReader};
use crate::item_move;
use crate::listing::{CatalogListing, FamilyHead};

/// `catalog.move_instance`: an Instance, read at `version`, goes to the Work `to` with its
/// Items; `emptied` says what becomes of its Work if it was the last Instance (item 14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceMove {
    /// The Instance.
    pub instance: InstanceId,
    /// The Instance's `row_version` when the screen read it.
    pub version: i64,
    /// The destination Work.
    pub to: WorkId,
    /// What to do with the source Work if the move leaves it without Instances.
    pub emptied: EmptiedWork,
}

/// The answer to "Remove the Work?" (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmptiedWork {
    /// The Work stays, as a family with no Instance.
    Keep,
    /// The Work is deleted, and its Hub if it was the Hub's last Work.
    Remove,
}

/// What a move deleted besides moving the Instance (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    /// Nothing: the source Work stays.
    Nothing,
    /// The emptied source Work.
    Work,
    /// The emptied source Work and its Hub, which had no other Work.
    WorkAndHub(HubId),
}

/// A Work as the move dialog names it (item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveWork {
    /// The Work.
    pub id: WorkId,
    /// Its title.
    pub title: String,
    /// Its main agent, as the heading reads.
    pub agent: Option<String>,
    /// The family it is listed in: its Hub, or itself.
    pub family: FamilyHead,
    /// The title the family sorts by: the Hub's, or the Work's.
    pub family_title: String,
}

/// What the move dialog shows of the Instance before it moves (item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovingInstance {
    /// The Instance.
    pub instance: InstanceId,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// Its title.
    pub title: String,
    /// Place, publisher and date of publication, as stored.
    pub place: Option<String>,
    /// Publisher.
    pub publisher: Option<String>,
    /// Date.
    pub date: Option<String>,
    /// Its Items, which move with it.
    pub items: usize,
    /// The Work it belongs to now.
    pub from: MoveWork,
    /// Whether it is that Work's only Instance, so the move empties the Work.
    pub last: bool,
    /// Whether another Work relates to the source Work, which then cannot be removed
    /// (item 21).
    pub related: bool,
}

/// The prefix of a Work number as the canvas and the RDF export write it.
const WORK_PREFIX: &str = "bf:Work/";

/// The Work named by what was typed or dropped for the destination (item 24):
/// `bf:Work/{id}`; else the Work of the Instance the text names by item 11's rule. `None`
/// when nothing matches; whether a number names a stored Work is for the caller to read.
///
/// # Errors
///
/// When storage fails.
pub fn destination<L, C>(
    listing: &L,
    catalog: &C,
    text: &str,
) -> Result<Option<WorkId>, CatalogReadError>
where
    L: CatalogListing + ?Sized,
    C: CatalogReader + ?Sized,
{
    let text = text.trim();
    if let Some(number) = text.strip_prefix(WORK_PREFIX) {
        return Ok(item_move::record_number(number).map(|id| WorkId(id.0)));
    }
    let Some(instance) = item_move::destination(listing, text)? else {
        return Ok(None);
    };
    Ok(catalog.instance(instance)?.map(|view| view.work))
}
