// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.issue_discharge`, `circ.close_with_discharge` and `circ.reverse_discharge`: the
//! statement that a patron owes nothing, and what the closing changes on the record
//! (docs/specs/circulation/discharge.md). The requests are in `requests`, and the statements
//! of many patrons at once in `class`.

pub(crate) mod class;
mod requests;

use std::cmp::Reverse;

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::discharge_classes::{ClassPage, ClassPreview, ClassRow};
use elzevir_app::discharges::{
    ConfirmedDischarge, Discharge, DischargeCommand, DischargeId, DischargeRefusal, Discharges,
    IssueDischarge, PatronRequests, Reversal, ReverseDischarge, WaitingDischarges,
};
use elzevir_app::holds::{HoldCancellation, HoldId};
use elzevir_app::koha_migration::KohaDischarge;
use elzevir_app::patron_batches::BatchId;
use elzevir_app::restrictions::RestrictionId;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::Money;
use elzevir_domain::discharge::{
    CODE_BYTES, DischargeCode, DischargeFacts, DischargeKind, discharge_obstacles,
};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::writer::WriteTx;
use crate::{CommandFailed, ElzevirStore, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

const fn refused(refusal: DischargeRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Discharge(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies one command on statements inside the writer's transaction. What was issued may be
/// reversed also while the library does not issue them (item 11).
pub(crate) fn apply(tx: &WriteTx<'_>, command: &DischargeCommand) -> Applied {
    let id = apply_one(tx, command)?;
    Ok(WriteOutput::Circulation(CirculationOutput::Discharge(id)))
}

fn apply_one(
    tx: &WriteTx<'_>,
    command: &DischargeCommand,
) -> Result<DischargeId, CommandFailed<WriteRefusal>> {
    Ok(match command {
        DischargeCommand::IssueOnDate(issue) => {
            may_issue(tx, issue.patron)?;
            write(tx, issue, DischargeKind::OnDate).map_err(storage)?
        }
        DischargeCommand::Close(issue) => close(tx, issue)?,
        DischargeCommand::Reverse(reverse) => reverse_one(tx, reverse)?,
        DischargeCommand::Ask(ask) => requests::ask(tx, ask)?,
        DischargeCommand::Withdraw(withdraw) => requests::withdraw(tx, withdraw)?,
        DischargeCommand::Decline(decline) => requests::decline(tx, decline)?,
    })
}

/// What the statement asks of `patron`, read in the transaction that writes it (item 6).
fn facts(connection: &Connection, patron: PatronId) -> rusqlite::Result<DischargeFacts> {
    let loans: i64 = connection
        .prepare_cached("SELECT count(*) FROM loans WHERE patron_id = ?1")?
        .query_row([patron.0], |row| row.get(0))?;
    Ok(DischargeFacts {
        // A count is never negative.
        loans: usize::try_from(loans).unwrap_or(usize::MAX),
        owed: crate::accounts::owed(connection, patron)?,
    })
}

/// A code nobody can guess, from the engine's own generator, which the system seeds. The
/// number asked for is [`CODE_BYTES`]: another would not read back.
fn new_code(connection: &Connection) -> rusqlite::Result<DischargeCode> {
    connection
        .prepare_cached("SELECT randomblob(10)")?
        .query_row([], |row| row.get::<_, [u8; CODE_BYTES]>(0))
        .map(DischargeCode::from_random)
}

/// The closing of `patron` that nobody reversed: its moment and the account that issued it.
fn closed(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<Option<(Zoned, Option<String>)>> {
    connection
        .prepare_cached(
            "SELECT d.issued_at, s.login
             FROM patron_discharges d LEFT JOIN staff_accounts s ON s.id = d.issued_by
             WHERE d.patron_id = ?1 AND d.kind = 'closing' AND d.issued_at IS NOT NULL
               AND d.reversed_at IS NULL
             ORDER BY d.id DESC LIMIT 1",
        )?
        .query_row([patron.0], |row| {
            Ok((crate::returns::moment(row, 0)?, row.get(1)?))
        })
        .optional()
}

/// Whether a closing in force placed this restriction (item 14).
pub(crate) fn placed(
    connection: &Connection,
    restriction: RestrictionId,
) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM patron_discharges d
                          JOIN patron_restrictions r
                            ON r.id = d.restriction_id AND r.patron_id = d.patron_id
                         WHERE r.id = ?1 AND d.reversed_at IS NULL)",
        [restriction.0],
        |row| row.get(0),
    )
}

/// Refuses what cannot be issued to `patron`, whatever the kind (items 1, 6, 11 and 16).
///
/// Koha: `Koha::Patron::can_be_discharged`
fn may_issue(tx: &WriteTx<'_>, patron: PatronId) -> Result<(), CommandFailed<WriteRefusal>> {
    if !tx.circulation_policy()?.use_discharge().value {
        return Err(refused(DischargeRefusal::NotOffered));
    }
    match stops(tx.connection(), patron).map_err(storage)? {
        Some(refusal) => Err(refused(refusal)),
        None => Ok(()),
    }
}

/// What stops a statement of `patron` while the library issues them; the preview of a class
/// and the writer both ask here.
fn stops(connection: &Connection, patron: PatronId) -> rusqlite::Result<Option<DischargeRefusal>> {
    let known: bool = connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL)",
        )?
        .query_row([patron.0], |row| row.get(0))?;
    if !known {
        return Ok(Some(DischargeRefusal::UnknownPatron));
    }
    if let Some((at, by)) = closed(connection, patron)? {
        return Ok(Some(DischargeRefusal::ClosedAlready { on: at.date(), by }));
    }
    let obstacles = discharge_obstacles(&facts(connection, patron)?);
    Ok((!obstacles.is_empty()).then_some(DischargeRefusal::Obstacles(obstacles)))
}

