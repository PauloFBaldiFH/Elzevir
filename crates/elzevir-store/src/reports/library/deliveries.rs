// SPDX-License-Identifier: GPL-3.0-or-later
//! The delivery of the results of a schedule (docs/specs/operations/reports.md, "Delivery of a
//! report"): who gets them, the destinations, and what became of each.

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::reports::ReportError;
use elzevir_app::reports::delivery::{
    Delivery, DeliveryCommand, DeliveryId, Destination, DestinationChange, DestinationFields,
    DestinationId, MOST_DESTINATIONS, NoteDelivery, Outcome, Pending, Recipient, Recipients,
    ReportDeliveries, SentToMe, mail_address,
};
use elzevir_app::reports::institution::ReportRefusal;
use elzevir_app::reports::kept::{KeptResult, ResultId};
use elzevir_app::reports::schedule::ScheduleId;
use elzevir_app::reports::studio::PreviewError;
use elzevir_app::staff::StaffId;
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{kept, schedules};
use crate::reports::run::granted;
use crate::reports::{count, failed};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

/// The most results that the page of an account lists.
const MOST_SENT: usize = 100;

const fn refused() -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::ReportRevision)
}

/// Sets who gets the results of a schedule. `false` when they are too many, a destination is
/// gone, or an account that was not among them does not run the report.
pub(super) fn name(
    db: &Connection,
    report: i64,
    schedule: ScheduleId,
    to: &Recipients,
) -> rusqlite::Result<bool> {
    if !to.fit() {
        return Ok(false);
    }
    let before: BTreeSet<i64> = db
        .prepare(
            "SELECT staff_id FROM report_recipients
             WHERE schedule_id = ?1 AND staff_id IS NOT NULL",
        )?
        .query_map([schedule.0], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for account in &to.accounts {
        if !before.contains(&account.0) && !kept::runs(db, *account, report)? {
            return Ok(false);
        }
    }
    for table in ["report_recipients", "report_sent_empty"] {
        db.execute(
            &format!("DELETE FROM {table} WHERE schedule_id = ?1"),
            [schedule.0],
        )?;
    }
    if to.empty {
        db.execute(
            "INSERT INTO report_sent_empty (schedule_id) VALUES (?1)",
            [schedule.0],
        )?;
    }
    let mut named = 0;
    for account in &to.accounts {
        named += db.execute(
            "INSERT INTO report_recipients (schedule_id, staff_id)
             SELECT ?1, id FROM staff_accounts WHERE id = ?2",
            [schedule.0, account.0],
        )?;
    }
    for destination in &to.destinations {
        named += db.execute(
            "INSERT INTO report_recipients (schedule_id, destination_id)
             SELECT ?1, id FROM report_destinations WHERE id = ?2",
            [schedule.0, destination.0],
        )?;
    }
    Ok(named == to.accounts.len() + to.destinations.len())
}

/// Notes to whom a result that was just kept is to go.
pub(super) fn begin(
    db: &Connection,
    result: i64,
    schedule: ScheduleId,
    lines: usize,
) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO report_deliveries (result_id, staff_id, destination_id, since)
         SELECT ?1, staff_id, destination_id, strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         FROM report_recipients
         WHERE schedule_id = ?2
           AND (?3 OR EXISTS (SELECT 1 FROM report_sent_empty WHERE schedule_id = ?2))
         ORDER BY rowid",
        params![result, schedule.0, lines > 0],
    )?;
    Ok(())
}

/// Drops what waits of a schedule that is deleted.
pub(super) fn drop_waiting(db: &Connection, schedule: ScheduleId) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM report_deliveries WHERE state = 'waiting' AND result_id IN (
             SELECT result_id FROM report_scheduled_results WHERE schedule_id = ?1)",
        [schedule.0],
    )?;
    Ok(())
}

/// Applies one command about where the results go.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &DeliveryCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    match command {
        DeliveryCommand::Note(of) => note(tx, of),
        DeliveryCommand::Change(by, asked) => change(tx, *by, asked),
        DeliveryCommand::Address(by, address) => set_address(tx, *by, address.as_deref()),
    }
}

