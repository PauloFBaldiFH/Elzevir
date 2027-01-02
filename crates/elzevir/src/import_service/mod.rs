// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared prepared import operations for the local CLI and the running institution.

mod catalog_pages;
#[cfg(test)]
mod catalog_sql_tests;
mod entered;
mod expiry;
mod library;
mod movements;
mod ordering;
mod recipe_confirm;
mod recipe_patrons;
mod recipe_write;
mod registration;

pub(crate) use expiry::remove_expired;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use elzevir_app::catalog::{CatalogReader, CatalogRefusal, CodeLists};
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchPort, BatchPreview, BatchRefusal, BatchReply,
    BatchState as State, BatchSummary, BatchView, Completion, FormatChoice, MatchedRecord,
    OperatorCause, Receipt, Refusal, TableSource,
};
use elzevir_app::import::containers::{self, Selected};
use elzevir_app::import::edits::{Recipe, RenderReport};
use elzevir_app::import::independent::Class;
use elzevir_app::import::left::LeftInSource;
use elzevir_app::import::preview::{PreviewError, PreviewReport};
use elzevir_app::import::recipe::Document;
use elzevir_app::import::register::{ImportSource, ImportWay};
use elzevir_app::import::sheet::{self, PreparedTable, SheetError, TableSettings};
use elzevir_app::import::table::{Delimiter, TableReader};
use elzevir_app::import::{
    ImportError, ImportOptions, ImportReport, RecordFailure, RecordRejected, RecordSink,
    import_marc21,
};
use elzevir_app::import_detection::{Evidence, ImportFormat, table_delimiter};
use elzevir_app::koha_types::TypeTranslationSource;
use elzevir_app::staff::{Permission, StaffId, StaffIdentity};
use elzevir_store::{ElzevirStore, Standing};

use crate::import_batches::{Batch, Batches, SourceFailure, is_delimited};
use entered::reopen;
use sha2::{Digest, Sha256};

pub(crate) struct WebImports {
    pub(crate) data_dir: PathBuf,
    pub(crate) store: Arc<ElzevirStore>,
    pub(crate) zone: jiff::tz::TimeZone,
    pub(crate) history_days: Option<u32>,
    /// How long staged batches and source sets stay untouched before the daily
    /// removal, shown on each batch page.
    pub(crate) retention: crate::import_config::ImportRetention,
}

impl BatchPort for WebImports {
    fn execute(
        &self,
        actor: &StaffIdentity,
        command: BatchCommand,
    ) -> Result<BatchReply, BatchError> {
        let requested = match &command {
            BatchCommand::StageSet(_, _, c) => *c,
            BatchCommand::ClassList(c)
            | BatchCommand::ClassView(_, c)
            | BatchCommand::ClassCancel(_, c, _) => Some(*c),
            BatchCommand::Register(_, _, plan, _) => Some(plan.class()),
            BatchCommand::PatronRecipe(..) | BatchCommand::PatronPropose(..) => {
                Some(Class::Patrons)
            }
            BatchCommand::PatronWrite(_, _, request)
                if matches!(request.document, Document::Patrons(_)) =>
            {
                Some(Class::Patrons)
            }
            _ => None,
        };
        if requested.is_some_and(|class| !actor.can(class.permission())) {
            return Err(BatchError::Missing("inaccessible batch".into()));
        }
        let operator = actor.id;
        let id = u64::try_from(operator.0)
            .map_err(|_| BatchError::Missing("invalid import operator".into()))?;
        execute(
            &self.data_dir,
            id,
            Some((self, operator)),
            actor.can_inventory_sources(),
            command,
        )
    }
}

type LiveStore<'a> = Option<(&'a WebImports, StaffId)>;

pub(crate) fn execute(
    data_dir: &Path,
    operator: u64,
    live: LiveStore<'_>,
    mixed_access: bool,
    command: BatchCommand,
) -> Result<BatchReply, BatchError> {
    if crate::restore_journal::pending(data_dir) {
        return Err(BatchError::Unavailable(
            "interrupted restore requires recovery before managing import batches".into(),
        ));
    }
    if matches!(
        command,
        BatchCommand::Library | BatchCommand::LibraryCancel(..)
    ) {
        // The session may be older than a permission change, so the store decides too; the
        // writer checks the remover's permissions again when it audits a removal.
        if !mixed_access
            || !elzevir_store::can_review_mixed_import(&data_dir.join("elzevir.db"), operator)
                .map_err(|e| BatchError::Unavailable(e.to_string()))?
        {
            return Err(BatchError::Missing("inaccessible batch".into()));
        }
        return library::run(data_dir, live, command);
    }
    let mut batches = open_batches(data_dir, operator, &command)?;
    // The command line runs no daily removal, so only Staff pages show its date.
    if let Some((web, _)) = live {
        batches.show_removal(web.retention);
    }
    let copy_registration =
        matches!(&command, BatchCommand::Register(_, _, plan, _) if plan.is_mixed_source());
    if (copy_registration
        || matches!(
            command,
            BatchCommand::MixedReview(..)
                | BatchCommand::RegisterBoth(..)
                | BatchCommand::Movements(..)
                | BatchCommand::RecipeWrite(..)
                | BatchCommand::RecipeWhole(..)
                | BatchCommand::LastRecipeWhole(..)
                | BatchCommand::StopRecipe(..)
        )
        || matches!(&command, BatchCommand::PatronWrite(_, _, request)
            if matches!(request.document, Document::Catalog(_))))
        && (!mixed_access
            || !elzevir_store::can_review_mixed_import(&data_dir.join("elzevir.db"), operator)
                .map_err(|e| BatchError::Unavailable(e.to_string()))?)
    {
        return Err(BatchError::Missing("inaccessible batch".into()));
    }
    execute_batch(data_dir, operator, live, mixed_access, batches, command)
}

