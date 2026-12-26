// SPDX-License-Identifier: GPL-3.0-or-later
//! The problems the public reports in the pages of the OPAC, on SQLite
//! (docs/specs/opac/page-problems.md).

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::page_problems::{
    MOST_OF_A_PAGE, NewProblem, PageProblem, PageProblemCommand, PageProblems, ProblemsPage,
    PublicPage, UntoldProblems,
};
use elzevir_app::record_reports::{
    MOST_OF_A_PATRON, MOST_UNNAMED, PAGE, RecordReportError, ReportId, ReportRefusal, WhoReports,
    forgotten_before,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::record_reports::{Failed, count, moment, refused, unavailable, wait};
use crate::writer::WriteTx;
use crate::{ElzevirStore, StoreError};

/// Applies a write on the problems.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &PageProblemCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let at = match command {
        PageProblemCommand::Report(problem) => {
            keep(connection, problem)?;
            problem.at
        }
        PageProblemCommand::Solve {
            problem,
            solved,
            at,
        } => {
            let changed = connection
                .execute(
                    "UPDATE page_problems SET solved_at = ?2
                     WHERE id = ?1 AND (solved_at IS NULL) = (?2 IS NOT NULL)",
                    params![problem.0, solved.then(|| at.as_millisecond())],
                )
                .map_err(StoreError::from)?;
            if changed == 0 {
                return Err(refused(ReportRefusal::NoReport));
            }
            *at
        }
        PageProblemCommand::Told(last) => {
            connection
                .execute(
                    "UPDATE page_problems SET told = 1 WHERE told = 0 AND id <= ?1",
                    [last.0],
                )
                .map_err(StoreError::from)?;
            return Ok(WriteOutput::PageProblemKept);
        }
    };
    connection
        .execute(
            "DELETE FROM page_problems WHERE solved_at < ?1",
            [forgotten_before(at).as_millisecond()],
        )
        .map_err(StoreError::from)?;
    Ok(WriteOutput::PageProblemKept)
}

/// Keeps a problem, unless a limit is reached (item 7).
///
/// Koha: `opac-reportproblem.pl`, `Koha::ProblemReport`
fn keep(connection: &Connection, problem: &NewProblem) -> Result<(), Failed> {
    let who = who(connection).map_err(StoreError::from)?;
    if !who.admits(problem.signed_in) {
        return Err(refused(ReportRefusal::Off));
    }
    let page = problem.page.as_ref().map(PublicPage::as_str);
    let same = count(
        connection,
        "SELECT count(*) FROM page_problems
         WHERE page IS ?1 AND note = ?2 AND solved_at IS NULL",
        params![page, problem.text],
    )?;
    if same > 0 {
        return Ok(());
    }
    let of_page = count(
        connection,
        "SELECT count(*) FROM page_problems WHERE page IS ?1 AND solved_at IS NULL",
        [page],
    )?;
    let patron = problem.patron.map(|patron| patron.0);
    let of_sender = count(
        connection,
        "SELECT count(*) FROM page_problems WHERE patron_id IS ?1 AND solved_at IS NULL",
        [patron],
    )?;
    let most = if patron.is_some() {
        MOST_OF_A_PATRON
    } else {
        MOST_UNNAMED
    };
    if of_page >= MOST_OF_A_PAGE || of_sender >= most {
        return Err(refused(ReportRefusal::TooMany));
    }
    connection
        .execute(
            "INSERT INTO page_problems (page, note, patron_id, reported_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![page, problem.text, patron, problem.at.as_millisecond()],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

fn who(connection: &Connection) -> rusqlite::Result<WhoReports> {
    let saved: Option<String> = connection
        .prepare_cached("SELECT page_problems FROM catalog_settings WHERE id = 1")?
        .query_row([], |row| row.get(0))
        .optional()?;
    Ok(saved
        .and_then(|text| WhoReports::from_text(&text))
        .unwrap_or_default())
}

/// Adds the choice of who may report a problem, nobody as in a new Koha (item 1).
pub(crate) fn add_choice(connection: &Connection) -> Result<(), StoreError> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('catalog_settings')
                        WHERE name = 'page_problems')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE catalog_settings ADD COLUMN page_problems TEXT NOT NULL
                 DEFAULT 'nobody' CHECK (page_problems IN ('nobody', 'patrons', 'anyone'));",
        )?;
    }
    Ok(())
}