/// Notes what becomes of a delivery that waits.
fn note(tx: &WriteTx<'_>, note: &NoteDelivery) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let done = tx
        .connection()
        .execute(
            "UPDATE report_deliveries SET state = ?2, at = ?3
             WHERE id = ?1 AND state = 'waiting'",
            params![note.id.0, note.outcome.code(), note.at.to_string()],
        )
        .map_err(StoreError::from)?;
    if done == 1 {
        Ok(WriteOutput::ReportLibraryChanged)
    } else {
        Err(refused())
    }
}

/// Makes a change to the destinations.
fn change(
    tx: &WriteTx<'_>,
    by: StaffId,
    change: &DestinationChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    if tx.actor() != Some(by.0) {
        return Err(refused());
    }
    let told = |why: ReportRefusal| Err(CommandFailed::Rejected(why.into()));
    let taken = |fields: &DestinationFields, but: Option<i64>| {
        db.query_row(
            "SELECT EXISTS (SELECT 1 FROM report_destinations
                            WHERE name = ?1 AND id IS NOT ?2)",
            params![fields.name, but],
            |row| row.get::<_, bool>(0),
        )
        .map_err(StoreError::from)
    };
    let done = match change {
        DestinationChange::Make(fields) => {
            let made: i64 = db
                .query_row("SELECT count(*) FROM report_destinations", [], |row| {
                    row.get(0)
                })
                .map_err(StoreError::from)?;
            if count(made) >= MOST_DESTINATIONS as u64 {
                let most = MOST_DESTINATIONS;
                return told(ReportRefusal::ManyDestinations { most });
            }
            if taken(fields, None)? {
                return told(ReportRefusal::TakenDestination);
            }
            db.execute(
                "INSERT INTO report_destinations (name, email, personal, marked_by)
                 VALUES (?1, ?2, ?3, iif(?3, ?4, NULL))",
                params![fields.name, fields.email, fields.personal, by.0],
            )
            .map_err(StoreError::from)?;
            return Ok(WriteOutput::ReportDestinationMade(db.last_insert_rowid()));
        }
        DestinationChange::Set(id, fields, read) => {
            crate::read_marks::unchanged(
                read.as_ref(),
                || {
                    let sql = "SELECT name, email, personal FROM report_destinations WHERE id = ?1";
                    let stored = db.query_row(sql, [id.0], |row| {
                        Ok(DestinationFields {
                            name: row.get(0)?,
                            email: row.get(1)?,
                            personal: row.get(2)?,
                        })
                    });
                    stored
                        .optional()
                        .map(|stored| stored.as_ref().map(DestinationFields::mark))
                },
                ReportRefusal::Stale,
            )?;
            if taken(fields, Some(id.0))? {
                return told(ReportRefusal::TakenDestination);
            }
            // Whoever gives a marked destination another address answers for the mark.
            db.execute(
                "UPDATE report_destinations
                 SET name = ?2, email = ?3, personal = ?4,
                     marked_by = CASE WHEN NOT ?4 THEN NULL
                                      WHEN personal AND email = ?3 THEN marked_by
                                      ELSE ?5 END
                 WHERE id = ?1",
                params![id.0, fields.name, fields.email, fields.personal, by.0],
            )
        }
        DestinationChange::Delete(id, name) => db.execute(
            "DELETE FROM report_destinations WHERE id = ?1 AND name = ?2",
            params![id.0, name],
        ),
    };
    if done.map_err(StoreError::from)? == 1 {
        Ok(WriteOutput::ReportLibraryChanged)
    } else {
        Err(refused())
    }
}

/// Sets the address of an account, or takes it away.
fn set_address(
    tx: &WriteTx<'_>,
    by: StaffId,
    address: Option<&str>,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    if tx.actor() != Some(by.0) {
        return Err(refused());
    }
    match address {
        None => db.execute(
            "DELETE FROM report_account_mail WHERE staff_id = ?1",
            [by.0],
        ),
        Some(address) => {
            let address = mail_address(address).ok_or_else(refused)?;
            db.execute(
                "INSERT INTO report_account_mail (staff_id, email) VALUES (?1, ?2)
                 ON CONFLICT (staff_id) DO UPDATE SET email = excluded.email",
                params![by.0, address],
            )
        }
    }
    .map_err(StoreError::from)?;
    Ok(WriteOutput::ReportLibraryChanged)
}