fn execute_batch(
    data_dir: &Path,
    operator: u64,
    live: LiveStore<'_>,
    mixed_access: bool,
    batches: Batches,
    command: BatchCommand,
) -> Result<BatchReply, BatchError> {
    let load = |id: &str| load_known(data_dir, live, &batches, id, mixed_access);
    let load_revision = |id: &str, revision| current_batch(load(id)?, revision);
    match command {
        BatchCommand::Movements(id, revision, plan, approval) => {
            let batch = load_revision(&id, revision)?;
            let selection = (*plan, approval.as_deref());
            movements::run(data_dir, operator, live, batches, batch, selection)
        }
        BatchCommand::RegisterBoth(id, revision, plans, approval) => {
            let batch = load_revision(&id, revision)?;
            let selection = (&*plans, approval.as_deref());
            registration::both(data_dir, operator, live, batches, batch, selection)
        }
        BatchCommand::MixedReview(id, revision, digest, plan, classes, movements) => {
            let batch = load_revision(&id, revision)?;
            mixed_review(batches, batch, &digest, &plan, &classes, movements)
        }
        BatchCommand::Register(id, revision, plan, approval) => {
            let batch = batches.load(&id).map_err(BatchError::Missing)?;
            if batch.class.map_or(!mixed_access, |c| c != plan.class()) {
                return Err(BatchError::Missing("inaccessible batch".into()));
            }
            check_revision(&batch, revision)?;
            let selection = (&plan, approval.as_deref());
            registration::run(data_dir, operator, live, batches, batch, selection)
        }
        BatchCommand::List => list(&batches, live, mixed_access),
        BatchCommand::ClassList(class) => class_list(&batches, class),
        BatchCommand::ClassView(id, class) => {
            let batch = class_batch(&batches, &id, class)?;
            Ok(view(&batches, batch, None))
        }
        BatchCommand::ClassCancel(id, class, revision) => cancel(
            &batches,
            class_batch(&batches, &id, class)?,
            Some(revision),
            false,
        ),
        BatchCommand::StageSet(origin, inputs, class) => {
            stage_sources(&batches, origin, inputs, class, mixed_access)
        }
        BatchCommand::ArchiveSet(parent, revision, origin, positions) => {
            require_mixed_access(mixed_access)?;
            archive_set(&batches, &load(&parent)?, revision, origin, &positions)
        }
        command @ (BatchCommand::DumpTables(..) | BatchCommand::TableSet(..)) => {
            dump_command(batches, mixed_access, command)
        }
        BatchCommand::Stage(input, selected) => stage(&batches, input, selected, mixed_access),
        BatchCommand::Inspect(id, revision, digest, reader) => {
            let batch = load_revision(&id, revision)?;
            inspect(batches, batch, &digest, reader)
        }
        BatchCommand::Recipe(id, revision, recipe) => {
            let batch = load_revision(&id, revision)?;
            rehearse_recipe(batches, batch, *recipe)
        }
        BatchCommand::Propose(id, revision, request) => {
            let batch = load_revision(&id, revision)?;
            propose_recipe(batches, batch, &request)
        }
        command @ (BatchCommand::RecipeWrite(..)
        | BatchCommand::RecipeWhole(..)
        | BatchCommand::LastRecipeWhole(..)
        | BatchCommand::StopRecipe(..)) => {
            write_command(data_dir, operator, live, batches, mixed_access, command)
        }
        command @ (BatchCommand::PatronRecipe(..)
        | BatchCommand::PatronPropose(..)
        | BatchCommand::PatronWrite(..)) => {
            patron_command(data_dir, operator, live, batches, mixed_access, command)
        }
        BatchCommand::StoredRecipe(id) => stored_recipe(&batches, &load(&id)?),
        BatchCommand::Relations(id, revision, selection, from) => {
            let batch = load_revision(&id, revision)?;
            relations(batches, batch, selection, from)
        }
        BatchCommand::View(id, from) => view_from(data_dir, live, &batches, load(&id)?, from),
        BatchCommand::Edit(id, revision, recipe, format) => {
            edit(&batches, load(&id)?, revision, recipe, format, mixed_access)
        }
        BatchCommand::Preview(id, revision, from) => {
            preview(data_dir, live, &batches, load(&id)?, revision, from)
        }
        BatchCommand::Confirm(id, revision) => {
            let batch = load_revision(&id, revision)?;
            confirm(data_dir, operator, live, &batches, batch).map(BatchReply::Completed)
        }
        BatchCommand::Reopen(id, at) => reopen(data_dir, operator, live, &batches, load(&id)?, at),
        BatchCommand::Cancel(id, revision, acknowledge) => {
            cancel(&batches, load(&id)?, revision, acknowledge)
        }
        command @ (BatchCommand::Order(..) | BatchCommand::Ordered(..)) => {
            ordering::run(data_dir, live, &batches, &load_revision, command)
        }
        // `execute` sends these to `library::run` before it opens the operator's batches.
        BatchCommand::Library | BatchCommand::LibraryCancel(..) => {
            Err(BatchError::Missing("inaccessible batch".into()))
        }
    }
}

// The analyses below keep `execute_batch` within the function length limit.
fn mixed_review(
    batches: Batches,
    batch: Batch,
    digest: &str,
    plan: &elzevir_app::import::mixed::Plan,
    classes: &[elzevir_app::import::mixed::Class],
    movements: bool,
) -> Result<BatchReply, BatchError> {
    if batch.class.is_some() {
        return Err(BatchError::Missing("inaccessible batch".into()));
    }
    batches
        .mixed_review(batch, digest, plan, classes, movements)
        .map(BatchReply::MixedReview)
        .map_err(BatchError::Invalid)
}

fn inspect(
    batches: Batches,
    batch: Batch,
    digest: &str,
    request: elzevir_app::import::inspection::Request,
) -> Result<BatchReply, BatchError> {
    batches
        .inspect(batch, digest, request)
        .map(BatchReply::Inspection)
        .map_err(BatchError::Invalid)
}

fn relations(
    batches: Batches,
    batch: Batch,
    selection: elzevir_app::import::relations::Selection,
    from: u64,
) -> Result<BatchReply, BatchError> {
    batches
        .relations(batch, selection, from)
        .map(BatchReply::Relations)
        .map_err(BatchError::Invalid)
}

/// A catalog recipe never reads a set captured for patrons or authorities.
fn rehearse_recipe(
    batches: Batches,
    batch: Batch,
    recipe: elzevir_app::import::recipe::Recipe,
) -> Result<BatchReply, BatchError> {
    if batch.class.is_some() {
        return Err(BatchError::Missing("inaccessible batch".into()));
    }
    batches
        .rehearse_recipe(batch, recipe)
        .map(BatchReply::Recipe)
        .map_err(BatchError::Invalid)
}

