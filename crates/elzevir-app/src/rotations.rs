// SPDX-License-Identifier: GPL-3.0-or-later
//! Rotations, which take Items from branch to branch on a plan, and the limit of Items by
//! branch (docs/specs/circulation/rotation.md).
//!
//! Koha: `Koha::StockRotationRota`, `circ/stockrotation.pl` and `Koha::Library::FloatLimit`.

use std::collections::BTreeSet;

use elzevir_domain::catalog::{BranchId, ItemId, PolicyId};
use elzevir_domain::rotation::{MAX_STAGE_DAYS, MoveReason, Stage, StageId};
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::read_mark::ReadMark;
use crate::staff::{Permission, StaffId};

/// The most rotations a library keeps.
pub const MAX_ROTATIONS: usize = 200;
/// Most characters of the name of a rotation.
pub const MAX_ROTATION_NAME: usize = 100;
/// Most characters of its note.
pub const MAX_ROTATION_NOTE: usize = 500;
/// The most stages of a rotation.
pub const MAX_STAGES: usize = 100;
/// The most Items added, taken out or sent at a time.
pub const MAX_AT_A_TIME: usize = 1_000;
/// Items on one page of a list.
pub const ROTATION_PAGE_SIZE: usize = 50;
/// The highest limit of Items at a branch.
pub const MAX_ITEM_LIMIT: u32 = 1_000_000;

/// A rotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RotationId(pub i64);

/// What the library says of a rotation (items 2 and 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RotationDetails {
    /// Its name, which no other has.
    pub name: String,
    /// A note for the staff.
    pub note: String,
    /// The first stage follows the last one (Koha: `cyclical`).
    pub starts_again: bool,
    /// Each stage becomes the home branch of the Item, as Koha always does.
    pub changes_home: bool,
}

impl RotationDetails {
    /// The details as stored, with their texts trimmed.
    ///
    /// # Errors
    ///
    /// The name or the note is not taken.
    pub fn checked(&self) -> Result<Self, RotationRefusal> {
        let (name, note) = (self.name.trim(), self.note.trim());
        let length = name.chars().count();
        if length == 0 || length > MAX_ROTATION_NAME || name.chars().any(char::is_control) {
            return Err(RotationRefusal::BadName);
        }
        if note.chars().count() > MAX_ROTATION_NOTE {
            return Err(RotationRefusal::LongNote);
        }
        Ok(Self {
            name: name.to_owned(),
            note: note.to_owned(),
            ..*self
        })
    }
}

/// A stage as the library leaves it (item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageEntry {
    /// The stage that is changed; none adds one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    /// The branch.
    pub branch: BranchId,
    /// For how many days.
    pub days: u16,
}

/// A change of the rotations, or of the Items on them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RotationCommand {
    /// Adds a rotation, off and with no stage.
    Add(RotationDetails),
    /// Changes what is said of one.
    Change {
        /// The rotation.
        rotation: RotationId,
        /// The version the change was made over.
        row_version: i64,
        /// What is said of it.
        details: RotationDetails,
    },
    /// Switches it on or off.
    Switch {
        /// The rotation.
        rotation: RotationId,
        /// The version the change was made over.
        row_version: i64,
        /// Whether it is left on.
        on: bool,
    },
    /// Leaves it with these stages, in this order (item 15).
    SetStages {
        /// The rotation.
        rotation: RotationId,
        /// The version the change was made over.
        row_version: i64,
        /// Every stage it is left with.
        stages: Vec<StageEntry>,
    },
    /// Removes it, and leaves its Items where they stand.
    Remove {
        /// The rotation.
        rotation: RotationId,
        /// The version the person read.
        row_version: i64,
    },
    /// Adds Items at the first stage, or moves them from another rotation (item 5).
    AddItems {
        /// The rotation.
        rotation: RotationId,
        /// Their barcodes, as typed or scanned.
        barcodes: Vec<String>,
        /// Today.
        today: Date,
    },
    /// Takes Items out of it.
    RemoveItems {
        /// The rotation.
        rotation: RotationId,
        /// The Items.
        items: Vec<ItemId>,
    },
    /// Keeps an Item at its stage for the same days once more, or takes that back (item 14).
    KeepLonger {
        /// The rotation.
        rotation: RotationId,
        /// The Item.
        item: ItemId,
        /// Today.
        today: Date,
    },
    /// Sends the Items of a branch that are due (item 11).
    Send {
        /// The branch they stand at.
        from: BranchId,
        /// The Items ticked.
        items: Vec<ItemId>,
        /// When, in the library's time zone.
        at: Zoned,
    },
}

