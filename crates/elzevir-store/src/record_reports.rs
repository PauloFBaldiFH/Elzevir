// SPDX-License-Identifier: GPL-3.0-or-later
//! The mistakes the public reports in the records, on SQLite
//! (docs/specs/opac/record-reports.md).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaTicket, KohaTicketsMigrated};
use elzevir_app::record_reports::{
    MOST_OF_A_PATRON, MOST_OF_A_RECORD, MOST_TOLD, MOST_UNNAMED, NewReport, PAGE, RecordReport,
    RecordReportCommand, RecordReportError, RecordReports, ReportId, ReportRefusal, ReportsPage,
    StaffReport, Untold, WhoReports, forgotten_before,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Params, Row, params};

use crate::writer::WriteTx;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError};

pub(crate) type Failed = CommandFailed<WriteRefusal>;

pub(crate) fn refused(refusal: ReportRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::RecordReport(refusal))
}

/// Applies a write on the reports; answers the record it is about.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &RecordReportCommand,
) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let (instance, at) = match command {
        RecordReportCommand::Report(report) => {
            keep(connection, report)?;
            (report.instance, report.at)
        }
        RecordReportCommand::Solve { report, solved, at } => {
            (solve(connection, *report, *solved, *at)?, *at)
        }
        RecordReportCommand::ReportByStaff(report) => {
            keep_of_staff(connection, report)?;
            (report.instance, report.at)
        }
        RecordReportCommand::Told(last) => {
            connection
                .execute(
                    "UPDATE record_reports SET told = 1 WHERE told = 0 AND id <= ?1",
                    [last.0],
                )
                .map_err(StoreError::from)?;
            return Ok(WriteOutput::RecordReportsTold);
        }
        RecordReportCommand::MigrateKoha(tickets) => {
            return migrate(connection, tickets).map(WriteOutput::RecordReportsMigrated);
        }
    };
    connection
        .execute(
            "DELETE FROM record_reports WHERE solved_at < ?1",
            [forgotten_before(at).as_millisecond()],
        )
        .map_err(StoreError::from)?;
    Ok(WriteOutput::RecordReported(instance))
}

pub(crate) fn count(
    connection: &Connection,
    sql: &str,
    params: impl Params,
) -> Result<usize, StoreError> {
    let found: i64 = connection
        .prepare_cached(sql)?
        .query_row(params, |row| row.get(0))?;
    Ok(usize::try_from(found).unwrap_or(0))
}

/// Keeps Koha's concerns that wait, whoever may report here and whatever their number: the
/// library asked for them (item 19). One is the same when its record, its moment and its
/// words are.
fn migrate(connection: &Connection, tickets: &[KohaTicket]) -> Result<KohaTicketsMigrated, Failed> {
    let storage = |error: rusqlite::Error| Failed::from(StoreError::from(error));
    let mut done = KohaTicketsMigrated::default();
    for ticket in tickets {
        let Ok(instance) = crate::koha_circulation::instance(connection, ticket.biblionumber)?
        else {
            done.record_missing += 1;
            continue;
        };
        let patron = match ticket.patron {
            Some(number) => crate::koha_circulation::patron(connection, number)?.ok(),
            None => None,
        };
        let kept = connection
            .prepare_cached(
                // Koha's catalogers had its messages already.
                "INSERT INTO record_reports (instance_id, note, patron_id, reported_at, told)
                 SELECT ?1, ?2, ?3, ?4, 1
                 WHERE NOT EXISTS (SELECT 1 FROM record_reports
                                   WHERE instance_id = ?1 AND note = ?2 AND reported_at = ?4)",
            )
            .and_then(|mut insert| {
                insert.execute(params![
                    instance,
                    ticket.text,
                    patron,
                    ticket.at.as_millisecond()
                ])
            })
            .map_err(storage)?;
        done.kept += kept;
        done.again += 1 - kept;
    }
    Ok(done)
}

