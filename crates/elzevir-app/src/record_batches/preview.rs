// SPDX-License-Identifier: GPL-3.0-or-later
//! What a batch would do, before it does it, and what one did
//! (docs/specs/catalog/record-batches.md, items 26 to 32).

use std::collections::BTreeSet;

use elzevir_domain::catalog::{BatchId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::Timestamp;
use jiff::civil::Date;

use super::undoing::BatchUndoing;
use super::{
    ChangeTemplate, Decision, MAX_RECORDS, Obstacle, PropertyValue, RecordChange, SeenRecord,
    values,
};
use crate::catalog::CatalogReadError;
use crate::entity_image::EntityImage;
use crate::listing::{Family, FamilyHead};

/// Most records the preview shows one by one (item 29).
pub const PREVIEW_ROWS: usize = 50;

/// Batches on one page of their list (item 41).
pub const BATCH_PAGE: usize = 50;

/// How many records are read at a time, so that no more images than these are in memory.
const READ_AT_ONCE: usize = 200;

/// A Work or an Instance as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadBlock {
    /// Its number and its version.
    pub seen: SeenRecord,
    /// Its title.
    pub title: String,
    /// Its place in the catalog.
    pub family: FamilyHead,
    /// What it says of itself.
    pub image: EntityImage,
}

/// A record a batch left as it was (item 31).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftRecord {
    /// The Work or the Instance.
    pub block: EntityRef,
    /// Its title now; `None` when it is no longer in the catalog.
    pub title: Option<String>,
    /// Its place in the catalog, when it is there.
    pub family: Option<FamilyHead>,
    /// Why it was left.
    pub obstacle: Obstacle,
}

/// A batch as the register has it (item 31).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordBatchView {
    /// Its number.
    pub batch: BatchId,
    /// What was asked.
    pub change: RecordChange,
    /// The login of who asked.
    pub author: String,
    /// When it began.
    pub started: Timestamp,
    /// When it ended; `None` when it stopped midway or is still going on.
    pub finished: Option<Timestamp>,
    /// How many records it was asked for.
    pub asked: usize,
    /// How many it changed.
    pub changed: usize,
    /// The ones it left.
    pub left: Vec<LeftRecord>,
    /// When its undoing ended, and the login of who asked for it.
    pub undone: Option<(Timestamp, String)>,
    /// How many records an undoing may still give back.
    pub kept: usize,
    /// When what was kept for its undoing went for good (item 48).
    pub emptied: Option<Timestamp>,
    /// How many went back.
    pub back: usize,
    /// The ones that stayed as they were at the undoing.
    pub stayed: Vec<LeftRecord>,
    /// The ones that went back without something that is no longer there (item 36).
    pub partly: Vec<LeftRecord>,
}

/// A batch in the list of them (item 41).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordBatchLine {
    /// Its number.
    pub batch: BatchId,
    /// What was asked.
    pub change: RecordChange,
    /// The login of who asked.
    pub author: String,
    /// When it began.
    pub started: Timestamp,
    /// How many records it was asked for.
    pub asked: usize,
    /// How many it changed.
    pub changed: usize,
    /// Whether every slice of it ended.
    pub finished: bool,
    /// Whether it was undone.
    pub undone: bool,
}

/// Reads what the screens of the batches show.
pub trait RecordBatchReader: Send + Sync {
    /// The Works of `instances`, each once.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn works_of(&self, instances: &[InstanceId]) -> Result<Vec<WorkId>, CatalogReadError>;

    /// The blocks of these numbers, Works or Instances, in the order given. The ones that
    /// are no longer in the catalog are left out.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn blocks(&self, entity: EntityKind, ids: &[i64]) -> Result<Vec<ReadBlock>, CatalogReadError>;

    /// One batch; `None` when no batch of records has this number.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn record_batch(&self, batch: BatchId) -> Result<Option<RecordBatchView>, CatalogReadError>;

    /// What undoing `batch` would do now, with nothing written (item 38).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn undoing(&self, batch: BatchId) -> Result<BatchUndoing, CatalogReadError>;

