// SPDX-License-Identifier: GPL-3.0-or-later
//! Review and write one page of a recipe to the catalog (ADR 0016; spec
//! `import-recipe.md`, Writing a recipe). The preview reads, for each row,
//! the record its identity is bound to or the Instances its identifier
//! matches; the writer reads the same again and refuses the page when the
//! stamp no longer holds.
use crate::{
    CommandFailed, ReadPool, WriteTx,
    authority_matching::{self, Usage},
    catalog::{self, HeadingSource},
    import_register, recipe_confirm, record_bin,
};
use elzevir_app::{
    catalog::{AuthorityLink, CatalogCommand, CatalogOutput, CatalogRefusal},
    commands::{WriteOutput, WriteRefusal},
    import::{
        independent::fingerprint,
        joint_catalog::{Checkpoint, Page as Window},
        recipe::{
            confirm::{ChangedRow, judge},
            item_write::{ItemBatch, ItemChoice, ItemOutcome, ItemReview},
            link_values::{HeadingRow, LinkRefusal},
            project::{ProjectedRow, SYSTEM},
            rehearse::RefusedLink,
            whole::Decided,
            write::{
                Choice, Counts, Earlier, Lineage, OnMatch, Outcome, Page, Refusal, Review, Seen,
                classify,
            },
        },
        register::{ImportSource, ImportWay},
    },
};
use elzevir_domain::{
    catalog::{BatchId, InstanceId},
    statement::EntityKind,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
    path::Path,
};

// A sibling file keeps the lineage writer apart without turning this
// module into a directory.
#[path = "recipe_items.rs"]
mod items;
#[path = "recipe_lineage.rs"]
mod lineage;

const UNAVAILABLE: &str = "recipe catalog observation unavailable";

/// What the catalog showed for one row.
///
/// `own` is the import being written, whose records are no candidates.
fn seen(
    c: &Connection,
    (origin, own): (&str, Option<i64>),
    row: &ProjectedRow,
    choice: Choice,
) -> Result<Seen, String> {
    let mut bound = c
        .prepare_cached(
            "SELECT instance_id FROM import_identities
             WHERE origin=?1 AND entity='instance' AND system=?2 AND external_id=?3
             ORDER BY instance_id LIMIT 2",
        )
        .and_then(|mut q| {
            q.query_map(params![origin, SYSTEM, row.external_id], |r| r.get(0))?
                .collect::<Result<Vec<i64>, _>>()
        })
        .map_err(|_| UNAVAILABLE)?;
    if bound.len() > 1 {
        return Err("ambiguous recipe row identity".into());
    }
    if let Some(instance) = bound.pop() {
        let stored =
            crate::export::records_after(c, Some(InstanceId(instance - 1)), NonZeroUsize::MIN)
                .map_err(|_| UNAVAILABLE)?
                .into_iter()
                .find(|stored| stored.instance.0 == instance)
                .ok_or(UNAVAILABLE)?;
        let source_row = c
            .query_row(
                "SELECT row_sha256 FROM import_source_rows
                 WHERE origin=?1 AND system=?2 AND external_id=?3 AND instance_id=?4",
                params![origin, SYSTEM, row.external_id, instance],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| UNAVAILABLE)?;
        return Ok(Seen::Bound {
            instance,
            stored: Box::new(stored.record),
            source_row,
        });
    }
    let mut candidates = BTreeSet::new();
    let mut q = c
        .prepare_cached(
            "SELECT instance_id FROM match_keys
             WHERE rule=?1 AND key=?2 AND NOT EXISTS (
                 SELECT 1 FROM import_batch_rows r
                 WHERE r.batch_id=?3 AND r.instance_id=match_keys.instance_id
                   AND r.entity_kind=3 AND r.entity_id=r.instance_id AND r.created=1)",
        )
        .map_err(|_| UNAVAILABLE)?;
    for key in choice.keys(&row.record) {
        let ids = q
            .query_map(params![key.rule.code(), key.key, own], |r| {
                r.get::<_, i64>(0)
            })
            .and_then(Iterator::collect::<Result<Vec<_>, _>>)
            .map_err(|_| UNAVAILABLE)?;
        candidates.extend(ids);
    }
    Ok(Seen::Unbound {
        candidates: candidates.into_iter().collect(),
    })
}