/// Proposes a catalog draft for a source set that is not captured for one
/// class (spec `import-recipe.md`, "Choosing among alternatives").
fn propose_recipe(
    batches: Batches,
    batch: Batch,
    request: &elzevir_app::import::batches::ProposeRequest,
) -> Result<BatchReply, BatchError> {
    if batch.class.is_some() {
        return Err(BatchError::Missing("inaccessible batch".into()));
    }
    batches
        .propose_recipe(batch, request)
        .map(BatchReply::Proposal)
        .map_err(BatchError::Invalid)
}

/// Reviews or, with the stamp of that review, writes the next page of a
/// recipe or everything that is left of it; or shows the last review of
/// everything, or stops its writing.
fn write_command(
    data_dir: &Path,
    operator: u64,
    live: LiveStore<'_>,
    batches: Batches,
    mixed_access: bool,
    command: BatchCommand,
) -> Result<BatchReply, BatchError> {
    let load = |id: &str| load_for_access(&batches, id, mixed_access);
    match command {
        BatchCommand::RecipeWrite(id, revision, request) => {
            let batch = current_batch(load(&id)?, revision)?;
            recipe_write::run(data_dir, operator, live, batches, batch, &request)
        }
        BatchCommand::RecipeWhole(id, revision, request, from) => {
            let batch = current_batch(load(&id)?, revision)?;
            if request.approval.is_some() {
                return recipe_confirm::run(data_dir, operator, live, batches, batch, &request);
            }
            recipe_write::whole(data_dir, operator, batches, batch, &request, from)
        }
        BatchCommand::LastRecipeWhole(id, from) => {
            recipe_confirm::standing(data_dir, operator, &batches, &load(&id)?, from)
        }
        BatchCommand::StopRecipe(id) => recipe_confirm::stop(data_dir, operator, live, &load(&id)?),
        _ => Err(BatchError::Missing("inaccessible batch".into())),
    }
}

/// Rehearses a recipe's patron member, or reviews or writes its next page.
fn patron_command(
    data_dir: &Path,
    operator: u64,
    live: LiveStore<'_>,
    batches: Batches,
    mixed_access: bool,
    command: BatchCommand,
) -> Result<BatchReply, BatchError> {
    let patron_set =
        |id: &str, revision| current_batch(class_batch(&batches, id, Class::Patrons)?, revision);
    match command {
        BatchCommand::PatronRecipe(id, revision, recipe) => {
            let batch = patron_set(&id, revision)?;
            patron_access(data_dir, operator)?;
            rehearse_patron_recipe(batches, batch, *recipe)
        }
        BatchCommand::PatronPropose(id, revision) => {
            let batch = patron_set(&id, revision)?;
            patron_access(data_dir, operator)?;
            batches
                .propose_patron_recipe(batch)
                .map(BatchReply::PatronRecipe)
                .map_err(BatchError::Invalid)
        }
        BatchCommand::PatronWrite(id, revision, request) => {
            // A set captured for patrons needs the patrons permission only;
            // a mixed set needs the source inventory permission (point 10).
            let batch = match request.document {
                Document::Patrons(_) => patron_set(&id, revision)?,
                Document::Catalog(_) => {
                    current_batch(load_for_access(&batches, &id, mixed_access)?, revision)?
                }
            };
            recipe_patrons::run(data_dir, operator, live, batches, batch, &request)
        }
        _ => Err(BatchError::Missing("inaccessible batch".into())),
    }
}

/// The command line has no session, so the store decides before the patron
/// member is read ("Writing patrons", point 10).
fn patron_access(data_dir: &Path, operator: u64) -> Result<(), BatchError> {
    let actor =
        i64::try_from(operator).map_err(|_| BatchError::Invalid("invalid operator".into()))?;
    if elzevir_store::recipe_patron_access(&data_dir.join("elzevir.db"), actor, false)
        .map_err(BatchError::Unavailable)?
    {
        Ok(())
    } else {
        Err(BatchError::Missing("inaccessible batch".into()))
    }
}

/// Rehearses a recipe with patrons only against a set captured for patrons.
fn rehearse_patron_recipe(
    batches: Batches,
    batch: Batch,
    recipe: elzevir_app::import::recipe::PatronRecipe,
) -> Result<BatchReply, BatchError> {
    batches
        .rehearse_patron_recipe(batch, recipe)
        .map(BatchReply::PatronRecipe)
        .map_err(BatchError::Invalid)
}

/// The recipe last rehearsed against a catalog batch.
fn stored_recipe(batches: &Batches, batch: &Batch) -> Result<BatchReply, BatchError> {
    if batch.class.is_some() {
        return Err(BatchError::Missing("inaccessible batch".into()));
    }
    match batches.stored_recipe(batch) {
        Ok(Some(bytes)) => Ok(BatchReply::StoredRecipe(bytes)),
        Ok(None) => Err(BatchError::Missing("no recipe stored".into())),
        Err(error) => Err(BatchError::Unavailable(error)),
    }
}

/// Loads a batch the operator may see, or says that it is in the catalog already.
fn load_known(
    data_dir: &Path,
    live: LiveStore<'_>,
    batches: &Batches,
    id: &str,
    mixed_access: bool,
) -> Result<Batch, BatchError> {
    load_for_access(batches, id, mixed_access)
        .map_err(|missing| entered::gone(data_dir, live, id, missing))
}

fn load_for_access(batches: &Batches, id: &str, mixed_access: bool) -> Result<Batch, BatchError> {
    let batch = batches.load(id).map_err(BatchError::Missing)?;
    if batch.is_source_set() && !mixed_access {
        return Err(BatchError::Missing("inaccessible batch".into()));
    }
    Ok(batch)
}

fn current_batch(batch: Batch, revision: u64) -> Result<Batch, BatchError> {
    check_revision(&batch, revision)?;
    Ok(batch)
}

fn open_batches(
    data_dir: &Path,
    operator: u64,
    command: &BatchCommand,
) -> Result<Batches, BatchError> {
    let create = matches!(
        command,
        BatchCommand::Stage(..)
            | BatchCommand::StageSet(..)
            | BatchCommand::List
            | BatchCommand::ClassList(_)
    );
    let batches = Batches::open(data_dir, operator, create).map_err(BatchError::Unavailable)?;
    Ok(batches)
}

