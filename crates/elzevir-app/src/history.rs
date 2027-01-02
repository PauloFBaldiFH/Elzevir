// SPDX-License-Identifier: GPL-3.0-or-later
//! Who changed a Work or an Instance, what and when (docs/specs/catalog/history.md),
//! read from the `audit_log`: each command names the entities it touched, and its JSON
//! says which parts it changed.

use elzevir_domain::catalog::{BatchId, InstanceId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use serde_json::Value as Json;

use crate::authority_linking::RecordLinking;
use crate::authority_unlink::LinkedAuthority;
use crate::authority_unmerge::{KeptAuthorityMerge, UndoAuthorityMerge};
use crate::call_batches::CallBatchCommand;
use crate::catalog::{
    AuthorityRole, CatalogCommand, CatalogOutput, CatalogReadError, ImportOutcome,
};
use crate::commands::WriteCommand;
use crate::import::register::{ImportCommand, ImportStep};
use crate::order_lines::LineCommand;
use crate::record_batches::RecordBatchCommand;
use crate::record_duplicates::TellApart;
use crate::record_reports::RecordReportCommand;
use crate::temporary_places::{TemporaryPlaceCommand, TemporaryPlaceOutcome};

/// Most entries a history shows; older ones are left out.
pub const HISTORY_LIMIT: usize = 100;

/// `blocks`, and the records of the Items among them.
fn with_records(blocks: &[EntityRef], records: &[InstanceId]) -> Vec<EntityRef> {
    let records = records.iter().map(|record| EntityRef {
        entity: EntityKind::Instance,
        id: record.0,
    });
    blocks.iter().copied().chain(records).collect()
}

/// What moved, where it was and where it is now.
fn moved(output: &CatalogOutput) -> Vec<EntityRef> {
    let one = |entity, id| EntityRef { entity, id };
    match output {
        CatalogOutput::ItemMoved { item, from, to, .. } => vec![
            one(EntityKind::Item, item.0),
            one(EntityKind::Instance, from.0),
            one(EntityKind::Instance, to.0),
        ],
        CatalogOutput::InstanceMoved {
            instance, from, to, ..
        } => vec![
            one(EntityKind::Instance, instance.0),
            one(EntityKind::Work, from.0),
            one(EntityKind::Work, to.0),
        ],
        // Either place may be no Hub at all.
        CatalogOutput::WorkMoved { work, from, to, .. } => {
            let hubs = [from, to].into_iter().flatten();
            std::iter::once(one(EntityKind::Work, work.0))
                .chain(hubs.map(|hub| one(EntityKind::Hub, hub.0)))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The entities a catalog command touched, given what it returned: the ones whose
/// history it belongs to.
#[must_use]
pub fn touched(command: &CatalogCommand, output: &CatalogOutput) -> Vec<EntityRef> {
    let one = |entity, id| EntityRef { entity, id };
    let work = |id: i64| one(EntityKind::Work, id);
    let instance = |id: i64| one(EntityKind::Instance, id);
    match output {
        CatalogOutput::Record {
            work: w,
            instance: i,
            ..
        }
        | CatalogOutput::InstanceAdded {
            work: w,
            instance: i,
        } => vec![work(w.0), instance(i.0)],
        CatalogOutput::Imported(
            ImportOutcome::Created { instance: i, .. }
            | ImportOutcome::Replaced { instance: i, .. },
        )
        | CatalogOutput::Replaced(i)
        | CatalogOutput::CatalogingFinished(i)
        | CatalogOutput::DeskRecordReviewed(i)
        | CatalogOutput::InstanceUpdated { instance: i, .. }
        | CatalogOutput::ItemsSaved { instance: i, .. } => vec![instance(i.0)],
        CatalogOutput::WorkUpdated { work: w, .. } | CatalogOutput::WorkAdded { work: w } => {
            vec![work(w.0)]
        }
        // The stored Work's history shows that it joined the Hub (record-creation.md,
        // item 26).
        CatalogOutput::ExpressionAdded {
            hub,
            work: w,
            instance: i,
            ..
        } => {
            let mut entities = vec![one(EntityKind::Hub, hub.0), work(w.0), instance(i.0)];
            if let CatalogCommand::AddExpression(new) = command {
                entities.push(work(new.of.0));
            }
            entities
        }
        CatalogOutput::IdentifiersConfirmed(instances)
        | CatalogOutput::ItemsChanged { instances, .. } => {
            instances.iter().map(|i| instance(i.0)).collect()
        }
        CatalogOutput::ItemListChanged(outcomes) => {
            each_instance(outcomes.iter().filter_map(|outcome| {
                matches!(outcome.result, crate::item_list::ItemResult::Changed { .. })
                    .then_some(outcome.instance)
                    .flatten()
            }))
        }
        CatalogOutput::TemporaryPlaces(outcomes) => of_those_taken(outcomes),
        // The Instances that lost an Item (item-batches.md, item 29).
        CatalogOutput::ItemsDeleted(deleted) => {
            each_instance(deleted.instances_losing_items().into_iter())
        }
        // Every entity that came back; an Item alone is in its record's history too
        // (record-bin.md, item 18).
        CatalogOutput::Restored(restored) => restored
            .entities()
            .into_iter()
            .chain(restored.records.iter().map(|i| instance(i.0)))
            .collect(),
        // Everything that went for good, and the records its Items had (record-bin.md, item
        // 46).
        CatalogOutput::Purged(purged) => with_records(&purged.blocks, &purged.records),
        // Every block that went back, and the records of the Items (undo.md, item 23).
        CatalogOutput::Undone(undone) => {
            let mut entities = with_records(&undone.blocks, &undone.records);
            entities.extend(undone.hubs.iter().map(|hub| one(EntityKind::Hub, hub.0)));
            entities
        }
        // Both records, the Work the absorbed one was of, and each entity that names the
        // other of the two now (record-merge.md, item 19).
        CatalogOutput::Merged(merged) => merged.entities(),
        CatalogOutput::Unmerged(unmerged) => unmerged.entities(),
        CatalogOutput::Batch(slice) => slice.changed.clone(),
        CatalogOutput::CallNumbers(_)
        | CatalogOutput::NumbersKept(_)
        | CatalogOutput::LabelsTold(_) => each_numbered(output),
        // The records that went back, and their Works (undoing-an-import.md, item 23).
        CatalogOutput::Import(ImportStep::Undone(slice)) => slice.entities(),
        // Everything that went, and the block above that stayed (record-bin.md, item 31).
        CatalogOutput::BlockDeleted(deleted) => deleted
            .entities()
            .into_iter()
            .chain(deleted.above)
            .collect(),
        CatalogOutput::StatementsSet { subject, .. } => vec![*subject],
        CatalogOutput::ItemMoved { .. }
        | CatalogOutput::InstanceMoved { .. }
        | CatalogOutput::WorkMoved { .. } => moved(output),
        CatalogOutput::AuthorityUnlinked { works, editions } => works
            .iter()
            .map(|w| work(w.0))
            .chain(editions.iter().map(|edition| instance(edition.0)))
            .collect(),
        CatalogOutput::AuthoritiesMerged { works, .. }
        | CatalogOutput::HeadingsLinked { works, .. } => works.iter().map(|w| work(w.0)).collect(),
        CatalogOutput::AuthoritiesApart(apart) => apart.works.iter().map(|w| work(w.0)).collect(),
        CatalogOutput::HubTurnedSeries { hub, works } => {
            let mut entities = vec![one(EntityKind::Hub, hub.0)];
            entities.extend(works.iter().map(|w| work(w.0)));
            entities
        }
        CatalogOutput::Item(_) => match command {
            CatalogCommand::AddItem(new) => vec![instance(new.instance.0)],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// The records of the Items whose call number, its mark or its label changed.
fn each_numbered(output: &CatalogOutput) -> Vec<EntityRef> {
    let items = crate::call_batches::items_of(output);
    each_instance(items.iter().map(|(_, record)| *record))
}

/// Each of `instances` once, in number order.
fn each_instance(instances: impl Iterator<Item = InstanceId>) -> Vec<EntityRef> {
    let mut ids: Vec<i64> = instances.map(|i| i.0).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .map(|id| EntityRef {
            entity: EntityKind::Instance,
            id,
        })
        .collect()
}

/// One entry of the `audit_log` that touched an entity, as the store reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedCommand {
    /// Its place in the log.
    pub seq: i64,
    /// When it was applied, `YYYY-MM-DDTHH:MM:SSZ` in UTC; `None` before the log kept it.
    pub at: Option<String>,
    /// The login of the staff account it came from; `None` for imports and the command
    /// line, or when the account is gone.
    pub actor: Option<String>,
    /// The kind of command, as the log names it.
    pub kind: String,
    /// The command, as the log stores it.
    pub command: String,
    /// The Items it deleted from the entity, by barcode (or accession number, or
    /// number), as the store reads them back from `deleted_items`; empty for any other
    /// command (docs/specs/catalog/item-batches.md, item 29).
    pub deleted_items: Vec<String>,
}

/// Port: the commands that touched an entity, newest first. The store implements it.
pub trait HistoryReader: Send + Sync {
    /// Up to `limit` commands that touched `entity`, newest first.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn history(
        &self,
        entity: EntityRef,
        limit: usize,
    ) -> Result<Vec<LoggedCommand>, CatalogReadError>;

    /// Up to `limit` source rows an import kept for `instance`, newest import first
    /// (docs/specs/catalog/import-recipe.md, Keeping preserved cells and lineage,
    /// point 7). A store that keeps no lineage has none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn import_origin(
        &self,
        instance: InstanceId,
        limit: usize,
    ) -> Result<Vec<ImportOrigin>, CatalogReadError> {
        // Only the catalog store keeps lineage; other readers have nothing to show.
        let _ = (instance, limit);
        Ok(Vec::new())
    }

    /// The newest save that is still the last one of any of `saved`: the one to offer to
    /// undo (docs/specs/catalog/undo.md, items 24 and 25).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn last_save(&self, saved: &[crate::undo::Saved]) -> Result<Option<i64>, CatalogReadError>;

    /// The entry `seq` of the log, with what it changed that can go back; `None` when the
    /// log has no such entry.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn save(&self, seq: i64) -> Result<Option<crate::undo::KeptSave>, CatalogReadError>;

    /// The entries of the log that merged `block` with another and that can still be undone
    /// (docs/specs/catalog/record-merge.md, item 35).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn merges_of(&self, block: EntityRef) -> Result<Vec<i64>, CatalogReadError>;

    /// The merge of two authorities `undo` names, when it stands and kept what undoes it
    /// (docs/specs/catalog/authority-merge.md, item 61).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn authority_merge(
        &self,
        undo: UndoAuthorityMerge,
    ) -> Result<Option<KeptAuthorityMerge>, CatalogReadError>;

    /// The merges into `kept` that can still be undone, newest first.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn authority_merges(
        &self,
        kept: LinkedAuthority,
    ) -> Result<Vec<KeptAuthorityMerge>, CatalogReadError>;
}

/// Most source rows the "Import origin" panel shows for one Instance.
pub const ORIGIN_LIMIT: usize = 64;

/// One source row an import kept for an Instance, for staff only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOrigin {
    /// When the import activity started, `YYYY-MM-DDTHH:MM:SSZ` in UTC.
    pub at: String,
    /// The login of the staff account that ran it; `None` for the command line, or
    /// when the account is gone.
    pub staff: Option<String>,
    /// The origin the operator named when staging the batch.
    pub origin: String,
    /// The row identity: each key header with its value, in key order.
    pub identity: Vec<[String; 2]>,
    /// The preserved cells, each header with its value, in column order.
    pub preserved: Vec<[String; 2]>,
}

/// The `[header, value]` pairs of a stored JSON array; empty when the text is not one,
/// so a damaged row still shows its date and origin.
#[must_use]
pub fn pairs(text: &str) -> Vec<[String; 2]> {
    serde_json::from_str(text).unwrap_or_default()
}

/// A part of a Work or an Instance that a change named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// A part of the form, by its change name, such as `Title` or `Subjects`.
    Field(String),
    /// The statements of a BIBFRAME property, by its local name.
    Property(String),
}