/// Whether the catalog command would accept a heading with `links`; a
/// storage failure is not a refusal of the row.
fn accepts(
    c: &Connection,
    source: HeadingSource<'_>,
    usage: Usage<'_>,
    links: &[AuthorityLink],
) -> Result<bool, String> {
    match authority_matching::resolve(c, source, usage, links) {
        Ok(_) => Ok(true),
        Err(CommandFailed::Rejected(_)) => Ok(false),
        Err(_) => Err(UNAVAILABLE.to_owned()),
    }
}

/// The first linked heading of `row`, contributions then subjects, that
/// the catalog command would refuse when it creates the record: one whose
/// identifiers point, in `origin`, to an authority of another kind or to
/// more than one (spec `import-recipe.md`, Writing links, point 5).
fn refused_heading(
    c: &Connection,
    origin: &str,
    row: &ProjectedRow,
) -> Result<Option<RefusedLink>, String> {
    let source = HeadingSource::Import(Some(origin));
    let refused = |at: &HeadingRow| {
        Some(RefusedLink {
            member: at.member,
            row: at.row,
            reason: LinkRefusal::Heading,
        })
    };
    let headings = &row.heading_rows;
    let contributions = &row.record.contributions;
    let linked = contributions
        .get(
            contributions
                .len()
                .saturating_sub(headings.contributions.len())..,
        )
        .unwrap_or_default();
    for (contribution, at) in linked.iter().zip(&headings.contributions) {
        if !accepts(
            c,
            source,
            Usage::Contributor(contribution.kind),
            &contribution.identifiers,
        )? {
            return Ok(refused(at));
        }
    }
    let subjects = &row.record.subjects;
    let linked = subjects
        .get(subjects.len().saturating_sub(headings.subjects.len())..)
        .unwrap_or_default();
    for (subject, at) in linked.iter().zip(&headings.subjects) {
        let stored = catalog::as_stored(subject);
        if !accepts(
            c,
            source,
            Usage::Subject(stored.as_ref()),
            &stored.identifiers,
        )? {
            return Ok(refused(at));
        }
    }
    Ok(None)
}

/// What a page writes besides its rows: the source set, the matching, the
/// mapped targets and, for a recipe that maps Items, their choice.
#[derive(Clone, Copy)]
struct Plan<'a> {
    origin: &'a str,
    choice: Choice,
    targets: &'a [String],
    items: Option<&'a ItemChoice>,
}

impl<'a> Plan<'a> {
    fn of(page: &'a Page) -> Self {
        Self {
            origin: &page.origin,
            choice: page.choice,
            targets: &page.targets,
            items: page.items.as_ref(),
        }
    }
}

/// Each row's outcome and Item outcome, and the stamp over what was read.
struct Observed {
    outcomes: Vec<Outcome>,
    items: Vec<Vec<ItemOutcome>>,
    stamp: String,
}

/// What the rows decided so far leave for the ones after them.
#[derive(Default)]
struct Before {
    earlier: Earlier,
    copies: Option<ItemBatch>,
}

/// Every row's outcome and the stamp over what was read.
fn observe(
    c: &Connection,
    plan: Plan<'_>,
    rows: &[ProjectedRow],
    checkpoint: &Checkpoint,
    before: &mut Before,
) -> Result<Observed, String> {
    let Plan {
        origin,
        choice,
        targets,
        items,
    } = plan;
    if !choice.is_valid() {
        return Err("invalid recipe matching".into());
    }
    // Whoever asks for a record for each row gets one also for the rows that
    // repeat an identifier, on this page or on one already written.
    let own = match choice.on_match {
        OnMatch::Create => import_register::by_pages(c, checkpoint).map_err(|_| UNAVAILABLE)?,
        OnMatch::Keep => None,
    };
    let mut identities = BTreeSet::new();
    let mut observed = Vec::with_capacity(rows.len());
    let mut outcomes = Vec::with_capacity(rows.len());
    for row in rows {
        if !identities.insert(&row.external_id) {
            return Err("duplicate recipe row identity".into());
        }
        let seen = seen(c, (origin, own), row, choice)?;
        let mut outcome = classify(row, &seen, choice, targets, &before.earlier);
        let creates = match outcome {
            Outcome::New => true,
            Outcome::Matched { .. } => choice.on_match != OnMatch::Keep,
            _ => false,
        };
        if creates && let Some(link) = refused_heading(c, origin, row)? {
            outcome = Outcome::Refused {
                reason: Refusal::Link,
                link: Some(link),
            };
        }
        before.earlier.add(row, &outcome, choice);
        outcomes.push(outcome);
        observed.push(seen);
    }
    let stamp = match items {
        // A page without Items keeps the stamp it had before Items existed.
        None => fingerprint(&(
            "recipe-catalog-v3",
            origin,
            choice,
            targets,
            rows,
            observed,
            checkpoint,
        )),
        Some(item_choice) => {
            let batch = before.copies.get_or_insert_with(|| item_choice.batch());
            let (decided, seen_items) =
                items::decide(c, origin, (batch, choice.on_match), rows, &outcomes)?;
            let stamp = fingerprint(&(
                "recipe-catalog-v4",
                (origin, choice, targets, rows, observed, checkpoint),
                (item_choice, seen_items, &decided),
            ));
            return Ok(Observed {
                outcomes,
                items: decided,
                stamp: stamp.map_err(|_| UNAVAILABLE)?,
            });
        }
    }
    .map_err(|_| UNAVAILABLE)?;
    Ok(Observed {
        items: vec![Vec::new(); outcomes.len()],
        outcomes,
        stamp,
    })
}