/// Writes a statement (item 7): it answers the request that waits when it says all that was
/// asked, which a closing always does (item 21a).
fn write(
    tx: &WriteTx<'_>,
    issue: &IssueDischarge,
    kind: DischargeKind,
) -> rusqlite::Result<DischargeId> {
    let connection = tx.connection();
    let code = new_code(connection)?;
    let answered = connection
        .prepare_cached(
            "UPDATE patron_discharges
             SET kind = ?2, issued_at = ?3, issued_by = ?4, branch_id = ?5, code = ?6
             WHERE patron_id = ?1 AND issued_at IS NULL AND closed_at IS NULL
               AND (kind = ?2 OR ?2 = 'closing')
             RETURNING id",
        )?
        .query_row(
            params![
                issue.patron.0,
                kind.as_str(),
                issue.at.to_string(),
                tx.actor(),
                issue.desk.0,
                code.as_str(),
            ],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = answered {
        return Ok(DischargeId(id));
    }
    connection.execute(
        "INSERT INTO patron_discharges (patron_id, kind, issued_at, issued_by, branch_id, code)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            issue.patron.0,
            kind.as_str(),
            issue.at.to_string(),
            tx.actor(),
            issue.desk.0,
            code.as_str(),
        ],
    )?;
    Ok(DischargeId(connection.last_insert_rowid()))
}

/// Closes the record: cancels the holds, restricts the patron, ends the enrolment and writes
/// the statement, all in the writer's transaction (items 12 to 15).
///
/// Koha: `Koha::Patron::Discharge::discharge`
fn close(
    tx: &WriteTx<'_>,
    issue: &IssueDischarge,
) -> Result<DischargeId, CommandFailed<WriteRefusal>> {
    may_issue(tx, issue.patron)?;
    let connection = tx.connection();
    let holds: Vec<i64> = connection
        .prepare_cached("SELECT id FROM holds WHERE patron_id = ?1 ORDER BY id")
        .and_then(|mut holds| {
            holds
                .query_map([issue.patron.0], |row| row.get(0))?
                .collect()
        })
        .map_err(storage)?;
    for hold in holds {
        // With no reason, nobody is sent a notice (item 13).
        crate::holds::cancel_hold(
            connection,
            &HoldCancellation {
                patron: issue.patron,
                hold: HoldId(hold),
                at: issue.at.clone(),
                by_patron: false,
                reason: None,
            },
        )?;
    }
    crate::bookings::cancel_all(connection, issue.patron, &issue.at).map_err(storage)?;
    let id = write(tx, issue, DischargeKind::Closing).map_err(storage)?;
    shut(tx, issue, id).map_err(storage)?;
    Ok(id)
}