/// Keeps a report of the public, unless a limit is reached (item 7).
///
/// Koha: `Koha::REST::V1::Tickets::add`
fn keep(connection: &Connection, report: &NewReport) -> Result<(), Failed> {
    let storage = |error: rusqlite::Error| Failed::from(StoreError::from(error));
    if !who(connection).map_err(storage)?.admits(report.signed_in) {
        return Err(refused(ReportRefusal::Off));
    }
    let record = connection
        .prepare_cached("SELECT 1 FROM instances WHERE id = ?1")
        .and_then(|mut found| found.exists([report.instance.0]))
        .map_err(storage)?;
    if !record {
        return Err(refused(ReportRefusal::NoRecord));
    }
    // The same words again, such as a form sent twice, are the same report (item 8).
    let same = connection
        .prepare_cached(
            "SELECT 1 FROM record_reports
             WHERE instance_id = ?1 AND note = ?2 AND solved_at IS NULL",
        )
        .and_then(|mut found| found.exists(params![report.instance.0, report.text]))
        .map_err(storage)?;
    if same {
        return Ok(());
    }
    let of_record = count(
        connection,
        "SELECT count(*) FROM record_reports WHERE instance_id = ?1 AND solved_at IS NULL",
        [report.instance.0],
    )?;
    if of_record >= MOST_OF_A_RECORD {
        return Err(refused(ReportRefusal::RecordFull));
    }
    let (waiting, most) = match report.patron {
        Some(patron) => (
            count(
                connection,
                "SELECT count(*) FROM record_reports WHERE patron_id = ?1 AND solved_at IS NULL",
                [patron.0],
            )?,
            MOST_OF_A_PATRON,
        ),
        None => (
            count(
                connection,
                "SELECT count(*) FROM record_reports
                 WHERE patron_id IS NULL AND staff_id IS NULL AND solved_at IS NULL",
                [],
            )?,
            MOST_UNNAMED,
        ),
    };
    if waiting >= most {
        return Err(refused(ReportRefusal::TooMany));
    }
    connection
        .execute(
            "INSERT INTO record_reports (instance_id, note, patron_id, reported_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                report.instance.0,
                report.text,
                report.patron.map(|patron| patron.0),
                report.at.as_millisecond()
            ],
        )
        .map(drop)
        .map_err(storage)
}

/// Keeps a report of a staff member: the choice and the limits are for the public (item 22).
fn keep_of_staff(connection: &Connection, report: &StaffReport) -> Result<(), Failed> {
    let kept = connection
        .execute(
            "INSERT INTO record_reports (instance_id, note, staff_id, reported_at)
             SELECT id, ?2, ?3, ?4 FROM instances
             WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM record_reports
                                           WHERE instance_id = ?1 AND note = ?2
                                             AND solved_at IS NULL)",
            params![
                report.instance.0,
                report.text,
                report.staff.0,
                report.at.as_millisecond()
            ],
        )
        .map_err(StoreError::from)?;
    let record = kept > 0
        || connection
            .prepare_cached("SELECT 1 FROM instances WHERE id = ?1")
            .and_then(|mut found| found.exists([report.instance.0]))
            .map_err(StoreError::from)?;
    if record {
        Ok(())
    } else {
        Err(refused(ReportRefusal::NoRecord))
    }
}

/// The reports that wait and the cataloger was not told of, if any (item 25).
fn untold(connection: &Connection) -> rusqlite::Result<Option<Untold>> {
    const WAITING: &str = "FROM record_reports r WHERE r.told = 0 AND r.solved_at IS NULL";
    let (count, last): (i64, Option<i64>) = connection.query_row(
        &format!("SELECT count(*), max(r.id) {WAITING}"),
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some(last) = last else {
        return Ok(None);
    };
    let titles = connection
        .prepare_cached(&format!(
            "SELECT n.title FROM instances n
             JOIN (SELECT r.instance_id AS id, min(r.id) AS first {WAITING}
                   GROUP BY r.instance_id) w ON w.id = n.id
             ORDER BY w.first LIMIT ?1"
        ))?
        .query_map([i64::try_from(MOST_TOLD).unwrap_or(i64::MAX)], |row| {
            row.get(0)
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(Untold {
        count: u64::try_from(count).unwrap_or(0),
        titles,
        last: ReportId(last),
    }))
}

impl ElzevirStore {
    /// The reports that wait and the cataloger was not told of, if any
    /// (docs/specs/opac/record-reports.md, item 25).
    ///
    /// # Errors
    /// When storage fails.
    pub fn untold_reports(&self) -> Result<Option<Untold>, RecordReportError> {
        self.readers()
            .read(untold)
            .map_err(|error| unavailable(&error))
    }
}

/// Adds who of the staff reported, and whether the cataloger was told of it by e-mail
/// (items 22 and 25).
pub(crate) fn add_staff_columns(connection: &Connection) -> Result<(), StoreError> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('record_reports')
                        WHERE name = 'staff_id')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE record_reports ADD COLUMN staff_id INTEGER
                 REFERENCES staff_accounts (id) ON DELETE SET NULL;
             ALTER TABLE record_reports ADD COLUMN told INTEGER NOT NULL DEFAULT 0
                 CHECK (told IN (0, 1));",
        )?;
    }
    Ok(())
}

fn solve(
    connection: &Connection,
    report: ReportId,
    solved: bool,
    at: Timestamp,
) -> Result<InstanceId, Failed> {
    connection
        .prepare_cached(
            "UPDATE record_reports SET solved_at = ?2
             WHERE id = ?1 AND (solved_at IS NULL) = (?2 IS NOT NULL) RETURNING instance_id",
        )
        .and_then(|mut solving| {
            solving
                .query_row(
                    params![report.0, solved.then(|| at.as_millisecond())],
                    |row| row.get(0),
                )
                .optional()
        })
        .map_err(StoreError::from)?
        .map(InstanceId)
        .ok_or_else(|| refused(ReportRefusal::NoReport))
}

fn who(connection: &Connection) -> rusqlite::Result<WhoReports> {
    let saved: Option<String> = connection
        .prepare_cached("SELECT record_reports FROM catalog_settings WHERE id = 1")?
        .query_row([], |row| row.get(0))
        .optional()?;
    Ok(saved
        .and_then(|text| WhoReports::from_text(&text))
        .unwrap_or_default())
}