fn total(connection: &Connection, all: bool) -> rusqlite::Result<u64> {
    let found: i64 = connection
        .prepare_cached("SELECT count(*) FROM page_problems WHERE ?1 OR solved_at IS NULL")?
        .query_row([all], |row| row.get(0))?;
    Ok(u64::try_from(found).unwrap_or(0))
}

fn list(connection: &Connection, all: bool, page: usize) -> rusqlite::Result<ProblemsPage> {
    let total = total(connection, all)?;
    let pages = usize::try_from(total).unwrap_or(usize::MAX).div_ceil(PAGE);
    let page = page.clamp(1, pages.max(1));
    let from = i64::try_from((page - 1).saturating_mul(PAGE)).unwrap_or(i64::MAX);
    let problems = connection
        .prepare_cached(
            "SELECT id, page, note, patron_id, reported_at, solved_at FROM page_problems
             WHERE ?1 OR solved_at IS NULL ORDER BY reported_at, id LIMIT ?2 OFFSET ?3",
        )?
        .query_map(
            params![all, i64::try_from(PAGE).unwrap_or(i64::MAX), from],
            |row| {
                Ok(PageProblem {
                    id: ReportId(row.get(0)?),
                    page: row.get(1)?,
                    text: row.get(2)?,
                    patron: row.get::<_, Option<i64>>(3)?.map(PatronId),
                    at: moment(row.get(4)?),
                    solved: row.get::<_, Option<i64>>(5)?.map(moment),
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ProblemsPage {
        problems,
        total,
        page,
    })
}

impl ElzevirStore {
    /// The problems that wait and whoever keeps the portal was not told of, if any
    /// (docs/specs/opac/page-problems.md, item 14).
    ///
    /// # Errors
    /// When storage fails.
    pub fn untold_problems(&self) -> Result<Option<UntoldProblems>, RecordReportError> {
        self.readers()
            .read(|connection| {
                connection.query_row(
                    "SELECT count(*), max(id) FROM page_problems
                     WHERE told = 0 AND solved_at IS NULL",
                    [],
                    |row| {
                        let count: i64 = row.get(0)?;
                        let last: Option<i64> = row.get(1)?;
                        Ok(last.map(|last| UntoldProblems {
                            count: u64::try_from(count).unwrap_or(0),
                            last: ReportId(last),
                        }))
                    },
                )
            })
            .map_err(|error| unavailable(&error))
    }
}

impl PageProblems for ElzevirStore {
    fn who_reports_problems(&self) -> Result<WhoReports, RecordReportError> {
        self.readers()
            .read(who)
            .map_err(|error| unavailable(&error))
    }

    fn report_problem(&self, problem: NewProblem) -> Result<(), RecordReportError> {
        let command = PageProblemCommand::Report(problem);
        wait(self.submit(WriteCommand::PageProblems(command)))
    }

    fn problems(&self, all: bool, page: usize) -> Result<ProblemsPage, RecordReportError> {
        self.readers()
            .read(|connection| list(connection, all, page))
            .map_err(|error| unavailable(&error))
    }

    fn waiting_problems(&self) -> Result<u64, RecordReportError> {
        self.readers()
            .read(|connection| total(connection, false))
            .map_err(|error| unavailable(&error))
    }

    fn solve_problem(
        &self,
        actor: StaffId,
        problem: ReportId,
        solved: bool,
        at: Timestamp,
    ) -> Result<(), RecordReportError> {
        let command = PageProblemCommand::Solve {
            problem,
            solved,
            at,
        };
        wait(self.submit_as(actor.0, WriteCommand::PageProblems(command)))
    }
}
