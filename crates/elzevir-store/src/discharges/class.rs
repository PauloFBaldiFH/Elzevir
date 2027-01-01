// SPDX-License-Identifier: GPL-3.0-or-later
//! The statements of a class (docs/specs/circulation/discharge.md, items 24 to 24d): a batch
//! of the register, whose statements name it and whose patrons left out have a row each.

use std::collections::BTreeSet;

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::discharge_classes::{
    ClassObstacle, ClassPage, ClassPatron, ClassPreview, ClassRow, ClassSlice, ClassStatement,
    DischargeClassCommand, SLICE,
};
use elzevir_app::discharges::{DischargeId, DischargeRefusal, IssueDischarge, ReverseDischarge};
use elzevir_app::patron_batches::{BATCH_PAGE, BatchId};
use elzevir_app::staff::StaffId;
use elzevir_domain::discharge::DischargeKind;
use elzevir_domain::patron::PatronId;
use jiff::{Timestamp, Zoned};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Applied, DischargeCommand, refused, storage};
use crate::writer::WriteTx;
use crate::{CommandFailed, StoreError};

type Failed = CommandFailed<WriteRefusal>;

/// What tells a class from the other batches of patrons: its change names the kind.
const OF_CLASSES: &str = "domain = 'patrons' AND change ->> '$.discharge' IS NOT NULL";

/// A row of `patron_batch_rows` of somebody left as they were, as `patron_batches` marks it.
const LEFT: i64 = 2;

/// Applies one command of a class inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &DischargeClassCommand) -> Applied {
    let slice = match command {
        DischargeClassCommand::Open {
            kind, asked, at, ..
        } => open(tx, *kind, *asked, at)?,
        DischargeClassCommand::Issue {
            class,
            patrons,
            last,
            desk,
            at,
        } => {
            if patrons.is_empty() || patrons.len() > SLICE {
                return Err(refused(DischargeRefusal::ClassSize));
            }
            let kind = going_on(tx.connection(), *class)?;
            let mut changed = Vec::with_capacity(patrons.len());
            for patron in patrons {
                let issue = IssueDischarge {
                    patron: *patron,
                    desk: *desk,
                    at: at.clone(),
                };
                if one(tx, *class, kind, &issue)? {
                    changed.push(*patron);
                }
            }
            ended(tx.connection(), *class, changed.len(), last.then_some(at)).map_err(storage)?;
            ClassSlice {
                class: *class,
                changed,
                finished: *last,
            }
        }
        DischargeClassCommand::Reverse {
            class,
            reason,
            desk,
            at,
        } => {
            let model = ReverseDischarge {
                patron: PatronId(0),
                discharge: DischargeId(0),
                reason: reason.clone(),
                desk: *desk,
                at: at.clone(),
            };
            reverse(tx, *class, &model)?
        }
    };
    Ok(WriteOutput::Circulation(CirculationOutput::DischargeClass(
        slice,
    )))
}

/// The row of a new class in the register.
fn open(
    tx: &WriteTx<'_>,
    kind: DischargeKind,
    asked: u32,
    at: &Zoned,
) -> Result<ClassSlice, Failed> {
    if !tx.circulation_policy()?.use_discharge().value {
        return Err(refused(DischargeRefusal::NotOffered));
    }
    if asked == 0 {
        return Err(refused(DischargeRefusal::ClassSize));
    }
    let connection = tx.connection();
    connection
        .execute(
            "INSERT INTO operation_batches (domain, change, author_id, started_at, asked)
             VALUES ('patrons', json_object('discharge', ?1), ?2, ?3, ?4)",
            params![kind.as_str(), tx.actor(), at.timestamp().as_second(), asked],
        )
        .map_err(storage)?;
    Ok(ClassSlice {
        class: BatchId(connection.last_insert_rowid()),
        changed: Vec::new(),
        finished: false,
    })
}