/// What a logged command did to the entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// It created the record or the Instance, from the screen.
    Created,
    /// It copied the record from the source of this name (docs/specs/catalog/
    /// copy-cataloging.md, item 30).
    Copied(String),
    /// It imported the record from a file, or replaced its description from one.
    Imported,
    /// It edited these parts, in the order of the edit.
    Edited(Vec<Part>),
    /// It saved this many rows of the Items grid, or added one Item.
    Items(usize),
    /// It changed the Items of a selection in one batch (docs/specs/catalog/batch.md,
    /// item 13).
    BatchItems,
    /// It changed Items of a list of barcodes (docs/specs/catalog/item-batches.md,
    /// item 11).
    ListItems,
    /// It took Items to another place, for this reason and these days
    /// (docs/specs/catalog/temporary-places.md, item 19).
    TakenElsewhere {
        /// Why.
        reason: String,
        /// The first day.
        first: jiff::civil::Date,
        /// The last one, when there is one.
        last: Option<jiff::civil::Date>,
    },
    /// It gave the temporary place of Items another last day, or none.
    TemporaryPlaceUntil(Option<jiff::civil::Date>),
    /// It ended the temporary place of Items.
    TemporaryPlaceEnded,
    /// It said that an Item is back in its own place.
    BackInPlace,
    /// It deleted these Items, by barcode (or accession number, or number), from the
    /// entity whose history this is (docs/specs/catalog/item-batches.md, item 29).
    ItemsDeleted(Vec<String>),
    /// It deleted this block with everything under it: the entity itself, before it came
    /// back, or one that was under it (docs/specs/catalog/record-bin.md, item 31).
    BlockDeleted(EntityRef),
    /// It brought the entity back from the bin (docs/specs/catalog/record-bin.md,
    /// item 18).
    Restored,
    /// It brought an Item back from the bin, alone: shown in the Item's history and its
    /// record's.
    ItemRestored,
    /// It brought back everything one command had deleted, the entity or Items of it
    /// (docs/specs/catalog/record-bin.md, item 36).
    DeletionRestored,
    /// These Items of it, by barcode, else accession number, else number, went for good from
    /// the bin (docs/specs/catalog/record-bin.md, item 46).
    ItemsPurged(Vec<String>),
    /// The change another entry of the log made was undone (undo.md, item 23).
    Undone,
    /// It merged one record into another, the entity being one of them or one that named the
    /// absorbed one (docs/specs/catalog/record-merge.md, item 19).
    Merged {
        /// The record that went.
        absorbed: EntityRef,
        /// The record that stayed.
        kept: EntityRef,
    },
    /// It undid a merge (docs/specs/catalog/record-merge.md, item 19).
    MergeUndone,
    /// It changed one property of it, in this batch of many records
    /// (docs/specs/catalog/record-batches.md, item 23).
    InBatch(BatchId),
    /// It undid this batch, which had changed it: of many records (record-batches.md, item
    /// 39) or of call numbers (call-number.md, section 43). One register numbers both.
    BatchUndone(BatchId),
    /// The import that had brought it, or written over it, was undone
    /// (docs/specs/catalog/undoing-an-import.md, item 23).
    ImportUndone(BatchId),
    /// It marked the call number of an Item as chosen by the library, or took the mark away
    /// (docs/specs/catalog/call-number.md, section 44).
    NumberKept(bool),
    /// It says how the spine label of an Item stands
    /// (docs/specs/catalog/call-number.md, section 46).
    LabelTold(crate::spine_labels::LabelNews),
    /// It undid a merge of authorities (docs/specs/catalog/authority-merge.md, item 62).
    AuthorityMergeUndone,
    /// It said that records with a number in common are not one
    /// (docs/specs/catalog/record-merge.md, item 46).
    ToldApart,
    /// It took that back (docs/specs/catalog/record-merge.md, item 47).
    ListedAgain,
    /// It moved an Item from one Instance to another (docs/specs/catalog/moving.md).
    ItemMoved,
    /// It moved an Instance from one Work to another (docs/specs/catalog/moving.md, §4).
    InstanceMoved,
    /// It moved a Work to another Hub or out of one (docs/specs/catalog/moving.md, §5b).
    WorkMoved,
    /// It said the title, received on an order, is cataloged
    /// (docs/specs/catalog/quality-rules.md, item 26).
    CatalogingFinished,
    /// The public reported a mistake (docs/specs/opac/record-reports.md, item 16).
    MistakeReported,
    /// A staff member reported a mistake in the record.
    MistakeReportedByStaff,
    /// A cataloger said that a report of a mistake is solved, or that it waits again.
    ReportSolved {
        /// Solved, or waiting again.
        solved: bool,
    },
    /// It created the record from photographs of the publication, reviewed by a person
    /// (docs/specs/catalog/ai-proposals.md).
    CreatedFromPhotographs,
    /// It created the record at the desk (docs/specs/circulation/desk-record.md, item 2).
    CreatedAtDesk,
    /// It said the record of the desk was reviewed, and whether the public sees it (item
    /// 15 of the same).
    DeskRecordReviewed {
        /// Whether the public sees it from then on.
        shown: bool,
    },
    /// Something this build does not describe.
    Other,
}