/// Restricts the record without an end and ends the enrolment, keeping with the statement
/// what its reversal gives back (items 14 and 15).
fn shut(tx: &WriteTx<'_>, issue: &IssueDischarge, id: DischargeId) -> rusqlite::Result<()> {
    let connection = tx.connection();
    // Stored among the staff's, whose number may be more than one: the statement says which
    // one is the closing's.
    connection.execute(
        "INSERT INTO patron_restrictions (patron_id, kind, expires, created_at, staff_id)
         VALUES (?1, 'MANUAL', NULL, ?2, ?3)",
        params![issue.patron.0, issue.at.to_string(), tx.actor()],
    )?;
    connection.execute(
        "UPDATE patron_discharges SET restriction_id = ?2 WHERE id = ?1",
        params![id.0, connection.last_insert_rowid()],
    )?;
    let expires = enrolment_end(connection, issue.patron)?;
    let today = issue.at.date();
    if expires > today {
        connection.execute(
            "UPDATE patrons SET expires = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![issue.patron.0, today.to_string()],
        )?;
        connection.execute(
            "UPDATE patron_discharges SET enrolment_ended = 1, former_expires = ?2 WHERE id = ?1",
            params![id.0, expires.to_string()],
        )?;
    }
    Ok(())
}

fn enrolment_end(connection: &Connection, patron: PatronId) -> rusqlite::Result<Date> {
    connection
        .prepare_cached("SELECT expires FROM patrons WHERE id = ?1")?
        .query_row([patron.0], |row| crate::baskets::day(row, 0))
}

/// What a reversal reads of the statement.
struct Issued {
    at: Zoned,
    restriction: Option<i64>,
    /// The end the enrolment had, when the closing changed it.
    former_expires: Option<String>,
    reversed: Option<(Zoned, Option<String>)>,
}

fn issued(connection: &Connection, asked: &ReverseDischarge) -> rusqlite::Result<Option<Issued>> {
    connection
        .prepare_cached(
            "SELECT d.issued_at, d.restriction_id,
                    CASE WHEN d.enrolment_ended = 1 THEN d.former_expires END,
                    d.reversed_at, s.login
             FROM patron_discharges d LEFT JOIN staff_accounts s ON s.id = d.reversed_by
             WHERE d.id = ?1 AND d.patron_id = ?2 AND d.issued_at IS NOT NULL",
        )?
        .query_row(params![asked.discharge.0, asked.patron.0], |row| {
            let reversed = row.get::<_, Option<String>>(3)?.is_some();
            Ok(Issued {
                at: crate::returns::moment(row, 0)?,
                restriction: row.get(1)?,
                former_expires: row.get(2)?,
                reversed: reversed
                    .then(|| {
                        Ok::<_, rusqlite::Error>((crate::returns::moment(row, 3)?, row.get(4)?))
                    })
                    .transpose()?,
            })
        })
        .optional()
}