impl RotationCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "rotation.add",
            Self::Change { .. } => "rotation.change",
            Self::Switch { .. } => "rotation.switch",
            Self::SetStages { .. } => "rotation.set_stages",
            Self::Remove { .. } => "rotation.remove",
            Self::AddItems { .. } => "rotation.add_items",
            Self::RemoveItems { .. } => "rotation.remove_items",
            Self::KeepLonger { .. } => "rotation.keep_longer",
            Self::Send { .. } => "rotation.send",
        }
    }

    /// The branch of the desk, when it is of one.
    #[must_use]
    pub const fn branch(&self) -> Option<BranchId> {
        match self {
            Self::Send { from, .. } => Some(*from),
            Self::Add(_)
            | Self::Change { .. }
            | Self::Switch { .. }
            | Self::SetStages { .. }
            | Self::Remove { .. }
            | Self::AddItems { .. }
            | Self::RemoveItems { .. }
            | Self::KeepLonger { .. } => None,
        }
    }

    /// The permission it needs (item 16).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Add(_)
            | Self::Change { .. }
            | Self::Switch { .. }
            | Self::SetStages { .. }
            | Self::Remove { .. } => Permission::RotationPlans,
            Self::AddItems { .. } | Self::RemoveItems { .. } | Self::KeepLonger { .. } => {
                Permission::RotationItems
            }
            Self::Send { .. } => Permission::OperateDesk,
        }
    }

    /// The rotation it is about; those of what is sent are in the output.
    #[must_use]
    pub const fn rotation(&self) -> Option<RotationId> {
        match self {
            Self::Add(_) | Self::Send { .. } => None,
            Self::Change { rotation, .. }
            | Self::Switch { rotation, .. }
            | Self::SetStages { rotation, .. }
            | Self::Remove { rotation, .. }
            | Self::AddItems { rotation, .. }
            | Self::RemoveItems { rotation, .. }
            | Self::KeepLonger { rotation, .. } => Some(*rotation),
        }
    }

    /// The command as stored: its texts trimmed, its stages and numbers checked.
    ///
    /// # Errors
    ///
    /// Why it is not taken.
    pub fn checked(&self) -> Result<Self, RotationRefusal> {
        let mut checked = self.clone();
        match &mut checked {
            Self::Add(details) | Self::Change { details, .. } => *details = details.checked()?,
            Self::SetStages { stages, .. } => {
                if stages.len() > MAX_STAGES {
                    return Err(RotationRefusal::TooManyStages);
                }
                let days = 1..=MAX_STAGE_DAYS;
                if stages.iter().any(|stage| !days.contains(&stage.days)) {
                    return Err(RotationRefusal::BadDays);
                }
            }
            Self::AddItems { barcodes, .. } => {
                barcodes.retain_mut(|barcode| {
                    *barcode = barcode.trim().to_owned();
                    !barcode.is_empty()
                });
                chosen(barcodes.len())?;
            }
            Self::RemoveItems { items, .. } | Self::Send { items, .. } => {
                items.sort_unstable();
                items.dedup();
                chosen(items.len())?;
            }
            Self::Switch { .. } | Self::Remove { .. } | Self::KeepLonger { .. } => {}
        }
        Ok(checked)
    }
}

const fn chosen(items: usize) -> Result<(), RotationRefusal> {
    match items {
        0 => Err(RotationRefusal::NoItems),
        1..=MAX_AT_A_TIME => Ok(()),
        _ => Err(RotationRefusal::TooManyItems),
    }
}

/// What a command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RotationOutput {
    /// The rotation added, changed or removed.
    Rotation(RotationId),
    /// Items were added.
    Added {
        /// The Items, those that were already on it too.
        items: Vec<ItemId>,
        /// The barcodes no Item has.
        unknown: Vec<String>,
    },
    /// Items were taken out.
    Removed(Vec<ItemId>),
    /// An Item stays longer, or no more.
    Kept(ItemId),
    /// Items were sent.
    Sent(SentOnPlan),
}

/// What sending the Items of a branch did (item 11).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SentOnPlan {
    /// The Items that left.
    pub sent: Vec<ItemId>,
    /// Those whose next stage is at this same branch, or whose plan ended here.
    pub stayed: Vec<ItemId>,
    /// Those that were no longer due, or stand elsewhere by now.
    pub changed: u32,
    /// Those a hold waits for.
    pub held: u32,
    /// Those a limit between branches does not let go.
    pub barred: u32,
    /// The rotations they are on.
    pub rotations: Vec<RotationId>,
}