/// One line of a history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// When, as the log keeps it.
    pub at: Option<String>,
    /// Who, as the log keeps it.
    pub actor: Option<String>,
    /// What.
    pub change: Change,
}

/// The kind of the command that writes a record read from photographs. The log keeps only
/// where each part came from, and not the command.
const PHOTOGRAPHED: &str = "catalog.confirm_capture";

/// The history line of a logged command.
#[must_use]
pub fn entry(logged: LoggedCommand) -> HistoryEntry {
    let change = if logged.kind == PHOTOGRAPHED {
        Change::CreatedFromPhotographs
    } else {
        serde_json::from_str::<WriteCommand>(&logged.command).map_or(Change::Other, |command| {
            match command {
                WriteCommand::Catalog(CatalogCommand::DeleteItems(_)) => {
                    Change::ItemsDeleted(logged.deleted_items.clone())
                }
                WriteCommand::Catalog(CatalogCommand::PurgeDeletion(_)) => {
                    Change::ItemsPurged(logged.deleted_items.clone())
                }
                command => change_of(&command),
            }
        })
    };
    HistoryEntry {
        at: logged.at,
        actor: logged.actor,
        change,
    }
}

/// The server that a new record was copied from, by the name it had in the list. A Work or
/// an Instance beside a stored Work is left out: that Work's history shows the line too.
fn copied_from(command: &CatalogCommand) -> Option<&str> {
    let instance = match command {
        CatalogCommand::AddRecord(record) | CatalogCommand::AddWork(record) => &record.instance,
        CatalogCommand::AddPart(part) => &part.record.instance,
        CatalogCommand::AddInstance(new) => &new.instance,
        _ => return None,
    };
    match instance.origin.as_deref()?.split_once(':') {
        Some(("sru" | "z3950", name)) => Some(name),
        _ => None,
    }
}