/// Takes a statement back, with what a closing changed; the conditions are not checked, and
/// the cancelled holds do not come back (items 17 to 19).
///
/// Koha: lifting the restriction `DISCHARGE`.
fn reverse_one(
    tx: &WriteTx<'_>,
    asked: &ReverseDischarge,
) -> Result<DischargeId, CommandFailed<WriteRefusal>> {
    let reason = asked.checked_reason().map_err(refused)?;
    let connection = tx.connection();
    let found = issued(connection, asked)
        .map_err(storage)?
        .ok_or_else(|| refused(DischargeRefusal::UnknownDischarge))?;
    if let Some((at, by)) = found.reversed {
        return Err(refused(DischargeRefusal::ReversedAlready {
            on: at.date(),
            by,
        }));
    }
    connection
        .execute(
            "UPDATE patron_discharges
             SET reversed_at = ?2, reversed_by = ?3, reversal_reason = ?4 WHERE id = ?1",
            params![asked.discharge.0, asked.at.to_string(), tx.actor(), reason],
        )
        .map_err(storage)?;
    reopen(connection, asked.patron, &found).map_err(storage)?;
    Ok(asked.discharge)
}

/// Gives back what the closing changed: the restriction goes, and the enrolment ends when it
/// did, unless somebody moved its end since or another closing, come with a merged record,
/// still holds (item 18).
fn reopen(connection: &Connection, patron: PatronId, found: &Issued) -> rusqlite::Result<()> {
    if let Some(restriction) = found.restriction {
        connection.execute(
            "DELETE FROM patron_restrictions WHERE id = ?1 AND patron_id = ?2",
            params![restriction, patron.0],
        )?;
    }
    if let Some(former) = &found.former_expires
        && enrolment_end(connection, patron)? == found.at.date()
        && closed(connection, patron)?.is_none()
    {
        connection.execute(
            "UPDATE patrons SET expires = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![patron.0, former],
        )?;
    }
    Ok(())
}

/// The rows of a patron who comes from Koha, all closings and with no code; `closing` is the
/// restriction of the one still in force (items 25 and 25a).
pub(crate) fn migrate(
    connection: &Connection,
    patron: PatronId,
    rows: &[KohaDischarge],
    closing: Option<i64>,
) -> rusqlite::Result<usize> {
    let mut insert = connection.prepare_cached(
        "INSERT INTO patron_discharges
             (patron_id, kind, requested_at, issued_at, reversed_at, restriction_id)
         VALUES (?1, 'closing', ?2, ?3, ?4, ?5)",
    )?;
    for row in rows {
        let holds = row.issued.is_some() && row.reversed.is_none();
        insert.execute(params![
            patron.0,
            row.asked,
            row.issued,
            row.reversed,
            closing.filter(|_| holds)
        ])?;
    }
    Ok(rows.len())
}

/// Anonymizing the patron takes the reasons of the reversals and of the requests declined out
/// of the audit log, whose commands name the patron by id (docs/specs/circulation/lgpd.md,
/// item 5).
pub(crate) fn scrub_history(connection: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE audit_log
         SET command = json_replace(command, '$.Circulation.Discharge.Reverse.reason', '',
                                    '$.Circulation.Discharge.Decline.reason', '',
                                    '$.Circulation.DischargeClass.Reverse.reason', '')
         WHERE kind IN ('circ.reverse_discharge', 'circ.decline_discharge_request',
                        'circ.reverse_discharge_class')
           AND seq IN (SELECT audit_seq FROM audit_entities
                       WHERE entity_kind = ?2 AND entity_id = ?1)",
        params![patron.0, AuditEntity::Patron.number()],
    )?;
    Ok(())
}

fn unavailable(error: &dyn std::fmt::Display) -> CirculationDeskError {
    CirculationDeskError::Unavailable(error.to_string())
}

fn unknown(column: usize, text: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        Type::Text,
        format!("unknown value {text}").into(),
    )
}

/// One row of [`Discharges::discharges`].
fn discharge(row: &rusqlite::Row<'_>) -> rusqlite::Result<Discharge> {
    let kind: String = row.get(1)?;
    let code: Option<String> = row.get(5)?;
    Ok(Discharge {
        id: DischargeId(row.get(0)?),
        kind: DischargeKind::from_name(&kind).ok_or_else(|| unknown(1, &kind))?,
        issued: crate::returns::moment(row, 2)?,
        by: row.get(3)?,
        branch: row.get(4)?,
        code: code
            .map(|code| DischargeCode::parse(&code).ok_or_else(|| unknown(5, &code)))
            .transpose()?,
        reversed: row
            .get::<_, Option<String>>(6)?
            .map(|_| {
                Ok::<_, rusqlite::Error>(Reversal {
                    at: crate::returns::moment(row, 6)?,
                    by: row.get(7)?,
                    reason: row.get(8)?,
                })
            })
            .transpose()?,
    })
}