/// Why a command did not happen. Nothing was written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RotationRefusal {
    /// The name is missing or too long.
    #[error("a rotation needs a name of 1 to {MAX_ROTATION_NAME} characters")]
    BadName,
    /// Another rotation has the name.
    #[error("another rotation has this name")]
    NameTaken,
    /// The note is too long.
    #[error("the note has more than {MAX_ROTATION_NOTE} characters")]
    LongNote,
    /// The library keeps as many as it may.
    #[error("the library has {MAX_ROTATIONS} rotations already")]
    TooManyRotations,
    /// No rotation has this number.
    #[error("no such rotation")]
    UnknownRotation,
    /// Somebody changed it since it was read.
    #[error("the rotation was changed meanwhile")]
    Stale,
    /// A stage is of a branch that does not exist, or is not of this rotation.
    #[error("no such stage or branch")]
    UnknownStage,
    /// Too many stages.
    #[error("a rotation has at most {MAX_STAGES} stages")]
    TooManyStages,
    /// The days of a stage are not taken.
    #[error("an item stands at a stage from 1 to {MAX_STAGE_DAYS} days")]
    BadDays,
    /// A stage taken out has Items.
    #[error("{items} items are at the stage at {branch}")]
    StageInUse {
        /// The name of its branch.
        branch: String,
        /// How many.
        items: u64,
    },
    /// It has no stage.
    #[error("the rotation has no stage")]
    NoStage,
    /// No Item was chosen.
    #[error("no item was chosen")]
    NoItems,
    /// Too many Items at a time.
    #[error("at most {MAX_AT_A_TIME} items at a time")]
    TooManyItems,
    /// The Item is not on this rotation.
    #[error("the item is not on this rotation")]
    NotOnIt,
    /// The Item is on its way to its first stage, and there is none to go back to.
    #[error("the item did not arrive at its first stage yet")]
    NotArrived,
}

/// A rotation on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rotation {
    /// The rotation.
    pub id: RotationId,
    /// Its version.
    pub row_version: i64,
    /// What is said of it.
    pub details: RotationDetails,
    /// Whether it is on.
    pub on: bool,
    /// Its stages, in order.
    pub stages: Vec<StageSeen>,
}

impl Rotation {
    /// How many Items are on it.
    #[must_use]
    pub fn items(&self) -> u64 {
        self.stages.iter().map(|stage| stage.items).sum()
    }
}

/// A stage with what its page says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageSeen {
    /// The stage.
    pub stage: Stage,
    /// The name of its branch.
    pub branch_name: String,
    /// The Items that are at it, or on their way to it.
    pub items: u64,
}

/// An Item on a rotation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotatingItem {
    /// The Item.
    pub item: ItemId,
    /// Its barcode.
    pub barcode: Option<String>,
    /// The title of its Instance.
    pub title: String,
    /// Its call number.
    pub call_number: Option<String>,
    /// The name of its shelf.
    pub location: Option<String>,
    /// The stage it is at, or on its way to.
    pub stage: StageId,
    /// The name of the branch where it stands, or that it left.
    pub stands_at: String,
    /// It is on its way.
    pub travels: bool,
    /// It is on loan.
    pub on_loan: bool,
    /// The day it arrived at the stage.
    pub since: Option<Date>,
    /// The day it is due to leave it.
    pub leaves_on: Option<Date>,
    /// It stays for the same days once more.
    pub longer: bool,
}

/// What the plan asks of an Item that stands at a branch (items 6, 7 and 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueItem {
    /// The Item.
    pub item: RotatingItem,
    /// Its rotation.
    pub rotation: RotationId,
    /// The name of the rotation.
    pub rotation_name: String,
    /// Where it goes.
    pub goes: DueMove,
    /// A limit between branches does not let it go.
    pub barred: bool,
}

/// Where a due Item goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DueMove {
    /// To a stage.
    Stage {
        /// The name of its branch.
        branch: String,
        /// Why.
        why: MoveReason,
    },
    /// Its plan ended: back to its home branch.
    Home {
        /// The name of the branch.
        branch: String,
    },
    /// Its plan ended where it stays.
    Nowhere,
}

/// A page of Items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotationPage<T> {
    /// The Items of the page.
    pub rows: Vec<T>,
    /// How many there are.
    pub total: usize,
}

/// The rotations could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RotationError {
    /// It was refused.
    #[error(transparent)]
    Refused(#[from] RotationRefusal),
    /// The account may not do it.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("rotations unavailable: {0}")]
    Unavailable(String),
}

/// Port: the rotations. The store implements it.
pub trait Rotations: Send + Sync {
    /// The rotations, by name.
    ///
    /// # Errors
    ///
    /// [`RotationError::Unavailable`] when storage fails.
    fn rotations(&self) -> Result<Vec<Rotation>, RotationError>;