/// The kind of a class that has not ended nor been reversed.
fn going_on(connection: &Connection, class: BatchId) -> Result<DischargeKind, Failed> {
    let found = connection
        .query_row(
            &format!(
                "SELECT finished_at IS NULL AND undone_at IS NULL, change ->> '$.discharge'
                 FROM operation_batches WHERE id = ?1 AND {OF_CLASSES}"
            ),
            [class.0],
            |row| Ok((row.get(0)?, kind(row, 1)?)),
        )
        .optional()
        .map_err(storage)?;
    match found {
        None => Err(refused(DischargeRefusal::UnknownClass)),
        Some((false, _)) => Err(refused(DischargeRefusal::ClassEnded)),
        Some((true, kind)) => Ok(kind),
    }
}

/// Issues the statement of one patron, or keeps why they cannot have it. Somebody who left
/// the records meanwhile has nothing kept.
fn one(
    tx: &WriteTx<'_>,
    class: BatchId,
    kind: DischargeKind,
    issue: &IssueDischarge,
) -> Result<bool, Failed> {
    let obstacle = match super::may_issue(tx, issue.patron) {
        Ok(()) => {
            let command = match kind {
                DischargeKind::OnDate => DischargeCommand::IssueOnDate(issue.clone()),
                DischargeKind::Closing => DischargeCommand::Close(issue.clone()),
            };
            let id = super::apply_one(tx, &command)?;
            tx.connection()
                .execute(
                    "UPDATE patron_discharges SET batch_id = ?2 WHERE id = ?1",
                    params![id.0, class.0],
                )
                .map_err(storage)?;
            return Ok(true);
        }
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Discharge(
            DischargeRefusal::UnknownPatron,
        )))) => return Ok(false),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Discharge(
            refusal,
        )))) => ClassObstacle::try_from(refusal).map_err(refused)?,
        Err(other) => return Err(other),
    };
    let reason = serde_json::to_string(&obstacle)
        .map_err(|error| StoreError::Serialize(error.to_string()))?;
    // Nothing was before: the row says why the patron stayed as they were.
    tx.connection()
        .execute(
            "INSERT OR IGNORE INTO patron_batch_rows (batch_id, patron_id, before, after, state)
             VALUES (?1, ?2, 'null', ?3, ?4)",
            params![class.0, issue.patron.0, reason, LEFT],
        )
        .map_err(storage)?;
    Ok(false)
}

fn ended(
    connection: &Connection,
    class: BatchId,
    changed: usize,
    finished: Option<&Zoned>,
) -> rusqlite::Result<()> {
    connection
        .execute(
            "UPDATE operation_batches SET changed = changed + ?2, finished_at = ?3 WHERE id = ?1",
            params![
                class.0,
                i64::try_from(changed).unwrap_or(i64::MAX),
                finished.map(|at| at.timestamp().as_second())
            ],
        )
        .map(drop)
}