fn stage_sources(
    batches: &Batches,
    origin: String,
    inputs: elzevir_app::import::batches::SourceInputs,
    class: Option<Class>,
    mixed_access: bool,
) -> Result<BatchReply, BatchError> {
    if class.is_none() {
        require_mixed_access(mixed_access)?;
    }
    Ok(view(
        batches,
        batches
            .stage_sources(origin, inputs, None, class)
            .map_err(BatchError::Invalid)?,
        None,
    ))
}

fn stage(
    batches: &Batches,
    input: Box<dyn std::io::Read + Send>,
    selected: Option<ImportFormat>,
    mixed_access: bool,
) -> Result<BatchReply, BatchError> {
    let batch = batches.stage(input, selected, mixed_access)?;
    Ok(view(batches, batch, None))
}

fn archive_set(
    batches: &Batches,
    batch: &Batch,
    revision: u64,
    origin: String,
    positions: &[usize],
) -> Result<BatchReply, BatchError> {
    check_revision(batch, revision)?;
    batch.check_review().map_err(BatchError::Conflict)?;
    let child = batches
        .stage_archive_set(batch, origin, positions)
        .map_err(BatchError::Invalid)?;
    Ok(view(batches, child, None))
}

/// Lists the tables of a dump, or stages some as a set (ADR 0047).
fn dump_command(
    batches: Batches,
    mixed_access: bool,
    command: BatchCommand,
) -> Result<BatchReply, BatchError> {
    let load =
        |id: &str, revision| current_batch(load_for_access(&batches, id, mixed_access)?, revision);
    match command {
        BatchCommand::DumpTables(id, revision, member) => {
            let batch = load(&id, revision)?;
            batches
                .dump_tables(batch, member)
                .map(BatchReply::DumpTables)
                .map_err(BatchError::Invalid)
        }
        BatchCommand::TableSet(id, revision, member, choices, text) => {
            let child = batches
                .stage_table_set(&load(&id, revision)?, member, &choices, text)
                .map_err(BatchError::Invalid)?;
            Ok(view(&batches, child, None))
        }
        _ => Err(BatchError::Missing("inaccessible batch".into())),
    }
}

fn class_batch(batches: &Batches, id: &str, class: Class) -> Result<Batch, BatchError> {
    let batch = batches.load(id).map_err(BatchError::Missing)?;
    if batch.class != Some(class) {
        return Err(BatchError::Missing("inaccessible batch".into()));
    }
    Ok(batch)
}

fn require_mixed_access(allowed: bool) -> Result<(), BatchError> {
    if allowed {
        Ok(())
    } else {
        Err(BatchError::Missing("inaccessible batch".into()))
    }
}

fn list(
    batches: &Batches,
    live: LiveStore<'_>,
    mixed_access: bool,
) -> Result<BatchReply, BatchError> {
    let mut listed: Vec<_> = batches
        .list()
        .map_err(BatchError::Unavailable)?
        .into_iter()
        .filter(|b| mixed_access || b.format != "SourceSet")
        .collect();
    tell_unfinished(live, listed.iter_mut())?;
    Ok(BatchReply::List(listed))
}

/// Says of each batch how far an import that was confirmed and did not end went, on the
/// pages of the staff.
fn tell_unfinished<'a>(
    live: LiveStore<'_>,
    listed: impl Iterator<Item = &'a mut BatchSummary>,
) -> Result<(), BatchError> {
    let Some((imports, _)) = live else {
        return Ok(());
    };
    let mut unfinished = imports
        .store
        .unfinished_imports()
        .map_err(|error| BatchError::Unavailable(error.to_string()))?;
    for batch in listed {
        batch.unfinished = unfinished.remove(&batch.id);
    }
    Ok(())
}

fn cancel(
    batches: &Batches,
    mut batch: Batch,
    revision: Option<u64>,
    acknowledge: bool,
) -> Result<BatchReply, BatchError> {
    if let Some(revision) = revision {
        check_revision(&batch, revision)?;
    }
    if batch.state == State::Confirming && !acknowledge {
        return Err(BatchError::Conflict(
            "interrupted confirmation: check the catalog and acknowledge before cancelling".into(),
        ));
    }
    batches
        .stop_source_review(&batch)
        .map_err(BatchError::Unavailable)?;
    close(&mut batch);
    batches
        .save(&batch)
        .and_then(|()| batches.clean(&batch))
        .map_err(BatchError::Unavailable)?;
    Ok(BatchReply::Cancelled)
}

fn edit(
    batches: &Batches,
    mut batch: Batch,
    revision: u64,
    recipe: Recipe,
    format: FormatChoice,
    mixed_access: bool,
) -> Result<BatchReply, BatchError> {
    check_revision(&batch, revision)?;
    batch.check_review().map_err(BatchError::Conflict)?;
    recipe
        .validate()
        .map_err(|error| BatchError::Invalid(error.to_string()))?;
    let selection = match format {
        FormatChoice::Keep => Ok(()),
        FormatChoice::Detect => batches.choose_format(&mut batch, None, mixed_access),
        FormatChoice::Use(format) => batches.choose_format(&mut batch, Some(format), mixed_access),
    };
    selection?;
    if batch.archive.is_none()
        && (recipe.archive.is_some()
            || (batch.is_table() && (!recipe.edits.is_empty() || recipe.biblivre.is_some()))
            || (!batch.is_table() && recipe.table.is_some()))
    {
        return Err(BatchError::Refused(BatchRefusal::IncompatibleRecipe));
    }
    batch.recipe = recipe;
    batch.revision = batch
        .revision
        .checked_add(1)
        .ok_or_else(|| BatchError::Conflict("batch revision exhausted".into()))?;
    batch.preview_sha256 = None;
    batch.state = State::Review;
    batches.save(&batch).map_err(BatchError::Unavailable)?;
    Ok(view(batches, batch, None))
}

