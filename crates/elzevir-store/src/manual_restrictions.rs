// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.restrict`, `circ.lift_manual_restriction` and `circ.change_restriction_type`: the
//! restrictions the staff place by their own decision, and the register of their types
//! (docs/specs/circulation/suspension.md, items 14 to 21).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::restrictions::{
    LiftManualRestriction, RestrictPatron, RestrictionId, RestrictionRefusal, RestrictionType,
    RestrictionTypeChange, RestrictionTypeId, StaffRestrictionCommand,
};
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError, WriteTx};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

const fn refused(refusal: RestrictionRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Restriction(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies one command on the staff's restrictions.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &StaffRestrictionCommand) -> Applied {
    let connection = tx.connection();
    match command {
        StaffRestrictionCommand::Place(asked) => {
            placed_before(tx, command.kind(), asked)?;
            restrict(connection, asked, tx.actor())
        }
        StaffRestrictionCommand::Lift(asked) => lift(connection, asked),
        StaffRestrictionCommand::ChangeType(change) => change_type(connection, change),
    }
}

/// Refuses a restriction already sent, while the one it placed is there (item 15a). The command
/// of the first sending has the moment the restriction keeps.
fn placed_before(
    tx: &WriteTx<'_>,
    kind: &str,
    asked: &RestrictPatron,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let at = (kind, "$.Circulation.StaffRestriction.Place.send");
    let Some(earlier) = crate::sent_once::earlier(tx, at, asked.send.as_ref()).map_err(storage)?
    else {
        return Ok(());
    };
    let there: bool = tx
        .connection()
        .query_row(
            "SELECT EXISTS (
                 SELECT 1 FROM patron_restrictions r JOIN audit_log l ON l.seq = ?1
                 WHERE r.patron_id = ?2 AND r.kind = 'MANUAL' AND r.created_at =
                       json_extract(l.command, '$.Circulation.StaffRestriction.Place.at'))",
            params![earlier, asked.patron.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if there {
        Err(refused(RestrictionRefusal::AlreadySent))
    } else {
        Ok(())
    }
}

/// Restricts the patron (item 15). Each decision is a restriction of its own: a second one
/// does not extend or replace the first.
///
/// Koha: `Koha::Patron::Debarments::AddDebarment`.
fn restrict(connection: &Connection, asked: &RestrictPatron, actor: Option<i64>) -> Applied {
    let asked = asked.checked().map_err(refused)?;
    let known = connection
        .query_row(
            "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            [asked.patron.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(storage)?;
    if known.is_none() {
        return Err(refused(RestrictionRefusal::UnknownPatron));
    }
    let type_name: Option<String> = match asked.kind {
        None => None,
        Some(kind) => Some(
            connection
                .query_row(
                    "SELECT name FROM restriction_types WHERE id = ?1",
                    [kind.0],
                    |row| row.get(0),
                )
                .optional()
                .map_err(storage)?
                .ok_or(refused(RestrictionRefusal::UnknownType))?,
        ),
    };
    connection
        .execute(
            "INSERT INTO patron_restrictions
                 (patron_id, kind, expires, created_at, type_name, reason, patron_text, staff_id)
             VALUES (?1, 'MANUAL', ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                asked.patron.0,
                asked.until.map(|day| day.to_string()),
                asked.at.to_string(),
                type_name,
                asked.reason,
                asked.patron_text,
                actor,
            ],
        )
        .map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::Restricted(
        RestrictionId(connection.last_insert_rowid()),
    )))
}

/// Lifts one restriction the staff placed (item 18).
///
/// Koha: `Koha::Patron::Debarments::DelDebarment`.
fn lift(connection: &Connection, asked: &LiftManualRestriction) -> Applied {
    let asked = asked.checked().map_err(refused)?;
    if crate::discharges::placed(connection, asked.restriction).map_err(storage)? {
        return Err(refused(RestrictionRefusal::OfClosing));
    }
    let lifted = connection
        .execute(
            "DELETE FROM patron_restrictions
             WHERE id = ?1 AND patron_id = ?2 AND kind = 'MANUAL'",
            params![asked.restriction.0, asked.patron.0],
        )
        .map_err(storage)?;
    if lifted == 0 {
        return Err(refused(RestrictionRefusal::UnknownRestriction));
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::RestrictionLifted,
    ))
}

