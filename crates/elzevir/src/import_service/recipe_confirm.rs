// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes everything a person reviewed and confirmed, in small parts (ADR
//! 0048, items 5 to 11; spec `import-recipe.md`, "Confirming everything at
//! once").
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::joint_catalog::{Checkpoint, Page};
use elzevir_app::import::recipe::confirm::{
    Confirmation, ConfirmationCommand, Confirmed, ConfirmedReport, Confirming, Standing,
};
use elzevir_app::import::recipe::whole::LISTED;
use elzevir_app::import::recipe::write::{Lineage, Page as WritePage, WriteRequest};
use elzevir_store::ElzevirStore;

use super::recipe_write::{Asked, kept, lineage};
use super::{Batch, BatchError, BatchReply, Batches, LiveStore, State};
use crate::import_batches::Part;

/// How often the command line says how far it is.
const TOLD: Duration = Duration::from_secs(10);

/// The writer, open from the first part to the last: that of the server, or
/// one of the command's own.
enum Writer<'a> {
    Server(&'a ElzevirStore),
    Own(Box<crate::DataDir>),
}

impl<'a> Writer<'a> {
    fn open(data: &Path, live: LiveStore<'a>) -> Result<Self, BatchError> {
        match live {
            Some((imports, _)) => Ok(Self::Server(imports.store.as_ref())),
            None => crate::open_store(data)
                .map(|store| Self::Own(Box::new(store)))
                .map_err(BatchError::Unavailable),
        }
    }

    /// Sends one command and waits for its answer, so that no more than one
    /// is ever in the queue.
    fn submit(&self, actor: i64, command: WriteCommand) -> Result<WriteOutput, String> {
        let store = match self {
            Self::Server(store) => store,
            Self::Own(own) => &own.store,
        };
        store
            .submit_as(actor, command)
            .map_err(|error| error.to_string())?
            .wait()
            .map_err(|error| error.to_string())
    }
}

/// Writes everything the review with the stamp in `request` went through, or
/// goes on with it where it stopped.
pub(super) fn run(
    data: &Path,
    operator: u64,
    live: LiveStore<'_>,
    batches: Batches,
    batch: Batch,
    request: &WriteRequest,
) -> Result<BatchReply, BatchError> {
    let mut asked = Asked::of(data, operator, &batch, request)?;
    let stamp = request
        .approval
        .clone()
        .ok_or_else(|| BatchError::Invalid("invalid recipe review".into()))?;
    let begun = last(&asked)?.filter(|last| last.stamp == stamp && last.actor == asked.actor);
    if let Some(begun) = &begun {
        match begun.standing {
            Standing::Done => return report(&asked),
            Standing::Row(_) => {
                return Err(BatchError::Conflict(
                    "a row stopped this import: review everything that is left again".into(),
                ));
            }
            Standing::Writing | Standing::Asked => {}
        }
    }
    let committed = asked.committed;
    // The review answers from where it began, whatever was written since.
    asked.committed = begun.as_ref().map_or(committed, |begun| begun.first);
    let question = asked.question(&batch)?;
    let review = kept(&batches, &batch, &asked, 0)?
        .filter(|review| review.stamp == stamp)
        // Going on needs no more than what the catalog kept of it.
        .filter(|_| begun.is_some() || batch.preview_sha256.as_deref() == Some(stamp.as_str()))
        .filter(|_| batch.state == State::Review)
        .ok_or_else(|| {
            BatchError::Conflict("review everything that is left before confirming it".into())
        })?;
    if !review.review.confirmable() {
        return Err(BatchError::Conflict(
            "an import with a refused row cannot be confirmed".into(),
        ));
    }
    let origin = batch
        .sources
        .as_ref()
        .map(|sources| sources.origin.clone())
        .ok_or_else(|| BatchError::Missing("inaccessible batch".into()))?;
    let writer = Writer::open(data, live)?;
    let command = begun.map_or_else(
        || {
            ConfirmationCommand::Confirm(Box::new(Confirming {
                staged: asked.id.clone(),
                selection: asked.selection.clone(),
                stamp,
                first: committed,
                total: review.review.review.page.total,
            }))
        },
        |begun| ConfirmationCommand::GoOn(begun.id),
    );
    let answer = writer.submit(asked.actor, WriteCommand::ConfirmRecipe(command));
    let Ok(WriteOutput::RecipeConfirmed(confirmation)) = answer else {
        return Err(BatchError::Conflict(
            "review everything that is left before confirming it".into(),
        ));
    };
    let lineage = lineage(&asked.projector, &request.recipe)?;
    let mut told = Instant::now();
    batches
        .recipe_parts(
            batch,
            (&asked.projector, request),
            (&question, asked.committed, committed),
            |part| {
                let (end, total) = (part.committed + part.rows.len(), part.total);
                let lineage = Lineage {
                    at: jiff::Timestamp::now().to_string(),
                    ..lineage.clone()
                };
                let page = page(&asked, &origin, part, (confirmation, lineage));
                let written =
                    writer.submit(asked.actor, WriteCommand::ImportRecipe(Box::new(page)));
                if live.is_none() && told.elapsed() >= TOLD {
                    told = Instant::now();
                    eprintln!("elzevir: {end} / {total}");
                }
                match written? {
                    WriteOutput::RecipeImported { .. } => Ok(true),
                    WriteOutput::RecipeStopped => Ok(false),
                    _ => Err("unexpected answer of the writer".into()),
                }
            },
        )
        .map_err(|why| {
            BatchError::Unavailable(format!(
                "the import stopped before its end: {why}; what was written stays, and \
                 confirming it again goes on"
            ))
        })?;
    drop(writer);
    report(&asked)
}

/// A part as the writer takes it.
fn page(
    asked: &Asked<'_>,
    origin: &str,
    part: Part,
    (confirmation, lineage): (i64, Lineage),
) -> WritePage {
    WritePage {
        origin: origin.to_owned(),
        choice: asked.choice,
        targets: asked.projector.targets().to_vec(),
        checkpoint: Checkpoint {
            batch: asked.id.clone(),
            selection: asked.selection.clone(),
            page: Page {
                committed: part.committed,
                end: part.committed + part.rows.len(),
                total: part.total,
                source_without_barcode: None,
            },
        },
        rows: part.rows,
        stamp: String::new(),
        lineage,
        items: asked.items.clone(),
        confirmed: Some(Confirmed {
            confirmation,
            said: part.said,
        }),
    }
}

fn last(asked: &Asked<'_>) -> Result<Option<Confirmation>, BatchError> {
    elzevir_store::recipe_confirmation(&asked.db, &asked.id).map_err(BatchError::Unavailable)
}

/// What the catalog keeps of the last confirmed import of the set.
fn report(asked: &Asked<'_>) -> Result<BatchReply, BatchError> {
    let confirmation =
        last(asked)?.ok_or_else(|| BatchError::Missing("no confirmed import".into()))?;
    let changes = elzevir_store::recipe_changes(&asked.db, confirmation.id, 0, LISTED)
        .map_err(BatchError::Unavailable)?;
    Ok(BatchReply::RecipeConfirmed(Box::new(ConfirmedReport {
        confirmation,
        changes,
    })))
}