fn preview(
    data_dir: &Path,
    live: LiveStore<'_>,
    batches: &Batches,
    mut batch: Batch,
    revision: Option<u64>,
    from: Option<u64>,
) -> Result<BatchReply, BatchError> {
    if let Some(revision) = revision {
        check_revision(&batch, revision)?;
    }
    if let Some(set) = &batch.sources {
        batches
            .verify_set(&batch, set)
            .map_err(BatchError::Invalid)?;
        // A preview counts as activity for the retention (import-recipe.md, point 10).
        batches.save(&batch).map_err(BatchError::Unavailable)?;
        return Ok(view(batches, batch, None));
    }
    batch.check_review().map_err(BatchError::Conflict)?;
    let Prepared { preview, stamp, .. } = prepare(data_dir, live, batches, &batch, from)?;
    let ready = preview.report.issues.is_empty();
    batch.state = if ready { State::Ready } else { State::Review };
    batch.preview_sha256 = ready.then_some(stamp);
    batches.save(&batch).map_err(BatchError::Unavailable)?;
    Ok(view(batches, batch, Some(preview)))
}

// Kept apart so that `execute_batch` stays within the function length limit.
fn view_from(
    data_dir: &Path,
    live: LiveStore<'_>,
    batches: &Batches,
    batch: Batch,
    from: Option<u64>,
) -> Result<BatchReply, BatchError> {
    let preview = if let Some(from) = from.filter(|_| batch.check_review().is_ok()) {
        Some(prepare(data_dir, live, batches, &batch, Some(from))?.preview)
    } else {
        None
    };
    let far = entered::interrupted(data_dir, live, &batch)?;
    let mut reply = view(batches, batch, preview);
    if let BatchReply::Batch(view) = &mut reply {
        view.interrupted = far;
        tell_unfinished(live, std::iter::once(&mut view.batch))?;
    }
    Ok(reply)
}

fn view(batches: &Batches, batch: Batch, preview: Option<BatchPreview>) -> BatchReply {
    let table = table_source(batches, &batch);
    BatchReply::Batch(Box::new(BatchView {
        batch: batches.summary(&batch),
        sources: batch.sources,
        recipe: batch.recipe,
        archive: batch.archive,
        table,
        preview,
        interrupted: None,
    }))
}

/// Reads only the header of the selected spreadsheet, for the column mapping form.
///
/// Any failure yields `None`: the header only feeds that form, and the preview
/// reports the same failure with its location.
fn table_source(batches: &Batches, batch: &Batch) -> Option<TableSource> {
    let Some(selection) = &batch.recipe.archive else {
        if batch.archive.is_some() || !batch.is_table() {
            return None;
        }
        let settings = batch.table_settings().ok()?;
        let header = batches
            .with_source(batch, |input| first_row(input, &settings))
            .ok()?;
        return Some(TableSource { header, settings });
    };
    let source = batches.archive_source(batch).ok()?;
    match containers::select(&source, selection).ok()? {
        Selected::Workbook(rows) => {
            let header = rows.into_iter().next()?.cells;
            let settings = batch.settings_for(Some(Delimiter::Comma)).ok()?;
            Some(TableSource { header, settings })
        }
        Selected::File(bytes, detected) if is_delimited(detected, selection.format) => {
            let separator = table_delimiter(&bytes).or_else(|| {
                (detected.evidence == Evidence::EmptyInput).then_some(Delimiter::Comma)
            });
            let settings = batch.settings_for(separator).ok()?;
            let header = first_row(&mut bytes.as_slice(), &settings).ok()?;
            Some(TableSource { header, settings })
        }
        Selected::File(..) => None,
    }
}

fn first_row(input: &mut dyn BufRead, settings: &TableSettings) -> Result<Vec<String>, String> {
    TableReader::new(input, settings.delimiter, settings.encoding)
        .map_err(|error| error.to_string())?
        .next()
        .transpose()
        .map_err(|error| error.to_string())?
        .map(|row| row.cells)
        .ok_or_else(|| "empty spreadsheet".to_owned())
}

fn check_revision(batch: &Batch, revision: u64) -> Result<(), BatchError> {
    if batch.revision == revision {
        Ok(())
    } else {
        Err(BatchError::Conflict("stale batch revision".into()))
    }
}

fn close(batch: &mut Batch) {
    batch.state = State::Closed;
    batch.recipe = Recipe::default();
    batch.preview_sha256 = None;
}

fn options(batch: &Batch) -> ImportOptions {
    ImportOptions {
        biblivre: batch.recipe.biblivre.as_deref().cloned(),
        matching: batch.recipe.matching,
        origin: batch.recipe.origin.clone(),
        local_note_visibility: batch.recipe.local_note_visibility,
        ..ImportOptions::default()
    }
}

struct Prepared {
    input: PreparedInput,
    preview: BatchPreview,
    stamp: String,
    /// SHA-256 of the content that enters, by which the same file is known again.
    sha256: String,
}

enum PreparedInput {
    Marc(File),
    Table(PreparedTable),
}

impl PreparedInput {
    fn reserved(&self) -> Result<u64, BatchError> {
        match self {
            Self::Marc(file) => file
                .metadata()
                .map(|metadata| metadata.len())
                .map_err(|error| BatchError::Unavailable(error.to_string())),
            Self::Table(_) => Ok(0),
        }
    }

    fn submit<S: RecordSink>(
        self,
        sink: &S,
        options: &ImportOptions,
    ) -> Result<ImportReport, ImportError> {
        match self {
            Self::Marc(file) => import_marc21(BufReader::new(file), sink, options),
            Self::Table(mut table) => {
                table.apply_review(options);
                table.submit(sink, options.matching)
            }
        }
    }
}

fn prepare(
    data_dir: &Path,
    live: LiveStore<'_>,
    batches: &Batches,
    batch: &Batch,
    from: Option<u64>,
) -> Result<Prepared, BatchError> {
    let mut prepared = prepare_source(data_dir, live, batches, batch, from)?;
    prepared.preview.already = entered::same_file(data_dir, live, &prepared.sha256)?;
    Ok(prepared)
}

fn prepare_source(
    data_dir: &Path,
    live: LiveStore<'_>,
    batches: &Batches,
    batch: &Batch,
    from: Option<u64>,
) -> Result<Prepared, BatchError> {
    if batch.archive.is_some() {
        return prepare_archive(data_dir, live, batches, batch, from);
    }
    if batch.is_table() {
        let settings = batch.table_settings().map_err(BatchError::Invalid)?;
        // The outer result is the source read; the inner one keeps the typed refusal.
        return batches
            .with_source(batch, |input| {
                Ok(prepare_table(
                    data_dir,
                    live,
                    batch,
                    from,
                    Evidence::DelimitedRows,
                    |codes| {
                        sheet::prepare(
                            input,
                            &settings,
                            codes,
                            &batch.recipe.exclude,
                            &batch.recipe.accept_missing_barcodes,
                        )
                    },
                ))
            })
            .map_err(BatchError::Invalid)?;
    }
    let rendered = batches.render(batch, from)?;
    prepare_marc(data_dir, live, batch, from, rendered)
}