impl Discharges for ElzevirStore {
    fn discharges(&self, patron: PatronId) -> Result<Vec<Discharge>, CirculationDeskError> {
        let found: rusqlite::Result<Vec<Discharge>> = self.readers().read(|c| {
            c.prepare_cached(
                "SELECT d.id, d.kind, d.issued_at, s.login, b.name, d.code,
                            d.reversed_at, r.login, d.reversal_reason
                     FROM patron_discharges d
                     LEFT JOIN staff_accounts s ON s.id = d.issued_by
                     LEFT JOIN staff_accounts r ON r.id = d.reversed_by
                     LEFT JOIN branches b ON b.id = d.branch_id
                     WHERE d.patron_id = ?1 AND d.issued_at IS NOT NULL",
            )?
            .query_map([patron.0], discharge)?
            .collect()
        });
        let mut found = found.map_err(|error| unavailable(&error))?;
        // A request met later than another statement was issued has the older number.
        found.sort_by_key(|issued| Reverse((issued.issued.timestamp(), issued.id)));
        Ok(found)
    }

    fn guarantees_owe(&self, patron: PatronId) -> Result<Money, CirculationDeskError> {
        self.readers()
            .read(|c| crate::guarantors::guarantees_owe(c, patron))
            .map_err(|error| unavailable(&error))
    }

    fn requests(&self, patron: PatronId) -> Result<PatronRequests, CirculationDeskError> {
        self.readers()
            .read(|c| requests::of_patron(c, patron))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn waiting(
        &self,
        actor: StaffId,
        page: usize,
    ) -> Result<WaitingDischarges, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::seen_by(c, actor)?;
                Ok(requests::waiting(c, sight.as_deref(), page)?)
            })
            .map_err(|error: StoreError| unavailable(&error))
    }

    fn confirm(
        &self,
        code: &DischargeCode,
    ) -> Result<Option<ConfirmedDischarge>, CirculationDeskError> {
        self.readers()
            .read(|c| requests::confirm(c, code))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn class_preview(
        &self,
        actor: StaffId,
        cards: &[String],
    ) -> Result<ClassPreview, CirculationDeskError> {
        self.readers()
            .read(|c| class::preview(c, actor, cards))
            .map_err(|error: StoreError| unavailable(&error))
    }

    fn classes(&self, page: usize) -> Result<(Vec<ClassRow>, usize), CirculationDeskError> {
        self.readers()
            .read(|c| class::classes(c, page))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn class(&self, id: BatchId, page: usize) -> Result<Option<ClassPage>, CirculationDeskError> {
        self.readers()
            .read(|c| class::class(c, id, page))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn send_own(&self, command: DischargeCommand) -> Result<DischargeId, CirculationDeskError> {
        // Only what a patron may do passes without a staff member behind it.
        let own = match &command {
            DischargeCommand::Ask(ask) => ask.desk.is_none(),
            DischargeCommand::Withdraw(_) => true,
            _ => false,
        };
        if !own {
            return Err(unavailable(&"only the staff answer a request"));
        }
        match self.patron_command(CirculationCommand::Discharge(command))? {
            CirculationOutput::Discharge(id) => Ok(id),
            _ => Err(unavailable(&"the writer answered with another result")),
        }
    }
}

/// How many requests [`Discharges::waiting`] lists over all its pages, for the counts that
/// open the list.
pub(crate) fn waiting_count(
    connection: &Connection,
    sight: Option<&str>,
) -> rusqlite::Result<usize> {
    requests::count(connection, sight)
}
