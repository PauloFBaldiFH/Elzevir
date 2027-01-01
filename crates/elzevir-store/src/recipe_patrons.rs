// SPDX-License-Identifier: GPL-3.0-or-later
//! Review and write one page of a recipe's patron member (ADR 0020; spec
//! `import-recipe.md`, "Writing patrons", points 6 to 10). The preview reads,
//! for each row, the patron its origin, agency and external id are bound to,
//! or the checks a new patron would meet; the writer reads the same again
//! and refuses the page when the stamp no longer holds.
use crate::{CommandFailed, ReadPool, StoreError, WriteTx, patron_fields, patrons};
use elzevir_app::{
    commands::{WriteOutput, WriteRefusal},
    import::{
        independent::fingerprint,
        joint_catalog::Checkpoint,
        recipe::{
            patron_rows::{PatronReason, ProjectedPatron},
            patron_write::{
                CURSOR_SUFFIX, PAGE_ROWS, PatronOutcome, PatronPage, PatronPageReview, projection,
            },
        },
    },
    patrons::PatronOutput,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{collections::BTreeSet, num::NonZeroUsize, path::Path};

const UNAVAILABLE: &str = "recipe patron observation unavailable";

/// Whether `actor` may write the patron member: on a set captured for
/// patrons, the patrons permission and the staff interface; on a mixed set,
/// the source inventory permission (point 10).
fn allowed(c: &Connection, actor: i64, mixed: bool) -> Result<bool, StoreError> {
    if mixed {
        return crate::elzevir::mixed_permissions(c, actor);
    }
    let disabled: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM disabled_staff WHERE staff_id = ?1)",
        [actor],
        |row| row.get(0),
    )?;
    let held: i64 = c.query_row(
        "SELECT count(*) FROM staff_permissions WHERE staff_id=?1
         AND permission IN ('edit_patrons','staff_interface')",
        [actor],
        |row| row.get(0),
    )?;
    Ok(!disabled && held == 2)
}

/// One row's outcome and its digest.
fn outcome(
    c: &Connection,
    (origin, agency): (&str, &str),
    row: &ProjectedPatron,
    taken: &mut (BTreeSet<String>, BTreeSet<String>),
) -> Result<(PatronOutcome, String), String> {
    let digest = projection(row).map_err(|_| UNAVAILABLE)?;
    let bound: Option<String> = c
        .query_row(
            "SELECT k.projection FROM patron_origins k JOIN patrons p ON p.id=k.patron_id
             WHERE k.origin=?1 AND k.agency=?2 AND k.external_id=?3 AND p.anonymized_at IS NULL",
            params![origin, agency, row.external_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?;
    let outcome = match bound {
        Some(stored) if stored == digest => PatronOutcome::Matched,
        Some(_) => PatronOutcome::Differs,
        None => match new_patron(c, row)? {
            Some(reason) => PatronOutcome::Refused(reason),
            // The rehearsal refuses a set whose rows share a card number or
            // CPF; checking again here keeps one page from writing both.
            None if !taken.0.insert(row.fields.cardnumber.clone()) => {
                PatronOutcome::Refused(PatronReason::DuplicateCardnumber)
            }
            None if row
                .fields
                .cpf
                .as_ref()
                .is_some_and(|cpf| !taken.1.insert(cpf.digits().to_owned())) =>
            {
                PatronOutcome::Refused(PatronReason::DuplicateCpf)
            }
            None => PatronOutcome::New,
        },
    };
    Ok((outcome, digest))
}

/// Why the registration writer would refuse `row` as a new patron.
fn new_patron(c: &Connection, row: &ProjectedPatron) -> Result<Option<PatronReason>, String> {
    let checked = patrons::ready(c, &row.fields, 0)
        .and_then(|_| patron_fields::check_required(c, &row.fields, None));
    match checked {
        Ok(()) => Ok(None),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => {
            PatronReason::of_refusal(&refusal)
                .map(Some)
                .ok_or_else(|| UNAVAILABLE.to_owned())
        }
        Err(_) => Err(UNAVAILABLE.into()),
    }
}

/// Every row's outcome and the stamp over what was read.
fn observe(
    c: &Connection,
    (origin, agency): (&str, &str),
    rows: &[ProjectedPatron],
    (blank, checkpoint): (u64, &Checkpoint),
) -> Result<(Vec<PatronOutcome>, String), String> {
    let window = checkpoint.page;
    let span = window.end.checked_sub(window.committed);
    let described = u64::try_from(rows.len())
        .ok()
        .and_then(|n| n.checked_add(blank));
    if span.is_none_or(|span| span > PAGE_ROWS)
        || span.and_then(|span| u64::try_from(span).ok()) != described
        || origin.trim().is_empty()
        || agency.trim().is_empty()
    {
        return Err("invalid recipe patron page".into());
    }
    crate::joint_catalog::verify_window(c, Some(checkpoint), window.end - window.committed)?;
    let mut identities = BTreeSet::new();
    let mut taken = (BTreeSet::new(), BTreeSet::new());
    let mut outcomes = Vec::with_capacity(rows.len());
    let mut digests = Vec::with_capacity(rows.len());
    for row in rows {
        if !identities.insert(&row.external_id) {
            return Err("duplicate recipe row identity".into());
        }
        let (outcome, digest) = outcome(c, (origin, agency), row, &mut taken)?;
        outcomes.push(outcome);
        digests.push((row.row, digest));
    }
    let stamp = fingerprint(&(
        "recipe-patrons-v1",
        (origin, agency, blank),
        digests,
        &outcomes,
        checkpoint,
    ))
    .map_err(|_| UNAVAILABLE)?;
    Ok((outcomes, stamp))
}

/// Whether `actor` may rehearse, review and write a recipe's patron member
/// (point 10): on a set captured for patrons when `mixed` is false.
/// # Errors
/// When the store cannot be read.
pub fn recipe_patron_access(path: &Path, actor: i64, mixed: bool) -> Result<bool, String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| UNAVAILABLE)?
        .read(|c| allowed(c, actor, mixed).map_err(|_| UNAVAILABLE.to_owned()))
}