fn prepare_archive(
    data_dir: &Path,
    live: LiveStore<'_>,
    batches: &Batches,
    batch: &Batch,
    from: Option<u64>,
) -> Result<Prepared, BatchError> {
    let recipe = &batch.recipe;
    let selection = recipe
        .archive
        .as_ref()
        .ok_or(BatchError::Refused(BatchRefusal::ChooseMember))?;
    let source = batches.archive_source(batch).map_err(BatchError::Invalid)?;
    let selected = containers::select(&source, selection).map_err(SourceFailure::from)?;
    drop(source);
    // A file is the same inside an archive or out of it; of a workbook, each sheet is one.
    let sha256 = match &selected {
        Selected::File(bytes, _) => format!("{:x}", Sha256::digest(bytes)),
        Selected::Workbook(_) => {
            let sheet = (
                Batches::sent_sha256(batch),
                &selection.member,
                &selection.sheet,
            );
            elzevir_app::import::independent::fingerprint(&sheet)
                .map_err(|error| BatchError::Invalid(error.to_string()))?
        }
    };
    let prepared = match selected {
        Selected::Workbook(rows) => {
            check_table_recipe(recipe)?;
            let settings = batch
                .settings_for(Some(Delimiter::Comma))
                .map_err(BatchError::Invalid)?;
            prepare_table(
                data_dir,
                live,
                batch,
                from,
                Evidence::WorkbookSheet,
                |codes| {
                    sheet::prepare_rows(
                        rows.into_iter().map(Ok),
                        &settings,
                        codes,
                        &recipe.exclude,
                        &recipe.accept_missing_barcodes,
                    )
                },
            )
        }
        Selected::File(bytes, detected) if is_delimited(detected, selection.format) => {
            check_table_recipe(recipe)?;
            let separator = table_delimiter(&bytes).or_else(|| {
                (detected.evidence == Evidence::EmptyInput).then_some(Delimiter::Comma)
            });
            let settings = batch.settings_for(separator).map_err(BatchError::Invalid)?;
            prepare_table(
                data_dir,
                live,
                batch,
                from,
                Evidence::DelimitedRows,
                |codes| {
                    sheet::prepare(
                        bytes.as_slice(),
                        &settings,
                        codes,
                        &recipe.exclude,
                        &recipe.accept_missing_barcodes,
                    )
                },
            )
        }
        Selected::File(bytes, _) => {
            if recipe.table.is_some() {
                return Err(BatchError::Refused(BatchRefusal::MappingNotForMember));
            }
            let rendered =
                batches.render_member(batch, from, Cursor::new(bytes), selection.format)?;
            prepare_marc(data_dir, live, batch, from, rendered)
        }
    }?;
    Ok(Prepared { sha256, ..prepared })
}

fn check_table_recipe(recipe: &Recipe) -> Result<(), BatchError> {
    if !recipe.edits.is_empty() || recipe.biblivre.is_some() {
        return Err(BatchError::Refused(BatchRefusal::EditsNotForSpreadsheet));
    }
    Ok(())
}

fn prepare_table(
    data_dir: &Path,
    live: LiveStore<'_>,
    batch: &Batch,
    from: Option<u64>,
    evidence: Evidence,
    source: impl FnOnce(&CodeLists) -> Result<PreparedTable, SheetError>,
) -> Result<Prepared, BatchError> {
    let first = from.unwrap_or_default();
    let (table, mut report) = match live {
        Some((imports, _)) => {
            imports
                .store
                .readers()
                .preview_table_source(&batch.recipe, first, source)
        }
        None => elzevir_store::preview_table_source(
            &data_dir.join("elzevir.db"),
            &batch.recipe,
            first,
            source,
        ),
    }
    .map_err(|error| match error {
        // The header needs a mapping, or the saved one no longer matches it: both
        // are fixed in the column form, which the refusal points to.
        PreviewError::Sheet(SheetError::Profile(detail)) => {
            BatchError::Refused(BatchRefusal::ColumnMapping { detail })
        }
        PreviewError::Sheet(SheetError::Cell {
            row,
            column,
            reason,
            ..
        }) => BatchError::Refused(BatchRefusal::Cell {
            row,
            column,
            reason,
        }),
        PreviewError::Sheet(SheetError::DuplicateBarcode {
            row,
            first,
            barcode,
        }) => BatchError::Refused(BatchRefusal::RepeatedBarcode {
            row,
            first,
            barcode,
        }),
        error => BatchError::Invalid(error.to_string()),
    })?;
    let stamp = Batches::table_stamp(batch, &table).map_err(BatchError::Invalid)?;
    let stamp = catalog_stamp(&stamp, &report)?;
    let mut rendered = RenderReport::for_table(&table, from);
    rendered.detection.evidence = evidence;
    rendered.review(&mut report, &batch.recipe);
    let found = found(live, &rendered, &report)?;
    Ok(Prepared {
        input: PreparedInput::Table(table),
        preview: BatchPreview {
            rendered,
            report,
            codes: registry_names(live),
            found,
            already: None,
        },
        stamp,
        sha256: Batches::sent_sha256(batch),
    })
}

/// The stored records that the shown ones match, for the pages of the staff.
fn found(
    live: LiveStore<'_>,
    rendered: &RenderReport,
    report: &PreviewReport,
) -> Result<BTreeMap<i64, MatchedRecord>, BatchError> {
    let Some((imports, _)) = live else {
        return Ok(BTreeMap::new());
    };
    let shown: BTreeSet<u64> = rendered.source.iter().map(|one| one.record - 1).collect();
    let matched = report.matches.iter().filter(|(at, _)| shown.contains(at));
    imports
        .store
        .matched_records(matched.map(|(_, instance)| *instance))
        .map_err(|error| BatchError::Unavailable(error.to_string()))
}