fn change_of(command: &WriteCommand) -> Change {
    let command = match command {
        WriteCommand::Catalog(command) => command,
        // An order line that brought its record (docs/specs/acquisitions/orders.md,
        // item 12).
        WriteCommand::OrderLines(LineCommand::AddWithRecord { .. }) => return Change::Created,
        WriteCommand::RecordReports(command) => return reported(command),
        _ => return Change::Other,
    };
    if let Some(source) = copied_from(command) {
        return Change::Copied(source.to_owned());
    }
    match command {
        // Another record with its source record came from a file.
        CatalogCommand::AddRecord(record) if record.source.is_some() => Change::Imported,
        CatalogCommand::AddRecord(_)
        | CatalogCommand::AddPart(_)
        | CatalogCommand::AddWork(_)
        | CatalogCommand::AddInstance(_)
        | CatalogCommand::AddExpression(_)
        | CatalogCommand::AddRelatedWork(_) => Change::Created,
        CatalogCommand::ImportRecord(_) | CatalogCommand::ReplaceRecord { .. } => Change::Imported,
        CatalogCommand::UpdateWork(update) => {
            Change::Edited(update.changes.iter().map(part).collect())
        }
        CatalogCommand::ConfirmIdentifier(_) | CatalogCommand::ConfirmIdentifiers(_) => {
            Change::Edited(vec![Part::Field("Identifiers".into())])
        }
        CatalogCommand::UpdateInstance(update) => {
            Change::Edited(update.changes.iter().map(part).collect())
        }
        CatalogCommand::EditStatements(edit) => Change::Edited(
            edit.changes
                .iter()
                .map(|change| Part::Property(change.property.clone()))
                .collect(),
        ),
        CatalogCommand::SetStatements(_) => Change::Edited(Vec::new()),
        CatalogCommand::LinkAuthority(link) => Change::Edited(vec![Part::Field(
            match link.role {
                AuthorityRole::Contribution { .. } | AuthorityRole::EditionContribution { .. } => {
                    "Contributions"
                }
                AuthorityRole::Subject { .. } => "Subjects",
                AuthorityRole::PublicationPlace { .. } => "Place",
            }
            .to_owned(),
        )]),
        CatalogCommand::UnlinkAuthority(unlink) => authority_edited(unlink.authority),
        CatalogCommand::NameInWork(change) => authority_edited(change.authority),
        CatalogCommand::MergeAuthorities(merge) => authority_edited(merge.pair.from()),
        CatalogCommand::LinkToRecords(linking) => Change::Edited(linked_fields(linking)),
        CatalogCommand::HubToSeries(_) => Change::Edited(vec![Part::Field("Series".to_owned())]),
        CatalogCommand::SaveItems(update) => Change::Items(update.rows.len()),
        CatalogCommand::AddItem(_) => Change::Items(1),
        CatalogCommand::ChangeItems(_) => Change::BatchItems,
        CatalogCommand::ChangeItemList(_) => Change::ListItems,
        CatalogCommand::TemporaryPlace(command) => taken_elsewhere(command),
        CatalogCommand::DeleteBlock(deletion) => Change::BlockDeleted(deletion.block),
        CatalogCommand::Restore(restore) => match restore.entity.entity {
            EntityKind::Item => Change::ItemRestored,
            EntityKind::Hub | EntityKind::Work | EntityKind::Instance => Change::Restored,
        },
        CatalogCommand::RestoreDeletion(_) => Change::DeletionRestored,
        CatalogCommand::PurgeDeletion(_) => Change::ItemsPurged(Vec::new()),
        CatalogCommand::UndoSave(_) => Change::Undone,
        CatalogCommand::MergeInstances(merge) => Change::Merged {
            absorbed: merge.absorbed.entity(),
            kept: merge.kept.entity(),
        },
        CatalogCommand::MergeWorks(merge) => Change::Merged {
            absorbed: merge.absorbed.entity(),
            kept: merge.kept.entity(),
        },
        CatalogCommand::MergeHubs(merge) => Change::Merged {
            absorbed: merge.absorbed.entity(),
            kept: merge.kept.entity(),
        },
        CatalogCommand::UndoMerge(_) => Change::MergeUndone,
        CatalogCommand::Batch(command) => batched(command),
        CatalogCommand::CallNumbers(command) => numbered(command),
        CatalogCommand::KeepNumbers(command) => Change::NumberKept(command.keep),
        CatalogCommand::TellLabels(command) => Change::LabelTold(command.news),
        CatalogCommand::Import(ImportCommand::Undo { batch, .. }) => Change::ImportUndone(*batch),
        CatalogCommand::UndoAuthorityMerge(_) => Change::AuthorityMergeUndone,
        CatalogCommand::TellApart(told) => match told {
            TellApart::From { .. } => Change::ToldApart,
            TellApart::Join(_) => Change::ListedAgain,
        },
        CatalogCommand::MoveItem(_) => Change::ItemMoved,
        CatalogCommand::FinishCataloging(_) => Change::CatalogingFinished,
        CatalogCommand::AddDeskRecord(_) => Change::CreatedAtDesk,
        CatalogCommand::ReviewDeskRecord(review) => {
            Change::DeskRecordReviewed { shown: review.show }
        }
        CatalogCommand::MoveInstance(_) => Change::InstanceMoved,
        CatalogCommand::MoveWork(_) => Change::WorkMoved,
        _ => Change::Other,
    }
}