/// Whether a page starts at the cursor and its rows are in it, in order. The
/// page may have more rows than it writes: the ones the recipe leaves out.
fn verify_window(
    c: &Connection,
    checkpoint: &Checkpoint,
    rows: &[ProjectedRow],
) -> Result<(), String> {
    let page = checkpoint.page;
    let mut next = page.committed;
    let within = rows.iter().all(|row| {
        // Data row 0 is logical row 2.
        let at = usize::try_from(row.row)
            .ok()
            .and_then(|at| at.checked_sub(2));
        let inside = at.is_some_and(|at| (next..page.end).contains(&at));
        next = at.map_or(next, |at| at.saturating_add(1));
        inside
    });
    if within && page.end > page.committed {
        crate::joint_catalog::verify_window(c, Some(checkpoint), page.end - page.committed)
    } else {
        Err("catalog page changed".into())
    }
}

/// The review of the decided rows of one page.
fn review_of(plan: Plan<'_>, rows: &[ProjectedRow], observed: &Observed, page: Window) -> Review {
    let mut review = Review {
        page,
        choice: plan.choice,
        counts: Counts::default(),
        differs: Vec::new(),
        refused: Vec::new(),
        untitled: Vec::new(),
        sample: Vec::new(),
        preserved: Vec::new(),
        items: plan.items.map(|_| ItemReview::default()),
        links: Vec::new(),
    };
    for ((row, outcome), copies) in rows.iter().zip(&observed.outcomes).zip(&observed.items) {
        review.add(row, outcome);
        if let Some(listed) = review.items.as_mut() {
            for (projected, item) in row.items.iter().zip(copies) {
                listed.add(projected, item);
            }
        }
    }
    review
}

/// Reviews the pages a recipe has still to write one after the other, as the
/// writer would find them had it written the ones before (ADR 0048, items 1
/// to 4). Nothing is written, and each page is read in a snapshot of its own,
/// so that a long review does not keep the log of the database from shrinking.
pub struct RecipeReviewer {
    pool: ReadPool,
    actor: i64,
    origin: String,
    choice: Choice,
    targets: Vec<String>,
    items: Option<ItemChoice>,
    before: Before,
    begun: bool,
}

impl RecipeReviewer {
    /// A reviewer that has seen no page yet.
    /// # Errors
    /// Reports a catalog that cannot be read.
    pub fn open(
        path: &Path,
        actor: i64,
        origin: &str,
        (choice, targets, items): (Choice, Vec<String>, Option<ItemChoice>),
    ) -> Result<Self, String> {
        Ok(Self {
            pool: ReadPool::open(path, NonZeroUsize::MIN).map_err(|_| UNAVAILABLE)?,
            actor,
            origin: origin.to_owned(),
            choice,
            targets,
            items,
            before: Before::default(),
            begun: false,
        })
    }

    /// Decides the next page.
    /// # Errors
    /// As [`review_recipe_page`]. Only the first page has to start at the
    /// cursor: the ones before it were not written.
    pub fn page(
        &mut self,
        rows: &[ProjectedRow],
        checkpoint: &Checkpoint,
    ) -> Result<Decided, String> {
        let first = !std::mem::replace(&mut self.begun, true);
        let (actor, before) = (self.actor, &mut self.before);
        let plan = Plan {
            origin: &self.origin,
            choice: self.choice,
            targets: &self.targets,
            items: self.items.as_ref(),
        };
        self.pool.read(|c| {
            let tx = c.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
            if !crate::elzevir::mixed_permissions(&tx, actor).map_err(|_| UNAVAILABLE)? {
                return Err("inaccessible batch".into());
            }
            if first {
                verify_window(&tx, checkpoint, rows)?;
            }
            let observed = observe(&tx, plan, rows, checkpoint, before)?;
            Ok(Decided {
                review: review_of(plan, rows, &observed, checkpoint.page),
                outcomes: observed.outcomes,
                items: observed.items,
            })
        })
    }
}