/// Adds, renames or removes a type (item 14).
fn change_type(connection: &Connection, change: &RestrictionTypeChange) -> Applied {
    let change = change.clone().checked().map_err(refused)?;
    let taken = |name: &str, but: Option<i64>| -> Result<(), CommandFailed<WriteRefusal>> {
        connection
            .query_row(
                "SELECT 1 FROM restriction_types WHERE name = ?1 AND id IS NOT ?2",
                params![name, but],
                |_| Ok(()),
            )
            .optional()
            .map_err(storage)?
            .map_or(Ok(()), |()| Err(refused(RestrictionRefusal::TypeTaken)))
    };
    let changed = match &change {
        RestrictionTypeChange::Add { name } => {
            taken(name, None)?;
            connection.execute("INSERT INTO restriction_types (name) VALUES (?1)", [name])
        }
        RestrictionTypeChange::Rename { id, name } => {
            taken(name, Some(id.0))?;
            connection.execute(
                "UPDATE restriction_types SET name = ?2 WHERE id = ?1",
                params![id.0, name],
            )
        }
        RestrictionTypeChange::Remove { id } => {
            connection.execute("DELETE FROM restriction_types WHERE id = ?1", [id.0])
        }
    }
    .map_err(storage)?;
    if changed == 0 {
        return Err(refused(RestrictionRefusal::UnknownType));
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::RestrictionTypeChanged,
    ))
}

/// Every type, by name.
pub(crate) fn types(connection: &Connection) -> rusqlite::Result<Vec<RestrictionType>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, name FROM restriction_types ORDER BY name COLLATE NOCASE, id",
    )?;
    statement
        .query_map([], |row| {
            Ok(RestrictionType {
                id: RestrictionTypeId(row.get(0)?),
                name: row.get(1)?,
            })
        })?
        .collect()
}

/// The restrictions of a merged record go to the one kept, and so do their entries in the
/// History: the merged record is deleted, and an entry only it had would be out of reach,
/// also of the anonymization (item 19). The same goes for the statements that the patron owes
/// nothing (docs/specs/circulation/discharge.md, item 26).
pub(crate) fn merge_history(
    connection: &Connection,
    keeper: PatronId,
    merged: PatronId,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
         SELECT e.entity_kind, ?1, e.audit_seq
         FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
         WHERE e.entity_kind = ?3 AND e.entity_id = ?2
           AND l.kind IN ('circ.restrict', 'circ.lift_manual_restriction',
                          'circ.issue_discharge', 'circ.close_with_discharge',
                          'circ.reverse_discharge', 'circ.ask_discharge',
                          'circ.withdraw_discharge_request',
                          'circ.decline_discharge_request',
                          'circ.issue_discharge_class', 'circ.reverse_discharge_class')",
        params![keeper.0, merged.0, AuditEntity::Patron.number()],
    )?;
    Ok(())
}

/// Anonymizing the patron takes what the staff wrote about them out of the audit log. These
/// commands name the patron by id and carry no card number, so the search by the patron's
/// numbers does not reach them (docs/specs/circulation/lgpd.md, item 5).
pub(crate) fn scrub_history(connection: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE audit_log SET command = CASE kind
             WHEN 'circ.restrict' THEN json_remove(
                 json_set(command, '$.Circulation.StaffRestriction.Place.reason', ''),
                 '$.Circulation.StaffRestriction.Place.patron_text')
             ELSE json_set(command, '$.Circulation.StaffRestriction.Lift.reason', '')
             END
         WHERE kind IN ('circ.restrict', 'circ.lift_manual_restriction')
           AND seq IN (SELECT audit_seq FROM audit_entities
                       WHERE entity_kind = ?2 AND entity_id = ?1)",
        params![patron.0, AuditEntity::Patron.number()],
    )?;
    Ok(())
}
