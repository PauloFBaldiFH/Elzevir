// SPDX-License-Identifier: GPL-3.0-or-later
//! The writer queue as the staff screen's editor (docs/specs/catalog/editing.md, items 16
//! to 24).

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::staff::StaffId;

use crate::{CommandFailed, ElzevirStore, SubmitError};

impl CatalogEditor for ElzevirStore {
    fn apply(&self, actor: StaffId, edit: Edit) -> Result<CatalogOutput, EditFailed> {
        let command = match edit {
            Edit::Work(update) => CatalogCommand::UpdateWork(Box::new(update)),
            Edit::ConfirmIdentifiers(changes) => CatalogCommand::ConfirmIdentifiers(changes),
            Edit::ConfirmIdentifier(change) => CatalogCommand::ConfirmIdentifier(change),
            Edit::Instance(update) => CatalogCommand::UpdateInstance(Box::new(update)),
            Edit::NewRecord(record) => CatalogCommand::AddRecord(record),
            Edit::NewPart(part) => CatalogCommand::AddPart(part),
            Edit::NewInstance(new) => CatalogCommand::AddInstance(new),
            Edit::NewExpression(new) => CatalogCommand::AddExpression(new),
            Edit::NewRelatedWork(new) => CatalogCommand::AddRelatedWork(new),
            Edit::Items(update) => CatalogCommand::SaveItems(update),
            Edit::MoveItem(movement) => CatalogCommand::MoveItem(movement),
            Edit::MoveInstance(movement) => CatalogCommand::MoveInstance(movement),
            Edit::BatchItems(change) => CatalogCommand::ChangeItems(change),
            Edit::ItemList(change) => CatalogCommand::ChangeItemList(change),
            Edit::DeleteItems(deletion) => CatalogCommand::DeleteItems(deletion),
            Edit::DeleteBlock(deletion) => CatalogCommand::DeleteBlock(deletion),
            Edit::Restore(restore) => CatalogCommand::Restore(restore),
            Edit::RestoreDeletion(restore) => CatalogCommand::RestoreDeletion(restore),
            Edit::FinishCataloging(instance) => CatalogCommand::FinishCataloging(instance),
            Edit::AddDeskRecord(record) => CatalogCommand::AddDeskRecord(record),
            Edit::ReviewDeskRecord(review) => CatalogCommand::ReviewDeskRecord(review),
            Edit::PurgeDeletion(purge) => CatalogCommand::PurgeDeletion(purge),
            Edit::UndoSave(undo) => CatalogCommand::UndoSave(undo),
            Edit::SavedList(change) => CatalogCommand::ChangeSavedList(change),
            Edit::SavedSearch(change) => CatalogCommand::ChangeSavedSearch(change),
            Edit::Registry(change) => CatalogCommand::ChangeRegistry(change),
            Edit::Statements(edit) => CatalogCommand::EditStatements(edit),
            Edit::Agent(update) => CatalogCommand::UpdateAgent(update),
            Edit::Link(link) => CatalogCommand::LinkAuthority(link),
            Edit::Unlink(unlink) => CatalogCommand::UnlinkAuthority(unlink),
            Edit::NameInWork(change) => CatalogCommand::NameInWork(change),
            Edit::Merge(merge) => CatalogCommand::MergeAuthorities(merge),
            Edit::Distinct(marked) => CatalogCommand::MarkDistinct(marked),
            Edit::DeleteUnused(deletion) => CatalogCommand::DeleteAuthorities(deletion),
            Edit::LinkToRecords(linking) => CatalogCommand::LinkToRecords(linking),
            Edit::HubToSeries(change) => CatalogCommand::HubToSeries(change),
            Edit::Subject(update) => CatalogCommand::UpdateSubject(update),
            Edit::Inventory(scan) => CatalogCommand::Inventory(scan),
        };
        let pending = self
            .submit_as(actor.0, WriteCommand::Catalog(command))
            .map_err(|error| match error {
                SubmitError::Busy => EditFailed::Busy,
                SubmitError::Closed => EditFailed::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Catalog(output)) => Ok(output),
            Ok(_) => Err(EditFailed::Unavailable(
                "the writer answered an edit with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => {
                Err(EditFailed::Refused(refusal))
            }
            Err(failure) => Err(EditFailed::Unavailable(failure.to_string())),
        }
    }
}