/// The registries the review screen shows by name. A failed read only costs the
/// names: the blocks then show identifiers and edge codes, and the preview stays valid.
fn registry_names(live: LiveStore<'_>) -> Option<CodeLists> {
    live.and_then(|(imports, _)| imports.store.codes().ok())
}

fn prepare_marc(
    data_dir: &Path,
    live: LiveStore<'_>,
    batch: &Batch,
    from: Option<u64>,
    (mut file, rendered, stamp): (File, RenderReport, String),
) -> Result<Prepared, BatchError> {
    let input = BufReader::new(&mut file);
    let mut report = match live {
        Some((imports, _)) => {
            imports
                .store
                .readers()
                .preview_import_page(input, options(batch), from.unwrap_or(0))
        }
        None => elzevir_store::preview_import(&data_dir.join("elzevir.db"), input, options(batch)),
    }
    .map_err(|error| BatchError::Invalid(error.to_string()))?;
    let stamp = catalog_stamp(&stamp, &report)?;
    file.rewind()
        .map_err(|error| BatchError::Unavailable(error.to_string()))?;
    rendered.review(&mut report, &batch.recipe);
    let found = found(live, &rendered, &report)?;
    Ok(Prepared {
        input: PreparedInput::Marc(file),
        preview: BatchPreview {
            rendered,
            report,
            codes: registry_names(live),
            found,
            already: None,
        },
        stamp,
        sha256: Batches::sent_sha256(batch),
    })
}

fn catalog_stamp(source: &str, report: &PreviewReport) -> Result<String, BatchError> {
    elzevir_app::import::independent::stamp(source.as_bytes(), &report.scopes)
        .map_err(|error| BatchError::Invalid(error.to_string()))
}

/// Refuses a CLI confirmation before any record is sent when the writer would refuse
/// `--operator` (audit finding B-01): a record-by-record refusal would leave the batch
/// interrupted. An ID with no staff account is a local operator (Paulo, 2026-12-16).
/// Catalog writes need the staff interface and cataloguing, as `WriteCommand::allowed`
/// says for `Catalog`; the writer still checks every record.
pub(crate) fn require_catalog_writer(data_dir: &Path, operator: u64) -> Result<(), BatchError> {
    let actor = i64::try_from(operator)
        .map(StaffId)
        .map_err(|_| BatchError::Missing("invalid operator".into()))?;
    let standing = elzevir_store::cli_operator_standing(&data_dir.join("elzevir.db"), actor)
        .map_err(|error| BatchError::Unavailable(error.to_string()))?;
    let cause = match standing {
        Standing::NoAccount => return Ok(()),
        Standing::Disabled => OperatorCause::Disabled,
        Standing::Active(granted) => {
            match [Permission::StaffInterface, Permission::Cataloguing]
                .into_iter()
                .find(|needed| !granted.contains(needed))
            {
                None => return Ok(()),
                Some(missing) => OperatorCause::Lacks(missing),
            }
        }
    };
    Err(BatchRefusal::OperatorNotPermitted { operator, cause }.into())
}

/// Refuses a batch that is not in a state to enter the catalog.
fn require_confirmable(batch: &Batch) -> Result<(), BatchError> {
    if batch.is_source_set() {
        return Err(BatchError::Conflict(
            "source sets are inventory only".into(),
        ));
    }
    if !batch.ordered.is_empty() {
        // Its ordered records were created or found with their lines; confirming the rest
        // would import those again (docs/specs/acquisitions/orders.md, item 15).
        return Err(BatchError::Conflict(
            "records of this batch were ordered, so it is not imported".into(),
        ));
    }
    if batch.state != State::Ready {
        return Err(BatchError::Conflict(format!(
            "batch is {:?} and cannot be confirmed",
            batch.state
        )));
    }
    Ok(())
}

/// What the library says of its MARC records: the types of its items, the field of its
/// content warnings, and how the prices and the call numbers of its items are kept.
fn read_from_marc(
    store: &ElzevirStore,
    today: jiff::civil::Date,
    options: &mut ImportOptions,
) -> Result<(), BatchError> {
    options.translations = store
        .type_translations()
        .map_err(|error| BatchError::Unavailable(error.to_string()))?;
    options.warning_field = store
        .warning_field()
        .map_err(|error| BatchError::Unavailable(error.to_string()))?;
    options.call_number_from = store
        .call_number_from()
        .map_err(|error| BatchError::Unavailable(error.to_string()))?;
    options.koha_prices = store
        .koha_prices(today)
        .map_err(|error| BatchError::Unavailable(error.to_string()))?;
    Ok(())
}

/// The library's day.
fn library_day(data_dir: &Path, live: LiveStore<'_>) -> Result<jiff::civil::Date, BatchError> {
    let zone = match live {
        Some((imports, _)) => imports.zone.clone(),
        None => {
            crate::config::load(data_dir)
                .map_err(BatchError::Unavailable)?
                .time_zone
        }
    };
    Ok(jiff::Timestamp::now().to_zoned(zone).date())
}

/// How the records of a reviewed batch are written: with the originals and the scopes that
/// its review found.
fn reviewed_options(batch: &Batch, preview: &mut BatchPreview) -> ImportOptions {
    let mut options = options(batch);
    options.originals = std::mem::take(&mut preview.rendered.originals);
    let scopes = preview.report.scopes.iter();
    options.reviewed = scopes.map(|(_, scope)| scope.clone()).collect();
    options
}