/// The fields of a Work where a bulk linking put authorities.
fn linked_fields(linking: &RecordLinking) -> Vec<Part> {
    ["Contributions", "Subjects"]
        .into_iter()
        .filter(|field| {
            linking.links.iter().any(|link| match link.from {
                LinkedAuthority::Agent(_) => *field == "Contributions",
                LinkedAuthority::Subject(_) => *field == "Subjects",
            })
        })
        .map(|field| Part::Field(field.to_owned()))
        .collect()
}

/// What a mistake the public reported says in the history of its record.
fn reported(command: &RecordReportCommand) -> Change {
    match command {
        RecordReportCommand::Report(_) => Change::MistakeReported,
        RecordReportCommand::Solve { solved, .. } => Change::ReportSolved { solved: *solved },
        RecordReportCommand::ReportByStaff(_) => Change::MistakeReportedByStaff,
        RecordReportCommand::MigrateKoha(_) | RecordReportCommand::Told(_) => Change::Other,
    }
}

/// What a command of a batch of records did.
const fn batched(command: &RecordBatchCommand) -> Change {
    match command {
        RecordBatchCommand::Open { .. } | RecordBatchCommand::Empty { .. } => Change::Other,
        RecordBatchCommand::Change { batch, .. } => Change::InBatch(*batch),
        RecordBatchCommand::Undo { batch, .. } => Change::BatchUndone(*batch),
    }
}