/// Reviews one page in a single read snapshot.
/// # Errors
/// Refuses an actor without the source and cataloguing permissions, a
/// stale cursor, an invalid matching choice, a repeated identity in the
/// page and an identity bound to several records.
pub fn review_recipe_page(
    path: &Path,
    actor: i64,
    origin: &str,
    (choice, targets, items): (Choice, Vec<String>, Option<ItemChoice>),
    rows: Vec<ProjectedRow>,
    checkpoint: Checkpoint,
    lineage: Lineage,
) -> Result<(Review, Page), String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| UNAVAILABLE)?
        .read(|c| {
            let tx = c.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
            if !crate::elzevir::mixed_permissions(&tx, actor).map_err(|_| UNAVAILABLE)? {
                return Err("inaccessible batch".into());
            }
            verify_window(&tx, &checkpoint, &rows)?;
            let plan = Plan {
                origin,
                choice,
                targets: &targets,
                items: items.as_ref(),
            };
            let observed = observe(&tx, plan, &rows, &checkpoint, &mut Before::default())?;
            let review = review_of(plan, &rows, &observed, checkpoint.page);
            Ok((
                review,
                Page {
                    origin: origin.to_owned(),
                    choice,
                    targets,
                    rows,
                    checkpoint,
                    stamp: observed.stamp,
                    lineage,
                    items,
                    confirmed: None,
                },
            ))
        })
}

fn refused(reason: &str) -> CommandFailed<WriteRefusal> {
    catalog::refused(CatalogRefusal::ImportConflict(reason.into()))
}

fn changed() -> CommandFailed<WriteRefusal> {
    refused("recipe page changed")
}

/// What a page's rows and copies are now.
fn observed_now(c: &Connection, page: &Page) -> Result<Observed, CommandFailed<WriteRefusal>> {
    verify_window(c, &page.checkpoint, &page.rows).map_err(|_| changed())?;
    observe(
        c,
        Plan::of(page),
        &page.rows,
        &page.checkpoint,
        &mut Before::default(),
    )
    .map_err(|_| changed())
}

/// The same for a page confirmed by itself, which is refused when they are
/// not the ones reviewed, or when one cannot be written.
fn as_reviewed(c: &Connection, page: &Page) -> Result<Observed, CommandFailed<WriteRefusal>> {
    let observed = observed_now(c, page)?;
    if observed.stamp != page.stamp {
        return Err(changed());
    }
    let mut copies = observed.items.iter().flatten();
    if observed
        .outcomes
        .iter()
        .any(|outcome| matches!(outcome, Outcome::Refused { .. }))
        || copies.any(|item| matches!(item, ItemOutcome::Refused(_)))
    {
        return Err(refused("recipe page has refused rows"));
    }
    Ok(observed)
}

/// What happens to a page whose turn came.
enum Turn {
    /// It is written: what its rows are now, and the ones that changed since
    /// the person confirmed them.
    Write(Observed, Vec<ChangedRow>),
    /// Nothing is written: a row stops the confirmed import, or nobody is
    /// writing it any more. The confirmation says which.
    Stopped,
}

/// Judges a page when its turn comes.
fn turn(tx: &WriteTx<'_>, page: &Page) -> Result<Turn, CommandFailed<WriteRefusal>> {
    let c = tx.connection();
    let Some(confirmed) = &page.confirmed else {
        return Ok(Turn::Write(as_reviewed(c, page)?, Vec::new()));
    };
    if !recipe_confirm::writing(c, confirmed.confirmation, tx.actor())? {
        return Ok(Turn::Stopped);
    }
    let now = observed_now(c, page)?;
    match judge(&page.rows, &confirmed.said, &now.outcomes, &now.items) {
        Ok(changed) => Ok(Turn::Write(now, changed)),
        Err(at) => {
            recipe_confirm::stopped(c, confirmed.confirmation, at)?;
            Ok(Turn::Stopped)
        }
    }
}