fn moment(text: &str, column: usize) -> rusqlite::Result<Timestamp> {
    text.parse().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}

fn pending(row: &Row<'_>) -> rusqlite::Result<Pending> {
    let to = match row.get::<_, Option<i64>>(5)? {
        Some(account) => Recipient::Account {
            login: row.get(6)?,
            id: StaffId(account),
            email: row.get(7)?,
        },
        None => Recipient::Destination(DestinationFields {
            name: row.get(8)?,
            email: row.get(9)?,
            personal: row.get(10)?,
        }),
    };
    let since: String = row.get(11)?;
    let tried: Option<String> = row.get(12)?;
    Ok(Pending {
        id: DeliveryId(row.get(0)?),
        report_id: row.get(1)?,
        result: ResultId(row.get(2)?),
        from: StaffId(row.get(3)?),
        login: row.get(4)?,
        to,
        since: moment(&since, 11)?,
        tried: tried.map(|tried| moment(&tried, 12)).transpose()?,
    })
}

/// The results sent to an account that its page lists, the newest first.
fn sent_to(
    db: &Connection,
    account: StaffId,
    periods: kept::Periods,
    today: Date,
) -> rusqlite::Result<Vec<SentToMe>> {
    let results: Vec<_> = db
        .prepare_cached(&format!(
            "{} WHERE r.id IN (
                 SELECT result_id FROM report_deliveries
                 WHERE staff_id = ?1 AND (state IN ('shown', 'told', 'sent', 'mail')
                                          OR (state = 'waiting' AND at IS NOT NULL)))
             ORDER BY r.id DESC",
            kept::LISTED
        ))?
        .query_map([account.0], |row| kept::result(row, periods, today))?
        .collect::<rusqlite::Result<_>>()?;
    let mut report_of = db.prepare_cached(
        "SELECT d.id, d.name FROM report_results r JOIN report_definitions d ON d.id = r.report_id
         WHERE r.id = ?1",
    )?;
    // An account that is granted nothing still sees what was sent, without the lines.
    let granted = granted(db, account, false).ok();
    let opens = |id| (granted.as_ref()).is_some_and(|granted| kept::opens(db, id, granted));
    let mut sent = Vec::new();
    for (result, _) in results.into_iter().flatten() {
        let (report_id, title) =
            report_of.query_row([result.id.0], |row| Ok((row.get(0)?, row.get(1)?)))?;
        if kept::runs(db, account, report_id)? {
            sent.push(SentToMe {
                report_id,
                title,
                result: KeptResult {
                    lines: result.lines.filter(|_| opens(result.id)),
                    ..result
                },
            });
        }
        if sent.len() == MOST_SENT {
            break;
        }
    }
    Ok(sent)
}

impl ReportDeliveries for ElzevirStore {
    fn destinations(&self) -> Result<Vec<Destination>, ReportError> {
        self.readers()
            .read(|db| {
                db.prepare_cached(
                    "SELECT d.id, d.name, d.email, d.personal, a.login
                     FROM report_destinations d LEFT JOIN staff_accounts a ON a.id = d.marked_by
                     ORDER BY d.name, d.id",
                )?
                .query_map([], |row| {
                    Ok(Destination {
                        id: DestinationId(row.get(0)?),
                        fields: DestinationFields {
                            name: row.get(1)?,
                            email: row.get(2)?,
                            personal: row.get(3)?,
                        },
                        marked_by: row.get(4)?,
                    })
                })?
                .collect()
            })
            .map_err(failed)
    }

    fn change_destination(
        &self,
        by: StaffId,
        change: DestinationChange,
    ) -> Result<(), PreviewError> {
        let command = WriteCommand::ReportDelivery(DeliveryCommand::Change(by, change));
        self.change_reports(by, command).map(|_| ())
    }