/// What a command of a batch of call numbers did.
const fn numbered(command: &CallBatchCommand) -> Change {
    match command.batch() {
        None => Change::Other,
        Some((batch, false)) => Change::InBatch(batch),
        Some((batch, true)) => Change::BatchUndone(batch),
    }
}

/// The part a Work or Instance change names: its variant, or its property for the
/// statements of one property. Read from the change's own JSON, so a new variant needs
/// no line here.
/// The field of a Work where an authority of this kind stands.
fn authority_edited(authority: LinkedAuthority) -> Change {
    Change::Edited(vec![Part::Field(
        match authority {
            LinkedAuthority::Agent(_) => "Contributions",
            LinkedAuthority::Subject(_) => "Subjects",
        }
        .to_owned(),
    )])
}

/// The Instances of the Items whose temporary place changed.
fn of_those_taken(outcomes: &[TemporaryPlaceOutcome]) -> Vec<EntityRef> {
    let done = outcomes.iter().filter(|outcome| outcome.result.is_done());
    each_instance(done.filter_map(|outcome| outcome.instance))
}

/// What a command of the temporary places did to the Items that changed.
pub(crate) fn taken_elsewhere(command: &TemporaryPlaceCommand) -> Change {
    match command {
        TemporaryPlaceCommand::Take(taken) => Change::TakenElsewhere {
            reason: taken.reason.trim().to_owned(),
            first: taken.first,
            last: taken.last,
        },
        TemporaryPlaceCommand::SetLastDay { last, .. } => Change::TemporaryPlaceUntil(*last),
        TemporaryPlaceCommand::End { .. } => Change::TemporaryPlaceEnded,
        TemporaryPlaceCommand::PutBack(_) => Change::BackInPlace,
    }
}

