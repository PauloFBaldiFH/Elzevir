// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing an import by its number (docs/specs/catalog/undoing-an-import.md, items 15 to 27;
//! ADR 0026, decision 9): each record of the file is a part, which goes back whole or is left
//! whole, with the reason.

use elzevir_domain::catalog::{BatchId, InstanceId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::Timestamp;

use super::register::{ImportCommand, ImportStep};
use crate::catalog::CatalogOutput;
use crate::editing::{CatalogEditor, Edit, EditFailed};
use crate::item_deletion::{DeleteRefusal, KeepRecord};
use crate::staff::StaffId;

/// The most records a slice undoes: the desk waits for one slice, never for the import.
pub const SLICE: usize = 5;

/// The most headings, terms and places a slice looks at once the records are done.
pub const SHARED_SLICE: usize = 100;

/// Why the undoing left a record as it is (items 17 to 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImportObstacle {
    /// It is no longer in the catalog.
    Gone,
    /// It was merged into another record.
    Merged,
    /// Someone changed it after the import.
    Changed,
    /// It has Items the import did not bring.
    OtherItems,
    /// An Item the import brought cannot go.
    Item(DeleteRefusal),
    /// Patrons wait for it.
    OnHold,
    /// Something else keeps it.
    Kept(KeepRecord),
    /// Another Item has now a barcode the import had exchanged.
    BarcodeTaken,
    /// A branch or a policy an Item had is no longer there.
    PlaceMissing,
    /// A course keeps an Item at the branch it is at now.
    InCourse,
    /// An Item is in another place of its branch for some days.
    TakenSomewhere,
    /// It went back, without something it named that is no longer there.
    Partly,
}

impl ImportObstacle {
    /// Every one that says nothing more.
    const PLAIN: [Self; 10] = [
        Self::Gone,
        Self::Merged,
        Self::Changed,
        Self::OtherItems,
        Self::OnHold,
        Self::BarcodeTaken,
        Self::PlaceMissing,
        Self::InCourse,
        Self::TakenSomewhere,
        Self::Partly,
    ];

    /// Every one, in the order the undoing looks for them, with the ones of an Item and of the
    /// record after.
    pub fn all() -> impl Iterator<Item = Self> {
        Self::PLAIN
            .into_iter()
            .chain(DeleteRefusal::ALL.into_iter().map(Self::Item))
            .chain(KeepRecord::ALL.into_iter().map(Self::Kept))
    }

    /// Its name where it is kept.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Gone => "gone".to_owned(),
            Self::Merged => "merged".to_owned(),
            Self::Changed => "changed".to_owned(),
            Self::OtherItems => "other_items".to_owned(),
            Self::OnHold => "on_hold".to_owned(),
            Self::BarcodeTaken => "barcode_taken".to_owned(),
            Self::PlaceMissing => "place_missing".to_owned(),
            Self::InCourse => "in_course".to_owned(),
            Self::TakenSomewhere => "taken_somewhere".to_owned(),
            Self::Partly => "partly".to_owned(),
            Self::Item(refusal) => format!("item:{}", refusal.name()),
            Self::Kept(reason) => format!("kept:{}", reason.name()),
        }
    }

    /// The one a name stands for.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::all().find(|obstacle| obstacle.name() == name)
    }
}

/// What a slice of the undoing did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSlice {
    /// The import.
    pub batch: BatchId,
    /// The records that went back: gone, or as they were before the import.
    pub back: Vec<InstanceId>,
    /// The Works that went with them.
    pub works: Vec<EntityRef>,
    /// The records left as they are, and why.
    pub left: Vec<(InstanceId, ImportObstacle)>,
    /// Whether nothing of the import waits any more.
    pub finished: bool,
}

impl ImportSlice {
    /// Every entity whose history says it: the records that went back, and the Works that went
    /// with them (item 23).
    #[must_use]
    pub fn entities(&self) -> Vec<EntityRef> {
        let records = self.back.iter().map(|record| EntityRef {
            entity: EntityKind::Instance,
            id: record.0,
        });
        records.chain(self.works.iter().copied()).collect()
    }
}

/// What undoing a whole import did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportUndone {
    /// Its number.
    pub batch: BatchId,
    /// How many records went back.
    pub back: usize,
    /// How many stayed as they were.
    pub left: usize,
}

/// Undoes `batch`, slice by slice, each sent after the one before ended (item 24).
///
/// # Errors
/// [`EditFailed`] when there is nothing to undo or a slice is not written; the slices before
/// it stay undone, and asking again goes on from there (item 25).
pub fn undo_import(
    editor: &dyn CatalogEditor,
    actor: StaffId,
    batch: BatchId,
    at: Timestamp,
) -> Result<ImportUndone, EditFailed> {
    let mut done = ImportUndone {
        batch,
        back: 0,
        left: 0,
    };
    loop {
        let command = Edit::Import(ImportCommand::Undo { batch, at });
        let CatalogOutput::Import(ImportStep::Undone(slice)) = editor.apply(actor, command)? else {
            return Err(EditFailed::Unavailable(
                "the writer answered an undoing with another result".to_owned(),
            ));
        };
        done.back += slice.back.len();
        done.left += slice.left.len();
        if slice.finished {
            return Ok(done);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::ImportObstacle;

    #[test]
    fn an_obstacle_is_read_back_by_its_name() {
        let names: BTreeSet<String> = ImportObstacle::all().map(ImportObstacle::name).collect();
        assert_eq!(names.len(), ImportObstacle::all().count());
        for obstacle in ImportObstacle::all() {
            assert_eq!(ImportObstacle::from_name(&obstacle.name()), Some(obstacle));
        }
        assert_eq!(ImportObstacle::from_name("item:other"), None);
    }
}