/// The data rows of the patron member already written for set `batch` and,
/// on a mixed set, those of its catalog subject, whose pages come first
/// (point 9).
/// # Errors
/// Refuses an actor without the permissions of point 10 and a patron cursor
/// kept for another recipe.
pub fn recipe_patron_cursor(
    path: &Path,
    actor: i64,
    mixed: bool,
    (batch, selection): (&str, &str),
) -> Result<(usize, Option<usize>), String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| UNAVAILABLE)?
        .read(|c| {
            if !allowed(c, actor, mixed).map_err(|_| UNAVAILABLE)? {
                return Err("inaccessible batch".into());
            }
            let patrons =
                crate::joint_catalog::cursor(c, &format!("{batch}{CURSOR_SUFFIX}"), selection)?;
            if !mixed {
                return Ok((patrons, None));
            }
            let catalog: Option<i64> = c
                .query_row(
                    "SELECT committed FROM import_catalog_cursors WHERE batch=?1",
                    [batch],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|_| UNAVAILABLE)?;
            let catalog = usize::try_from(catalog.unwrap_or(0)).map_err(|_| UNAVAILABLE)?;
            Ok((patrons, Some(catalog)))
        })
}

/// Reviews one page of the patron member in a single read snapshot.
/// # Errors
/// Refuses an actor without the permissions of point 10, a stale cursor, a
/// page of more than 1,024 rows and a repeated identity in the page.
pub fn review_recipe_patron_page(
    path: &Path,
    actor: i64,
    (origin, agency, mixed): (&str, &str, bool),
    rows: Vec<ProjectedPatron>,
    (blank, checkpoint): (u64, Checkpoint),
) -> Result<(PatronPageReview, PatronPage), String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| UNAVAILABLE)?
        .read(|c| {
            let tx = c.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
            if !allowed(&tx, actor, mixed).map_err(|_| UNAVAILABLE)? {
                return Err("inaccessible batch".into());
            }
            let (outcomes, stamp) = observe(&tx, (origin, agency), &rows, (blank, &checkpoint))?;
            let mut review = PatronPageReview::new(checkpoint.page, blank);
            for (row, outcome) in rows.iter().zip(outcomes) {
                review.add(row.row, outcome);
            }
            Ok((
                review,
                PatronPage {
                    origin: origin.to_owned(),
                    agency: agency.to_owned(),
                    mixed,
                    rows,
                    blank,
                    checkpoint,
                    stamp,
                },
            ))
        })
}

fn changed() -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::PatronImport)
}

/// Writes one reviewed page: the new patrons, their origins and the cursor.
/// Matched, differing and refused rows are left as they are.
pub(crate) fn write(
    tx: &WriteTx<'_>,
    page: &PatronPage,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let c = tx.connection();
    let permitted = match tx.actor() {
        Some(actor) => allowed(c, actor, page.mixed)?,
        None => false,
    };
    if !permitted {
        return Err(changed());
    }
    let (outcomes, stamp) = observe(
        c,
        (&page.origin, &page.agency),
        &page.rows,
        (page.blank, &page.checkpoint),
    )
    .map_err(|_| changed())?;
    if stamp != page.stamp {
        return Err(changed());
    }
    let mut created = 0;
    for (row, outcome) in page.rows.iter().zip(outcomes) {
        if outcome != PatronOutcome::New {
            continue;
        }
        let PatronOutput::Added(id) = patrons::add(c, &row.fields).map_err(|_| changed())? else {
            return Err(changed());
        };
        c.execute(
            "INSERT INTO patron_origins(origin,agency,external_id,patron_id,projection,imported_version)
             SELECT ?1,?2,?3,id,?5,row_version FROM patrons WHERE id=?4",
            params![
                page.origin,
                page.agency,
                row.external_id,
                id.0,
                projection(row).map_err(|_| changed())?
            ],
        )
        .map_err(StoreError::from)?;
        created += 1;
    }
    advance(c, &page.checkpoint)?;
    Ok(WriteOutput::RecipePatronsImported { created })
}

fn advance(c: &Connection, checkpoint: &Checkpoint) -> Result<(), CommandFailed<WriteRefusal>> {
    let end = i64::try_from(checkpoint.page.end).map_err(|_| changed())?;
    c.execute(
        "INSERT INTO import_catalog_cursors (batch, selection, committed) VALUES (?1,?2,?3)
         ON CONFLICT(batch) DO UPDATE SET committed=excluded.committed",
        params![checkpoint.batch, checkpoint.selection, end],
    )
    .map_err(StoreError::from)?;
    Ok(())
}