fn part(change: &impl serde::Serialize) -> Part {
    match serde_json::to_value(change) {
        Ok(Json::String(name)) => Part::Field(name),
        Ok(Json::Object(map)) => match map.iter().next() {
            Some((name, value)) if name == "Statements" => {
                value.get("property").and_then(Json::as_str).map_or_else(
                    || Part::Field(name.clone()),
                    |p| Part::Property(p.to_owned()),
                )
            }
            Some((name, _)) => Part::Field(name.clone()),
            None => Part::Field(String::new()),
        },
        _ => Part::Field(String::new()),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{InstanceId, ItemId, WorkId};
    use elzevir_domain::statement::Statement;

    use super::*;
    use crate::catalog::{InstanceChange, InstanceUpdate, WorkChange, WorkUpdate};
    use crate::items::ItemsUpdate;

    fn logged(command: &WriteCommand) -> LoggedCommand {
        LoggedCommand {
            seq: 1,
            at: Some("2026-11-16T15:00:00Z".to_owned()),
            actor: Some("ana".to_owned()),
            kind: command.kind().to_owned(),
            command: serde_json::to_string(command).unwrap(),
            deleted_items: Vec::new(),
        }
    }

    #[test]
    fn an_edit_names_its_parts_and_properties() {
        let edit = WriteCommand::Catalog(CatalogCommand::UpdateWork(Box::new(WorkUpdate {
            work: WorkId(3),
            row_version: 1,
            changes: vec![
                WorkChange::Title("Dom Casmurro".to_owned()),
                WorkChange::Summary(None),
                WorkChange::Statements {
                    property: "genreForm".to_owned(),
                    statements: Vec::<Statement>::new(),
                },
            ],
        })));
        assert_eq!(
            entry(logged(&edit)),
            HistoryEntry {
                at: Some("2026-11-16T15:00:00Z".to_owned()),
                actor: Some("ana".to_owned()),
                change: Change::Edited(vec![
                    Part::Field("Title".to_owned()),
                    Part::Field("Summary".to_owned()),
                    Part::Property("genreForm".to_owned()),
                ]),
            }
        );
        let instance =
            WriteCommand::Catalog(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
                instance: InstanceId(7),
                row_version: 1,
                changes: vec![InstanceChange::Edition(Some("2. ed.".to_owned()))],
            })));
        assert_eq!(
            entry(logged(&instance)).change,
            Change::Edited(vec![Part::Field("Edition".to_owned())])
        );
        let items = WriteCommand::Catalog(CatalogCommand::SaveItems(Box::new(ItemsUpdate {
            instance: InstanceId(7),
            row_version: 1,
            rows: Vec::new(),
            automatic: None,
        })));
        assert_eq!(entry(logged(&items)).change, Change::Items(0));
        let unknown = LoggedCommand {
            command: r#"{"Catalog":{"Future":{}}}"#.to_owned(),
            ..logged(&items)
        };
        assert_eq!(entry(unknown).change, Change::Other);
        let photographed = LoggedCommand {
            kind: "catalog.confirm_capture".to_owned(),
            command: r#"{"title":"Photograph"}"#.to_owned(),
            ..logged(&items)
        };
        assert_eq!(entry(photographed).change, Change::CreatedFromPhotographs);
        let deletion = WriteCommand::Catalog(CatalogCommand::DeleteItems(
            crate::item_deletion::ItemDeletion::new(vec![ItemId(4), ItemId(9)]).unwrap(),
        ));
        let deleted = LoggedCommand {
            deleted_items: vec!["FICT-D1".to_owned()],
            ..logged(&deletion)
        };
        assert_eq!(
            entry(deleted).change,
            Change::ItemsDeleted(vec!["FICT-D1".to_owned()])
        );
    }

    #[test]
    fn a_command_touches_the_entities_it_returns() {
        let items = CatalogCommand::SaveItems(Box::new(ItemsUpdate {
            instance: InstanceId(7),
            row_version: 1,
            rows: Vec::new(),
            automatic: None,
        }));
        let saved = CatalogOutput::ItemsSaved {
            instance: InstanceId(7),
            row_version: 2,
            items: vec![ItemId(1)],
            automatic: vec![None],
        };
        assert_eq!(
            touched(&items, &saved),
            [EntityRef {
                entity: EntityKind::Instance,
                id: 7
            }]
        );
        let added = CatalogOutput::Record {
            work: WorkId(3),
            instance: InstanceId(7),
            items: Vec::new(),
        };
        assert_eq!(touched(&items, &added).len(), 2);
    }
}