    fn delivery_accounts(
        &self,
        operator: StaffId,
        report: i64,
    ) -> Result<Vec<(StaffId, String)>, ReportError> {
        self.readers()
            .read(|db| -> rusqlite::Result<_> {
                if !kept::runs(db, operator, report)? {
                    return Ok(Vec::new());
                }
                let accounts: Vec<(StaffId, String)> = db
                    .prepare_cached(
                        "SELECT id, login FROM staff_accounts ORDER BY login COLLATE NOCASE",
                    )?
                    .query_map([], |row| Ok((StaffId(row.get(0)?), row.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                let mut named = Vec::new();
                for account in accounts {
                    if kept::runs(db, account.0, report)? {
                        named.push(account);
                    }
                }
                Ok(named)
            })
            .map_err(failed)
    }

    fn deliveries(&self, operator: StaffId, report: i64) -> Result<Vec<Delivery>, ReportError> {
        self.readers()
            .read(|db| {
                if !kept::runs(db, operator, report)? {
                    return Ok(Vec::new());
                }
                let all = schedules::minds(db, operator, report)?;
                db.prepare_cached(
                    "SELECT s.id, coalesce(a.login, o.name), v.state, coalesce(v.at, v.since)
                     FROM report_schedules s
                     JOIN report_deliveries v ON v.result_id = (
                         SELECT max(result_id) FROM report_scheduled_results
                         WHERE schedule_id = s.id)
                     LEFT JOIN staff_accounts a ON a.id = v.staff_id
                     LEFT JOIN report_destinations o ON o.id = v.destination_id
                     WHERE s.report_id = ?1 AND (s.staff_id = ?2 OR ?3)
                     ORDER BY v.id",
                )?
                .query_map(params![report, operator.0, all], |row| {
                    let [state, at]: [String; 2] = [row.get(2)?, row.get(3)?];
                    Ok(Delivery {
                        schedule: ScheduleId(row.get(0)?),
                        to: row.get(1)?,
                        outcome: Outcome::of_code(&state).ok_or_else(|| {
                            let what = "no such outcome of a delivery".into();
                            rusqlite::Error::FromSqlConversionFailure(2, Type::Text, what)
                        })?,
                        at: moment(&at, 3)?,
                    })
                })?
                .collect()
            })
            .map_err(failed)
    }

    fn pending_deliveries(&self) -> Result<Vec<Pending>, ReportError> {
        self.readers()
            .read(|db| {
                db.prepare_cached(
                    "SELECT v.id, r.report_id, r.id, f.id, f.login, v.staff_id, a.login, m.email,
                            o.name, o.email, o.personal, v.since, v.at
                     FROM report_deliveries v
                     JOIN report_results r ON r.id = v.result_id
                     JOIN staff_accounts f ON f.id = r.ran_by
                     LEFT JOIN staff_accounts a ON a.id = v.staff_id
                     LEFT JOIN report_account_mail m ON m.staff_id = v.staff_id
                     LEFT JOIN report_destinations o ON o.id = v.destination_id
                     WHERE v.state = 'waiting' ORDER BY v.id",
                )?
                .query_map([], pending)?
                .collect()
            })
            .map_err(failed)
    }

    fn note_delivery(&self, note: NoteDelivery) -> Result<bool, ReportError> {
        let noted = self
            .submit(WriteCommand::ReportDelivery(DeliveryCommand::Note(note)))
            .map_err(failed)?
            .wait();
        match noted {
            Ok(_) => Ok(true),
            Err(CommandFailed::Rejected(_)) => Ok(false),
            Err(error) => Err(failed(error)),
        }
    }

    fn sent_to(&self, account: StaffId, today: Date) -> Result<Vec<SentToMe>, ReportError> {
        self.readers()
            .read(|db| {
                let policy = crate::policy::circulation_policy(db, &self.circulation)?;
                sent_to(db, account, kept::Periods::of(&policy), today)
            })
            .map_err(failed)
    }

    fn report_address(&self, account: StaffId) -> Result<Option<String>, ReportError> {
        self.readers()
            .read(|db| {
                db.query_row(
                    "SELECT email FROM report_account_mail WHERE staff_id = ?1",
                    [account.0],
                    |row| row.get(0),
                )
                .optional()
            })
            .map_err(failed)
    }

    fn set_report_address(
        &self,
        account: StaffId,
        address: Option<String>,
    ) -> Result<(), PreviewError> {
        let command = WriteCommand::ReportDelivery(DeliveryCommand::Address(account, address));
        self.change_reports(account, command).map(|_| ())
    }
}
