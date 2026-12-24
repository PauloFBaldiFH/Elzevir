// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.issue_discharge`: the statement that a patron owes nothing
//! (docs/specs/circulation/discharge.md).

use elzevir_app::circulation_rules::{CirculationDeskError, CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::discharges::{
    Discharge, DischargeCommand, DischargeId, DischargeReader, DischargeRefusal, IssueDischarge,
};
use elzevir_domain::catalog::Money;
use elzevir_domain::discharge::{
    CODE_BYTES, DischargeCode, DischargeFacts, DischargeKind, discharge_obstacles,
};
use elzevir_domain::patron::PatronId;
use rusqlite::types::Type;
use rusqlite::{Connection, params};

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

/// Applies one command on statements inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &DischargeCommand) -> Applied {
    if !tx.circulation_policy()?.use_discharge().value {
        return Err(refused(DischargeRefusal::NotOffered));
    }
    match command {
        DischargeCommand::IssueOnDate(issue) => issue_on_date(tx, issue),
    }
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

/// Writes a statement "on the date" (items 6 to 8).
fn issue_on_date(tx: &WriteTx<'_>, issue: &IssueDischarge) -> Applied {
    let connection = tx.connection();
    let known: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL)",
            [issue.patron.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !known {
        return Err(refused(DischargeRefusal::UnknownPatron));
    }
    let obstacles = discharge_obstacles(&facts(connection, issue.patron).map_err(storage)?);
    if !obstacles.is_empty() {
        return Err(refused(DischargeRefusal::Obstacles(obstacles)));
    }
    let code = new_code(connection).map_err(storage)?;
    connection
        .execute(
            "INSERT INTO patron_discharges (patron_id, kind, issued_at, issued_by, branch_id, code)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                issue.patron.0,
                DischargeKind::OnDate.as_str(),
                issue.at.to_string(),
                tx.actor(),
                issue.desk.0,
                code.as_str(),
            ],
        )
        .map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::Discharge(
        DischargeId(connection.last_insert_rowid()),
    )))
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

/// One row of [`DischargeReader::discharges`].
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
    })
}

impl DischargeReader for ElzevirStore {
    fn discharges(&self, patron: PatronId) -> Result<Vec<Discharge>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(
                    "SELECT d.id, d.kind, d.issued_at, s.login, b.name, d.code
                     FROM patron_discharges d
                     LEFT JOIN staff_accounts s ON s.id = d.issued_by
                     LEFT JOIN branches b ON b.id = d.branch_id
                     WHERE d.patron_id = ?1 AND d.issued_at IS NOT NULL
                     ORDER BY d.id DESC",
                )?
                .query_map([patron.0], discharge)?
                .collect()
            })
            .map_err(|error| unavailable(&error))
    }

    fn guarantees_owe(&self, patron: PatronId) -> Result<Money, CirculationDeskError> {
        self.readers()
            .read(|c| crate::guarantors::guarantees_owe(c, patron))
            .map_err(|error| unavailable(&error))
    }
}