/// Writes one reviewed page: new records, row identities, Items and the
/// cursor.
pub(crate) fn write(
    tx: &WriteTx<'_>,
    page: &Page,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let c = tx.connection();
    let allowed = match tx.actor() {
        Some(actor) => crate::elzevir::mixed_permissions(c, actor)?,
        None => false,
    };
    // A page whose rows the recipe leaves out moves the cursor alone.
    if !allowed {
        return Err(CommandFailed::Rejected(WriteRefusal::AuthorityImport));
    }
    let Turn::Write(observed, changed) = turn(tx, page)? else {
        return Ok(WriteOutput::RecipeStopped);
    };
    let Observed {
        outcomes,
        items: decided,
        ..
    } = observed;
    let activity = lineage::open(c, tx.actor(), page)?;
    let source = ImportSource::new(ImportWay::Recipe, None, Some(&page.origin));
    let pages = Some(&page.checkpoint);
    let batch = import_register::open_pages(tx, &source, pages, page.rows.len())?;
    let (mut created, mut bound) = (0, 0);
    let mut instances = Vec::with_capacity(page.rows.len());
    // The records created so far, by the row a later one names.
    let mut by_row = BTreeMap::new();
    for (row, outcome) in page.rows.iter().zip(outcomes) {
        let instance = match (outcome, page.choice.on_match) {
            (Outcome::Imported { instance } | Outcome::Differs { instance, .. }, _) => {
                instances.push(Some(instance));
                continue;
            }
            (Outcome::Refused { .. }, _) => {
                instances.push(None);
                continue;
            }
            (Outcome::Matched { instance }, OnMatch::Keep) => {
                let block = record_bin::entity(EntityKind::Instance, instance);
                import_register::bound(tx, batch, InstanceId(instance), block)?;
                instance
            }
            (Outcome::Repeats { row: earlier }, _) => {
                let instance = *by_row
                    .get(&earlier)
                    .ok_or_else(|| refused("missing earlier row"))?;
                let block = record_bin::entity(EntityKind::Instance, instance);
                import_register::bound(tx, batch, InstanceId(instance), block)?;
                instance
            }
            (Outcome::New | Outcome::Matched { .. }, _) => {
                created += 1;
                let instance = create(tx, page, row, batch)?;
                by_row.insert(row.row, instance);
                instance
            }
        };
        c.execute(
            "INSERT INTO import_identities(origin,entity,system,external_id,instance_id)
             VALUES (?1,'instance',?2,?3,?4)",
            params![page.origin, SYSTEM, row.external_id, instance],
        )
        .map_err(crate::StoreError::from)?;
        lineage::keep(c, &page.origin, row, instance, activity)?;
        instances.push(Some(instance));
        bound += 1;
    }
    let items = items::write(
        tx,
        &page.origin,
        &page.rows,
        &decided,
        &items::Written {
            instances: &instances,
            activity,
            batch,
        },
    )?;
    lineage::close(c, activity, page)?;
    import_register::close_pages(tx, batch, pages, page.rows.len())?;
    advance(c, &page.checkpoint)?;
    if let Some(confirmed) = &page.confirmed {
        let page = page.checkpoint.page;
        recipe_confirm::wrote(c, confirmed.confirmation, page, &changed)?;
    }
    Ok(WriteOutput::RecipeImported {
        created,
        bound,
        items_created: items.created,
        items_bound: items.bound,
    })
}

fn create(
    tx: &WriteTx<'_>,
    page: &Page,
    row: &ProjectedRow,
    batch: BatchId,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    let mut record = row.record.clone();
    record.instance.origin = Some(page.origin.clone());
    record.instance.import = Some(batch);
    record
        .instance
        .description
        .statements
        .push(page.lineage.admin_metadata(&page.origin, &row.external_id));
    let output = catalog::apply(tx, &CatalogCommand::AddRecord(Box::new(record)))?;
    match output {
        WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => Ok(instance.0),
        _ => Err(refused("missing catalog receipt")),
    }
}

fn advance(c: &Connection, checkpoint: &Checkpoint) -> Result<(), CommandFailed<WriteRefusal>> {
    let end = i64::try_from(checkpoint.page.end).map_err(|_| refused("invalid recipe cursor"))?;
    c.execute(
        "INSERT INTO import_catalog_cursors (batch, selection, committed) VALUES (?1,?2,?3)
         ON CONFLICT(batch) DO UPDATE SET committed=excluded.committed",
        params![checkpoint.batch, checkpoint.selection, end],
    )
    .map_err(crate::StoreError::from)?;
    Ok(())
}