    /// The Items on a rotation, by stage and title, from the one at `offset`, at most
    /// [`ROTATION_PAGE_SIZE`].
    ///
    /// # Errors
    ///
    /// [`RotationError::Unavailable`] when storage fails.
    fn rotating(
        &self,
        rotation: RotationId,
        offset: usize,
    ) -> Result<RotationPage<RotatingItem>, RotationError>;

    /// The Items that stand at `branch` and are due on `today`, in the order of the shelves,
    /// from the one at `offset`, at most [`ROTATION_PAGE_SIZE`].
    ///
    /// # Errors
    ///
    /// [`RotationError::Unavailable`] when storage fails.
    fn to_send(
        &self,
        branch: BranchId,
        today: Date,
        offset: usize,
    ) -> Result<RotationPage<DueItem>, RotationError>;

    /// Changes the rotations, for the staff account `actor`.
    ///
    /// # Errors
    ///
    /// [`RotationError::Refused`] says why it did not happen.
    fn change_rotations(
        &self,
        actor: StaffId,
        command: RotationCommand,
    ) -> Result<RotationOutput, RotationError>;
}

/// The limits of Items of one policy by branch, which replace its former ones (item 20).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLimitsChange {
    /// The policy.
    pub policy: PolicyId,
    /// The branches with a limit, and how many Items each.
    pub limits: Vec<(BranchId, u32)>,
    /// What the form had read, so that someone else's change is not undone.
    #[serde(default)]
    pub read: Option<ReadMark>,
}

/// The mark of the limits of Items of a policy, in whatever order they come.
#[must_use]
pub fn item_limits_mark(limits: &[(BranchId, u32)]) -> ReadMark {
    ReadMark::of(&limits.iter().collect::<BTreeSet<_>>())
}

impl ItemLimitsChange {
    /// Whether each branch is there once and its limit is taken.
    #[must_use]
    pub fn is_sound(&self) -> bool {
        let mut branches: Vec<BranchId> = self.limits.iter().map(|(branch, _)| *branch).collect();
        branches.sort_unstable();
        branches.dedup();
        branches.len() == self.limits.len()
            && self.limits.iter().all(|(_, most)| *most <= MAX_ITEM_LIMIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROTATION: RotationId = RotationId(1);

    fn details(name: &str) -> RotationDetails {
        RotationDetails {
            name: name.to_owned(),
            note: "  ".to_owned(),
            starts_again: true,
            changes_home: false,
        }
    }

    #[test]
    fn a_name_is_trimmed_and_needed() {
        let kept = details("  Large print ").checked().unwrap();
        assert_eq!(
            (kept.name.as_str(), kept.note.as_str()),
            ("Large print", "")
        );
        for bad in ["", "  ", "a\nb", &"x".repeat(MAX_ROTATION_NAME + 1)] {
            assert_eq!(details(bad).checked(), Err(RotationRefusal::BadName));
        }
    }

    #[test]
    fn stages_and_barcodes_are_checked() {
        let stages = |days| RotationCommand::SetStages {
            rotation: ROTATION,
            row_version: 1,
            stages: vec![StageEntry {
                id: None,
                branch: BranchId(1),
                days,
            }],
        };
        assert!(stages(MAX_STAGE_DAYS).checked().is_ok());
        for bad in [0, MAX_STAGE_DAYS + 1] {
            assert_eq!(stages(bad).checked(), Err(RotationRefusal::BadDays));
        }
        let add = |barcodes: Vec<String>| {
            RotationCommand::AddItems {
                rotation: ROTATION,
                barcodes,
                today: jiff::civil::date(2027, 1, 4),
            }
            .checked()
        };
        let Ok(RotationCommand::AddItems { barcodes, .. }) =
            add(vec![" 1 ".to_owned(), String::new(), "2".to_owned()])
        else {
            panic!("refused");
        };
        assert_eq!(barcodes, ["1", "2"]);
        assert_eq!(add(vec![" ".to_owned()]), Err(RotationRefusal::NoItems));
        assert_eq!(
            add(vec!["1".to_owned(); MAX_AT_A_TIME + 1]),
            Err(RotationRefusal::TooManyItems)
        );
    }

    #[test]
    fn a_branch_has_one_limit_of_a_policy() {
        let change = |limits| ItemLimitsChange {
            policy: PolicyId(1),
            limits,
            read: None,
        };
        assert!(change(vec![(BranchId(1), 0), (BranchId(2), MAX_ITEM_LIMIT)]).is_sound());
        assert!(!change(vec![(BranchId(1), 1), (BranchId(1), 2)]).is_sound());
        assert!(!change(vec![(BranchId(1), MAX_ITEM_LIMIT + 1)]).is_sound());
    }
}