/// Reverses the next statements of the class that stand; when none is left, the class is
/// reversed (item 24d). `model` has the reason, the desk and the moment.
fn reverse(
    tx: &WriteTx<'_>,
    class: BatchId,
    model: &ReverseDischarge,
) -> Result<ClassSlice, Failed> {
    model.checked_reason().map_err(refused)?;
    let connection = tx.connection();
    let undone: Option<bool> = connection
        .query_row(
            &format!(
                "SELECT undone_at IS NOT NULL FROM operation_batches
                 WHERE id = ?1 AND {OF_CLASSES}"
            ),
            [class.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match undone {
        None => return Err(refused(DischargeRefusal::UnknownClass)),
        Some(true) => return Err(refused(DischargeRefusal::ClassReversed)),
        Some(false) => {}
    }
    let standing = |limit: usize| -> rusqlite::Result<Vec<(DischargeId, PatronId)>> {
        connection
            .prepare_cached(
                "SELECT id, patron_id FROM patron_discharges
                 WHERE batch_id = ?1 AND reversed_at IS NULL ORDER BY id LIMIT ?2",
            )?
            .query_map(
                params![class.0, i64::try_from(limit).unwrap_or(i64::MAX)],
                |row| Ok((DischargeId(row.get(0)?), PatronId(row.get(1)?))),
            )?
            .collect()
    };
    let mut changed = Vec::new();
    for (discharge, patron) in standing(SLICE).map_err(storage)? {
        let asked = ReverseDischarge {
            patron,
            discharge,
            ..model.clone()
        };
        super::reverse_one(tx, &asked)?;
        changed.push(patron);
    }
    let finished = standing(1).map_err(storage)?.is_empty();
    if finished {
        connection
            .execute(
                "UPDATE operation_batches SET undone_at = ?2, undone_by = ?3 WHERE id = ?1",
                params![class.0, model.at.timestamp().as_second(), tx.actor()],
            )
            .map_err(storage)?;
    }
    Ok(ClassSlice {
        class,
        changed,
        finished,
    })
}

fn kind(row: &Row<'_>, column: usize) -> rusqlite::Result<DischargeKind> {
    let name: String = row.get(column)?;
    DischargeKind::from_name(&name).ok_or_else(|| super::unknown(column, &name))
}

/// The patron in three columns from `column`: the first name, the surname and the card.
fn patron(row: &Row<'_>, id: usize, column: usize) -> rusqlite::Result<ClassPatron> {
    let first: Option<String> = row.get(column)?;
    let surname: String = row.get(column + 1)?;
    Ok(ClassPatron {
        patron: PatronId(row.get(id)?),
        name: super::requests::full(first.as_deref(), &surname),
        cardnumber: row.get(column + 2)?,
    })
}

/// What a class would do with the patrons of `cards` (item 24a).
pub(super) fn preview(
    connection: &Connection,
    actor: StaffId,
    cards: &[String],
) -> Result<ClassPreview, StoreError> {
    let mut shown = ClassPreview::default();
    let mut patrons = BTreeSet::new();
    let found = crate::card_batch_reads::read_by_card(connection, cards)?;
    let found = crate::patron_sight::only_seen(connection, actor, found)?;
    for (card, id) in cards.iter().zip(found) {
        match id {
            Some(id) => {
                patrons.insert(id);
            }
            None => shown.not_found.push(card.clone()),
        }
    }
    let mut one = connection.prepare_cached(
        "SELECT p.id, coalesce(p.preferred_name, p.first_name), p.surname, p.cardnumber,
                (SELECT count(*) FROM holds h WHERE h.patron_id = p.id)
         FROM patrons p WHERE p.id = ?1",
    )?;
    for id in patrons {
        let (patron, holds): (ClassPatron, i64) =
            one.query_row([id.0], |row| Ok((patron(row, 0, 1)?, row.get(4)?)))?;
        match super::stops(connection, id)?.map(ClassObstacle::try_from) {
            None => {
                shown.can.push(patron);
                shown.holds += usize::try_from(holds).unwrap_or(0);
            }
            Some(Ok(obstacle)) => shown.cannot.push((patron, obstacle)),
            // Gone since the card was read, which one snapshot does not allow.
            Some(Err(_)) => {}
        }
    }
    shown.can.sort_by_cached_key(by_name);
    shown
        .cannot
        .sort_by_cached_key(|(patron, _)| by_name(patron));
    Ok(shown)
}

fn by_name(patron: &ClassPatron) -> (String, PatronId) {
    (elzevir_domain::names::plain(&patron.name), patron.patron)
}

fn class_row(row: &Row<'_>) -> rusqlite::Result<ClassRow> {
    let moment = |column: usize| {
        Timestamp::from_second(row.get(column)?).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(column, Type::Integer, Box::new(error))
        })
    };
    let count = |column: usize| -> rusqlite::Result<u64> {
        let value: i64 = row.get(column)?;
        // The table keeps them from being negative.
        Ok(u64::try_from(value).unwrap_or(0))
    };
    let reversed: Option<i64> = row.get(7)?;
    Ok(ClassRow {
        id: BatchId(row.get(0)?),
        kind: kind(row, 1)?,
        author: row.get(2)?,
        started_at: moment(3)?,
        finished: row.get(4)?,
        asked: count(5)?,
        issued: count(6)?,
        reversed: match reversed {
            None => None,
            Some(_) => Some((moment(7)?, row.get(8)?)),
        },
    })
}

