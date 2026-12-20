// SPDX-License-Identifier: GPL-3.0-or-later
//! Advisory checks for shared call numbers. Never allocate a shelf position.

use serde::{Deserialize, Serialize};

/// Where another Item could share this mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShelfArea {
    /// All home branches.
    Library,
    /// The owning branch.
    #[default]
    Branch,
    /// One collection within the owning branch.
    Collection,
    /// Local policy allows arbitrary sharing.
    Off,
}

/// One distinct comparison, after discarding irrelevant location fields.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShelfProbe {
    /// Generated call number.
    pub number: String,
    /// None for library-wide comparison.
    pub branch: Option<i64>,
    /// Whether to compare the collection, including an unassigned collection.
    pub within_collection: bool,
    /// None for an unassigned collection.
    pub collection: Option<i64>,
}

/// Why a different Instance deserves review.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShelfKind {
    /// Another Instance of the same Work.
    Instance,
    /// Different Works linked to the same primary agent.
    Agent,
    /// Other Works, including unknown agents.
    Work,
}

/// Count and one representative per kind. Copies do not inflate the count.
#[derive(Clone, Debug, Serialize)]
pub struct ShelfMatch {
    /// Relationship to the current Instance.
    pub kind: ShelfKind,
    /// Distinct other Instances.
    pub count: i64,
    /// Example Instance identifier.
    pub instance: i64,
    /// Title proper.
    pub title: String,
    /// Edition statement if known.
    pub edition: Option<String>,
}