    /// The batches of page `page`, from 1, the newest first, and how many there are in all
    /// (item 41).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn record_batches(
        &self,
        page: usize,
    ) -> Result<(Vec<RecordBatchLine>, usize), CatalogReadError>;

    /// The batches that began up to the day `until`, in UTC, and still keep something for
    /// their undoing, the oldest first (item 49).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn past_batches(&self, until: Date) -> Result<Vec<BatchId>, CatalogReadError>;

    /// The templates, by name (item 46).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn change_templates(&self) -> Result<Vec<ChangeTemplate>, CatalogReadError>;
}

/// More records than a batch takes (item 27).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{0} records, and a batch takes {MAX_RECORDS}")]
pub struct TooMany(pub usize);

/// The Works or the Instances of `families`, each once, in their order (item 27).
#[must_use]
pub fn blocks_of(families: &[Family], entity: EntityKind) -> Vec<i64> {
    let works = families.iter().flat_map(|family| &family.works);
    let mut seen = BTreeSet::new();
    let mut ids: Vec<i64> = if entity == EntityKind::Work {
        works.map(|work| work.id.0).collect()
    } else {
        works
            .flat_map(|work| &work.instances)
            .map(|instance| instance.id.0)
            .collect()
    };
    ids.retain(|id| seen.insert(*id));
    ids
}

/// One record that would change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRow {
    /// Its number.
    pub id: i64,
    /// Its title.
    pub title: String,
    /// Its place in the catalog.
    pub family: FamilyHead,
    /// What the property says now; none when the change is of no property.
    pub before: Vec<PropertyValue>,
    /// What it would say.
    pub after: Vec<PropertyValue>,
}

/// What a batch would do (item 29).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Preview {
    /// Every record, with the version read: what the button sends.
    pub seen: Vec<SeenRecord>,
    /// How many would change.
    pub changing: usize,
    /// How many already are as the change would leave them.
    pub right: usize,
    /// How many would be left out, by reason, in the order of [`Obstacle::ALL`].
    pub left: Vec<(Obstacle, usize)>,
    /// The first ones that would change, at most [`PREVIEW_ROWS`].
    pub rows: Vec<PreviewRow>,
}

/// What `change`, already checked, would do with the records `ids`, with the function of the
/// writer (item 18). Writes nothing.
///
/// # Errors
///
/// [`PreviewFailed`].
pub fn preview(
    reader: &dyn RecordBatchReader,
    change: &RecordChange,
    ids: &[i64],
) -> Result<Preview, PreviewFailed> {
    if ids.len() > MAX_RECORDS {
        return Err(TooMany(ids.len()).into());
    }
    for named in change.records_named() {
        if reader.blocks(named.entity, &[named.id])?.is_empty() {
            return Err(PreviewFailed::NamedGone(named));
        }
    }
    let mut preview = Preview::default();
    let mut left = Vec::new();
    for part in ids.chunks(READ_AT_ONCE) {
        let blocks = reader.blocks(change.entity(), part)?;
        left.extend(vec![
            Obstacle::Gone;
            part.len().saturating_sub(blocks.len())
        ]);
        for block in blocks {
            preview.seen.push(block.seen);
            match change.decide(&block.image) {
                Decision::AlreadyRight => preview.right += 1,
                Decision::LeftOut(obstacle) => left.push(obstacle),
                Decision::Changes(_) => {
                    preview.changing += 1;
                    if preview.rows.len() < PREVIEW_ROWS {
                        preview.rows.push(row(change, block));
                    }
                }
            }
        }
    }
    preview.left = Obstacle::ALL
        .into_iter()
        .map(|obstacle| {
            let count = left.iter().filter(|other| **other == obstacle).count();
            (obstacle, count)
        })
        .filter(|(_, count)| *count > 0)
        .collect();
    Ok(preview)
}

fn row(change: &RecordChange, block: ReadBlock) -> PreviewRow {
    let before = change
        .property()
        .map(|property| values(property, &block.image))
        .unwrap_or_default();
    PreviewRow {
        id: block.seen.id,
        title: block.title,
        family: block.family,
        after: change.values_after(&block.image).unwrap_or_default(),
        before,
    }
}

/// Why there is no preview.
#[derive(Debug, thiserror::Error)]
pub enum PreviewFailed {
    /// More records than a batch takes.
    #[error(transparent)]
    TooMany(#[from] TooMany),
    /// The change names a record that is no longer in the catalog (item 45).
    #[error("{0:?} is not in the catalog")]
    NamedGone(EntityRef),
    /// The catalog could not be read.
    #[error(transparent)]
    Unavailable(#[from] CatalogReadError),
}