/// Adds the choice of who may report, nobody as in a new Koha (item 1).
pub(crate) fn add_choice(connection: &Connection) -> Result<(), StoreError> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('catalog_settings')
                        WHERE name = 'record_reports')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE catalog_settings ADD COLUMN record_reports TEXT NOT NULL
                 DEFAULT 'nobody' CHECK (record_reports IN ('nobody', 'patrons', 'anyone'));",
        )?;
    }
    Ok(())
}

fn waiting(connection: &Connection) -> rusqlite::Result<u64> {
    let found: i64 = connection
        .prepare_cached("SELECT count(*) FROM record_reports WHERE solved_at IS NULL")?
        .query_row([], |row| row.get(0))?;
    Ok(u64::try_from(found).unwrap_or(0))
}

pub(crate) fn moment(at: i64) -> Timestamp {
    Timestamp::from_millisecond(at).unwrap_or(Timestamp::UNIX_EPOCH)
}

fn line(row: &Row<'_>) -> rusqlite::Result<RecordReport> {
    Ok(RecordReport {
        id: ReportId(row.get(0)?),
        instance: InstanceId(row.get(1)?),
        work: WorkId(row.get(2)?),
        title: row.get(3)?,
        text: row.get(4)?,
        patron: row.get::<_, Option<i64>>(5)?.map(PatronId),
        at: moment(row.get(6)?),
        solved: row.get::<_, Option<i64>>(7)?.map(moment),
        staff: row.get(8)?,
    })
}

fn page(connection: &Connection, all: bool, page: usize) -> rusqlite::Result<ReportsPage> {
    let total = if all {
        let found: i64 =
            connection.query_row("SELECT count(*) FROM record_reports", [], |row| row.get(0))?;
        u64::try_from(found).unwrap_or(0)
    } else {
        waiting(connection)?
    };
    let pages = usize::try_from(total).unwrap_or(usize::MAX).div_ceil(PAGE);
    let page = page.clamp(1, pages.max(1));
    let which = if all { "" } else { "WHERE r.solved_at IS NULL" };
    let reports = connection
        .prepare_cached(&format!(
            "SELECT r.id, r.instance_id, n.work_id, n.title, r.note, r.patron_id, r.reported_at,
                    r.solved_at, s.login
             FROM record_reports r JOIN instances n ON n.id = r.instance_id
             LEFT JOIN staff_accounts s ON s.id = r.staff_id
             {which} ORDER BY r.reported_at, r.id LIMIT ?1 OFFSET ?2"
        ))?
        .query_map(
            [PAGE, (page - 1).saturating_mul(PAGE)]
                .map(|value| i64::try_from(value).unwrap_or(i64::MAX)),
            line,
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ReportsPage {
        reports,
        total,
        page,
    })
}

pub(crate) fn unavailable(error: &dyn std::fmt::Display) -> RecordReportError {
    RecordReportError::Unavailable(error.to_string())
}

pub(crate) fn wait(
    pending: Result<crate::Pending<crate::ElzevirHandler>, SubmitError>,
) -> Result<(), RecordReportError> {
    let pending = pending.map_err(|error| match error {
        SubmitError::Busy => RecordReportError::Busy,
        SubmitError::Closed => unavailable(&error),
    })?;
    match pending.wait() {
        Ok(_) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::RecordReport(refusal))) => Err(refusal.into()),
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
            Err(RecordReportError::NotPermitted)
        }
        Err(failure) => Err(unavailable(&failure)),
    }
}

impl RecordReports for ElzevirStore {
    fn who_reports(&self) -> Result<WhoReports, RecordReportError> {
        self.readers()
            .read(who)
            .map_err(|error| unavailable(&error))
    }

    fn report(&self, report: NewReport) -> Result<(), RecordReportError> {
        let command = RecordReportCommand::Report(report);
        wait(self.submit(WriteCommand::RecordReports(command)))
    }

    fn report_by_staff(&self, report: StaffReport) -> Result<(), RecordReportError> {
        let actor = report.staff.0;
        let command = RecordReportCommand::ReportByStaff(report);
        wait(self.submit_as(actor, WriteCommand::RecordReports(command)))
    }

    fn reports(&self, all: bool, asked: usize) -> Result<ReportsPage, RecordReportError> {
        self.readers()
            .read(|c| page(c, all, asked))
            .map_err(|error| unavailable(&error))
    }

    fn waiting_reports(&self) -> Result<u64, RecordReportError> {
        self.readers()
            .read(waiting)
            .map_err(|error| unavailable(&error))
    }

    fn solve_report(
        &self,
        actor: StaffId,
        report: ReportId,
        solved: bool,
        at: Timestamp,
    ) -> Result<(), RecordReportError> {
        let command = RecordReportCommand::Solve { report, solved, at };
        wait(self.submit_as(actor.0, WriteCommand::RecordReports(command)))
    }
}