fn confirm(
    data_dir: &Path,
    operator: u64,
    live: LiveStore<'_>,
    batches: &Batches,
    mut batch: Batch,
) -> Result<Completion, BatchError> {
    require_confirmable(&batch)?;
    if live.is_none() {
        require_catalog_writer(data_dir, operator)?;
    }
    let Prepared {
        input,
        mut preview,
        stamp,
        sha256,
    } = prepare(data_dir, live, batches, &batch, None)?;
    if batch.preview_sha256.as_deref() != Some(stamp.as_str()) {
        return Err(BatchError::Conflict(
            "preview identity changed; review the batch again".into(),
        ));
    }
    if !preview.report.issues.is_empty() {
        return Err(BatchError::Conflict(
            "catalog validation changed; review the batch again".into(),
        ));
    }
    let (report, import) = if preview.report.read == 0 {
        (Ok(ImportReport::default()), Ok(None))
    } else {
        let local;
        // The CLI writes as its `--operator`, like CLI registrations, so the
        // audit log names it and the writer applies the same account checks
        // as Staff (disabled accounts, cataloguing permission).
        let (store, actor) = if let Some((imports, actor)) = live {
            (imports.store.as_ref(), actor)
        } else {
            let actor = i64::try_from(operator)
                .map(StaffId)
                .map_err(|_| BatchError::Missing("invalid operator".into()))?;
            local = crate::open_store(data_dir).map_err(BatchError::Unavailable)?;
            (&local.store, actor)
        };
        let mut options = reviewed_options(&batch, &mut preview);
        if matches!(input, PreparedInput::Marc(_)) {
            read_from_marc(store, library_day(data_dir, live)?, &mut options)?;
        }
        let reserved = input.reserved()?;
        batch.state = State::Confirming;
        batch.sent = Some(preview.report.prepared);
        batches
            .save_reserved(&batch, reserved)
            .map_err(BatchError::Unavailable)?;
        let source = ImportSource::new(ImportWay::Prepared, None, options.origin.as_deref())
            .with_digest(sha256);
        let numbered = store
            .open_staged_import(
                Some(actor),
                source,
                Some(batch.id.clone()),
                jiff::Timestamp::now(),
            )
            .map_err(BatchError::Unavailable)?;
        let number = numbered.batch();
        let report = input.submit(&numbered, &options);
        // Ended also when it stopped midway: what entered is undone by the same number.
        let import = numbered
            .close(preview.report.read, jiff::Timestamp::now())
            .map_err(|error| (number, error));
        (report, import)
    };
    // The records are in even when their import could not be ended: the number still finds them.
    let (import, unended) = match import {
        Ok(import) => (import, None),
        Err((number, error)) => (Some(number), Some(error)),
    };
    let report = match report {
        Ok(report) => report,
        Err(error) => {
            return Ok(Completion {
                receipt: None,
                refusals: Vec::new(),
                error: Some(format!(
                    "confirmation interrupted: {error}. Check the catalog before cancelling the batch"
                )),
                import,
                left: LeftInSource::default(),
            });
        }
    };
    let mut completion = outcome(&preview, &report);
    completion.import = import;
    completion.error = unended;
    if report.failures.iter().any(|failure| {
        matches!(
            failure.failure,
            RecordFailure::Rejected(RecordRejected::Storage(_) | RecordRejected::WriterGone)
        )
    }) {
        completion.error =
            Some("confirmation interrupted; check the catalog before cancelling the batch".into());
        return Ok(completion);
    }
    close(&mut batch);
    batch.receipt = serde_json::to_value(&completion.receipt)
        .map(Some)
        .map_err(|_| BatchError::Unavailable("cannot encode receipt".into()))?;
    if let Err(error) = batches.save(&batch).and_then(|()| batches.clean(&batch)) {
        completion.error = Some(error);
    }
    Ok(completion)
}

fn outcome(preview: &BatchPreview, report: &ImportReport) -> Completion {
    let receipt = Receipt {
        read: preview.rendered.read,
        prepared: preview.report.prepared,
        excluded: preview.rendered.excluded,
        unreadable: preview.rendered.unreadable.len(),
        uncompared: preview.report.uncompared,
        stored: report.imported,
        matched: report.matched.len(),
        replaced: report.replaced,
        skipped: report.skipped,
        failed: report.failures.len(),
        items_stored: report.items,
        items_replaced: report.replaced_items,
        items_refused: report.item_failures.len()
            + report
                .failures
                .iter()
                .filter(|failure| {
                    matches!(
                        failure.failure,
                        RecordFailure::Rejected(RecordRejected::Refused(
                            CatalogRefusal::NativeItem { .. }
                        ))
                    )
                })
                .count(),
    };
    let records = report.failures.iter().map(|failure| {
        let target = match &failure.failure {
            RecordFailure::Rejected(RecordRejected::Refused(refusal)) => native_detail(refusal),
            _ => None,
        };
        let (item, detail) = match (&failure.failure, target) {
            (_, Some((item, detail))) => (Some(item), Some(detail)),
            (
                RecordFailure::Rejected(RecordRejected::Refused(CatalogRefusal::ImportConflict(
                    reason,
                ))),
                None,
            ) => (None, Some(reason.clone())),
            _ => (None, None),
        };
        (failure.index, failure.offset, item, detail)
    });
    let items = report.item_failures.iter().map(|failure| {
        (
            failure.index,
            0,
            Some(failure.position + 1),
            native_detail(&failure.refusal).map(|(_, detail)| detail),
        )
    });
    let mut failures: Vec<_> = records.chain(items).collect();
    failures.sort_unstable();
    let refusals = failures.into_iter().map(|(index, offset, item, detail)| {
        let (index, offset) = if preview.rendered.detection.format == ImportFormat::Delimited {
            preview
                .rendered
                .selected_index(index)
                .map_or((index, offset), |selected| {
                    preview.rendered.source_position(selected as u64, offset)
                })
        } else {
            preview.rendered.source_position(index, offset)
        };
        Refusal {
            record: index + 1,
            offset,
            item,
            detail,
        }
    });
    let mut left = report.left.clone();
    left.relocate(|index| preview.rendered.source_position(index, 0).0);
    let unreadable = preview.rendered.unreadable.iter().map(|failed| Refusal {
        record: failed.index + 1,
        offset: failed.offset,
        item: None,
        detail: Some(failed.failure.to_string()),
    });
    let mut refusals: Vec<Refusal> = unreadable.chain(refusals).collect();
    refusals.sort_by_key(|refusal| refusal.record);
    Completion {
        receipt: Some(receipt),
        refusals,
        error: None,
        import: None,
        left,
    }
}

fn native_detail(refusal: &CatalogRefusal) -> Option<(usize, String)> {
    if let CatalogRefusal::NativeItem { position, .. } = refusal {
        Some((*position, refusal.to_string()))
    } else {
        None
    }
}

fn class_list(batches: &Batches, class: Class) -> Result<BatchReply, BatchError> {
    let mut owned = batches.list().map_err(BatchError::Unavailable)?;
    owned.retain(|b| b.class == Some(class));
    Ok(BatchReply::List(owned))
}