/// The classes, with the logins they name; the callers add a condition and the order.
fn rows_of_classes() -> String {
    format!(
        "SELECT b.id, b.change ->> '$.discharge', a.login, b.started_at,
                b.finished_at IS NOT NULL, b.asked, b.changed, b.undone_at, u.login
         FROM (SELECT * FROM operation_batches WHERE {OF_CLASSES}) b
         LEFT JOIN staff_accounts a ON a.id = b.author_id
         LEFT JOIN staff_accounts u ON u.id = b.undone_by"
    )
}

fn limits(page: usize) -> [i64; 2] {
    let skipped = page.saturating_sub(1).saturating_mul(BATCH_PAGE);
    [BATCH_PAGE, skipped].map(|size| i64::try_from(size).unwrap_or(i64::MAX))
}

/// A page of the classes, the newest first, and how many there are.
pub(super) fn classes(
    connection: &Connection,
    page: usize,
) -> rusqlite::Result<(Vec<ClassRow>, usize)> {
    let rows = connection
        .prepare_cached(&format!(
            "{} ORDER BY b.id DESC LIMIT ?1 OFFSET ?2",
            rows_of_classes()
        ))?
        .query_map(limits(page), class_row)?
        .collect::<rusqlite::Result<_>>()?;
    let total: i64 = connection.query_row(
        &format!("SELECT count(*) FROM operation_batches WHERE {OF_CLASSES}"),
        [],
        |row| row.get(0),
    )?;
    Ok((rows, usize::try_from(total).unwrap_or(0)))
}

/// One class, with a page of its statements and everybody left out.
pub(super) fn class(
    connection: &Connection,
    id: BatchId,
    page: usize,
) -> rusqlite::Result<Option<ClassPage>> {
    let class = connection
        .query_row(
            &format!("{} WHERE b.id = ?1", rows_of_classes()),
            [id.0],
            class_row,
        )
        .optional()?;
    let Some(class) = class else {
        return Ok(None);
    };
    let (total, standing): (i64, i64) = connection.query_row(
        "SELECT count(*), coalesce(sum(reversed_at IS NULL), 0)
         FROM patron_discharges WHERE batch_id = ?1",
        [id.0],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let [limit, offset] = limits(page);
    let statements = connection
        .prepare_cached(
            "SELECT p.id, coalesce(p.preferred_name, p.first_name) AS first, p.surname,
                    p.cardnumber, d.id, d.reversed_at IS NOT NULL
             FROM patron_discharges d JOIN patrons p ON p.id = d.patron_id
             WHERE d.batch_id = ?1
             ORDER BY (coalesce(first || ' ', '') || p.surname) COLLATE NAMES, d.id
             LIMIT ?2 OFFSET ?3",
        )?
        .query_map([id.0, limit, offset], |row| {
            Ok(ClassStatement {
                patron: patron(row, 0, 1)?,
                discharge: DischargeId(row.get(4)?),
                reversed: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut left_out: Vec<(ClassPatron, ClassObstacle)> = connection
        .prepare_cached(
            "SELECT p.id, coalesce(p.preferred_name, p.first_name), p.surname, p.cardnumber,
                    r.after
             FROM patron_batch_rows r JOIN patrons p ON p.id = r.patron_id
             WHERE r.batch_id = ?1",
        )?
        .query_map([id.0], |row| {
            let reason: String = row.get(4)?;
            let reason = serde_json::from_str(&reason).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(4, Type::Text, Box::new(error))
            })?;
            Ok((patron(row, 0, 1)?, reason))
        })?
        .collect::<rusqlite::Result<_>>()?;
    left_out.sort_by_cached_key(|(patron, _)| by_name(patron));
    let size = |value: i64| usize::try_from(value).unwrap_or(0);
    Ok(Some(ClassPage {
        class,
        statements,
        total: size(total),
        standing: size(standing),
        left_out,
    }))
}
