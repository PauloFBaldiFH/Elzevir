// SPDX-License-Identifier: GPL-3.0-or-later
//! The results that are kept of a report (docs/specs/operations/reports.md, "Kept results").

use std::collections::BTreeSet;
use std::ops::ControlFlow;

use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::reports::ReportError;
use elzevir_app::reports::address::{Addressed, ByAddress, MOST_ANSWERS};
use elzevir_app::reports::compiler::{Filled, Query, may_read};
use elzevir_app::reports::definition;
use elzevir_app::reports::institution::ReportRefusal;
use elzevir_app::reports::kept::{
    Answered, Content, Keep, KeepError, KeptFrom, KeptPage, KeptReports, KeptResult, MOST_BYTES,
    MOST_KEPT, MOST_LINES, MOST_PATRONS, OnFile, OpenError, Origin, Patrons, ResultId, Whole,
};
use elzevir_app::reports::run::{EXPORT_DEADLINE, RunError};
use elzevir_app::reports::studio::{Cell, PreviewError};
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::totals::FundValues;
use elzevir_domain::kept_for::KeptFor;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{load, of_institution, schedules, sharing};
use crate::reports::count;
use crate::reports::run::{For, Granted, granted, read, reading, totals};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

/// For how long results are kept: those with something personal, and the others.
#[derive(Clone, Copy)]
pub(in crate::reports) struct Periods {
    personal: KeptFor,
    other: KeptFor,
}

impl Periods {
    pub(crate) const fn of(policy: &CirculationPolicy) -> Self {
        Self {
            personal: policy.kept_patron_reports().value,
            other: policy.kept_reports().value,
        }
    }

    const fn period(self, personal: bool) -> KeptFor {
        if personal { self.personal } else { self.other }
    }
}

/// Every line of a report, with whose personal fields are in it.
pub(in crate::reports) fn whole(
    db: &mut Connection,
    operator: StaffId,
    filled: Filled<'_>,
) -> Result<Whole, KeepError> {
    let limit = EXPORT_DEADLINE;
    reading(
        db,
        operator,
        For::Keeping,
        filled,
        limit,
        |tx, query, (heads, _), granted| {
            let mut lines = Vec::new();
            let mut patrons = BTreeSet::new();
            let mut bytes = 0;
            let mut over = None;
            let own = query.patrons().columns;
            // One more than are kept, to tell when there are.
            read(tx, &query.lines(0, MOST_LINES as u64 + 1), |mut line| {
                for cell in line.split_off(line.len().saturating_sub(own)) {
                    named_in(cell, &mut patrons);
                }
                bytes += (line.iter().flatten())
                    .map(|cell| match cell {
                        Cell::Text(text) => text.len(),
                        _ => size_of::<i64>(),
                    })
                    .sum::<usize>();
                lines.push(line);
                over = if lines.len() > MOST_LINES {
                    Some(KeepError::Lines)
                } else if bytes > MOST_BYTES {
                    Some(KeepError::Bytes)
                } else if patrons.len() > MOST_PATRONS {
                    Some(KeepError::Patrons)
                } else {
                    None
                };
                if over.is_some() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            })?;
            if let Some(over) = over {
                return Ok(Err(over));
            }
            let totals = if query.totals() {
                totals(tx, query)?.1
            } else {
                None
            };
            Ok(Ok(Whole {
                heads,
                lines,
                totals,
                personal: (query.personal().iter())
                    .map(|&name| name.to_owned())
                    .collect(),
                patrons: Patrons {
                    named: on_file(tx, &patrons)?,
                    anyone: (query.patrons().anyone)
                        .then(|| everyone(tx, i64::MAX))
                        .transpose()?,
                },
                ..limits(query, granted)
            }))
        },
    )?
}

/// The branches and the funds a query was limited to.
fn limits(query: &Query, granted: Granted) -> Whole {
    let branches = granted.branches.into_iter().zip(granted.names).collect();
    Whole {
        branches: query.of_branches().then_some(branches),
        funds: query.of_funds().then_some(granted.funds),
        ..Whole::default()
    }
}

/// The patrons a cell has the number of, or the list.
fn named_in(cell: Option<Cell>, patrons: &mut BTreeSet<i64>) {
    match cell {
        Some(Cell::Integer(id)) => {
            patrons.insert(id);
        }
        // A list made by the database, with nothing for a line of nobody.
        Some(Cell::Text(list)) => {
            let list: Vec<Option<i64>> = serde_json::from_str(&list).unwrap_or_default();
            patrons.extend(list.into_iter().flatten());
        }
        _ => {}
    }
}

fn listed<'a>(patrons: impl IntoIterator<Item = &'a i64>) -> String {
    let patrons: Value = patrons.into_iter().copied().collect();
    patrons.to_string()
}

/// Those of these patrons who are still on file with their data.
fn on_file(db: &Connection, patrons: &BTreeSet<i64>) -> rusqlite::Result<BTreeSet<PatronId>> {
    db.prepare(
        "SELECT id FROM patrons
         WHERE id IN (SELECT value FROM json_each(?1)) AND anonymized_at IS NULL",
    )?
    .query_map([listed(patrons)], |row| row.get(0).map(PatronId))?
    .collect()
}

/// The patrons on file with their data, up to the one with this number.
fn everyone(db: &Connection, last: i64) -> rusqlite::Result<OnFile> {
    db.query_row(
        "SELECT coalesce(max(id), 0), count(*) FROM patrons
         WHERE anonymized_at IS NULL AND id <= ?1",
        [last],
        |row| {
            Ok(OnFile {
                last: row.get(0)?,
                patrons: row.get(1)?,
            })
        },
    )
}

/// What a result says, as it is stored.
#[derive(Serialize, Deserialize)]
struct Stored {
    name: String,
    body: String,
    answered: Answered,
    heads: Vec<Value>,
    totals: Option<Vec<Value>>,
    /// The names of the branches it read.
    branches: Option<Vec<String>>,
}

fn stored(cells: &[Option<Cell>]) -> Vec<Value> {
    (cells.iter())
        .map(|cell| match cell {
            None => Value::Null,
            Some(Cell::Integer(number)) => (*number).into(),
            Some(Cell::Real(number)) => (*number).into(),
            Some(Cell::Text(text)) => text.as_str().into(),
            // The engine reads numbers and texts only.
            Some(Cell::Amount(amount)) => format!("{amount:?}").into(),
        })
        .collect()
}

fn cells(stored: Vec<Value>) -> Vec<Option<Cell>> {
    (stored.into_iter())
        .map(|value| match value {
            Value::String(text) => Some(Cell::Text(text)),
            Value::Number(number) => {
                (number.as_i64().map(Cell::Integer)).or_else(|| number.as_f64().map(Cell::Real))
            }
            _ => None,
        })
        .collect()
}

const fn refused() -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::ReportRevision)
}

/// Whether this account runs the report.
pub(super) fn runs(db: &Connection, account: StaffId, report: i64) -> rusqlite::Result<bool> {
    if sharing::rights(db, account)?.is_some() {
        return Ok(load(db, account, report, None, false)?.is_some());
    }
    Ok(sharing::runner(db, account, report)?.is_some())
}

/// Whether this account may delete a result: whoever changes the report, and who kept it.
fn may_delete(
    db: &Connection,
    account: StaffId,
    report: i64,
    ran_by: Option<i64>,
) -> rusqlite::Result<bool> {
    Ok(runs(db, account, report)?
        && (ran_by == Some(account.0) || sharing::rights(db, account)?.is_some()))
}

pub(crate) fn keep(
    tx: &WriteTx<'_>,
    operator: StaffId,
    keep: &Keep,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    let whole = &keep.whole;
    let runs = runs(db, operator, keep.report_id).map_err(StoreError::from)?;
    if tx.actor() != Some(operator.0) || !runs || whole.lines.len() > MOST_LINES {
        return Err(refused());
    }
    if let Origin::Schedule(schedule) = keep.origin
        && !schedules::is_of(db, schedule, keep.report_id, operator).map_err(StoreError::from)?
    {
        return Err(refused());
    }
    let kept: i64 = db
        .query_row(
            "SELECT count(*) FROM report_results r WHERE report_id = ?1
             AND NOT EXISTS (SELECT 1 FROM report_answers a WHERE a.result_id = r.id)
             AND NOT EXISTS (SELECT 1 FROM report_scheduled_results s WHERE s.result_id = r.id)",
            [keep.report_id],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if keep.origin == Origin::Person && count(kept) >= MOST_KEPT as u64 {
        let most = MOST_KEPT;
        return Err(CommandFailed::Rejected(
            ReportRefusal::ManyKept { most }.into(),
        ));
    }
    let id = insert(db, operator, keep).map_err(StoreError::from)?;
    match &keep.origin {
        Origin::Person => Ok(()),
        Origin::Address(by_address) => answers(db, id, keep, by_address),
        Origin::Schedule(schedule) => schedules::gave(db, id, *schedule, whole.lines.len()),
    }
    .map_err(StoreError::from)?;
    // Somebody may have left between the run and now: nothing of theirs is kept.
    let patrons = &whole.patrons;
    let named: BTreeSet<_> = patrons.named.iter().map(|patron| patron.0).collect();
    let noted = db
        .execute(
            "INSERT INTO report_result_patrons (patron_id, result_id)
             SELECT id, ?2 FROM patrons
             WHERE id IN (SELECT value FROM json_each(?1)) AND anonymized_at IS NULL",
            params![listed(&named), id],
        )
        .map_err(StoreError::from)?;
    let left = match patrons.anyone {
        Some(before) => everyone(db, before.last).map_err(StoreError::from)? != before,
        None => false,
    };
    if noted != named.len() || left {
        return Err(refused());
    }
    Ok(WriteOutput::ReportResultKept(id))
}

/// Notes what a result answers. It takes the place of the one that answered the same, and of
/// the oldest when the report has too many.
fn answers(db: &Connection, id: i64, keep: &Keep, by_address: &ByAddress) -> rusqlite::Result<()> {
    let ByAddress { asked, key } = by_address;
    db.execute(
        "INSERT INTO report_answers (result_id, asked) VALUES (?1, ?2)",
        params![id, asked],
    )?;
    db.execute(
        "DELETE FROM report_results WHERE id IN (
             SELECT old.id FROM report_results old
             JOIN report_answers a ON a.result_id = old.id
             JOIN report_results new ON new.id = ?1
             WHERE old.report_id = new.report_id AND old.id < new.id AND a.asked = ?2
               AND old.branches IS new.branches AND old.funds IS new.funds)",
        params![id, asked],
    )?;
    db.execute(
        "DELETE FROM report_results WHERE id IN (
             SELECT r.id FROM report_results r JOIN report_answers a ON a.result_id = r.id
             WHERE r.report_id = ?1 ORDER BY r.id DESC LIMIT -1 OFFSET ?2)",
        params![
            keep.report_id,
            i64::try_from(MOST_ANSWERS).unwrap_or(i64::MAX)
        ],
    )?;
    if let Some(key) = key {
        db.execute(
            "UPDATE report_keys SET last_run_on = ?2 WHERE id = ?1",
            params![key.0, keep.ran_on.to_string()],
        )?;
    }
    Ok(())
}

/// The whole result kept since an instant for what was asked, as its account may read it. One
/// read with other branches or funds is another answer.
pub(super) fn answer(
    db: &mut Connection,
    addressed: &Addressed,
    (asked, since): (&str, Timestamp),
    periods: Periods,
    today: Date,
    lines: (u64, u64),
) -> Result<Option<KeptPage>, OpenError> {
    let failed = |error: rusqlite::Error| OpenError::Unavailable(error.to_string());
    let (operator, draft) = (addressed.operator, &addressed.draft);
    let granted = granted(db, operator, false).map_err(|error| match error {
        RunError::Unavailable(why) => OpenError::Unavailable(why),
        _ => OpenError::Unknown,
    })?;
    let branches = listed(granted.branches.iter().map(|branch| &branch.0));
    let funds = listed(granted.funds.iter().map(|fund| &fund.0));
    let since = since.strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
    let kept: Option<i64> = db
        .query_row(
            "SELECT r.id FROM report_results r JOIN report_answers a ON a.result_id = r.id
             WHERE r.report_id = ?1 AND r.revision = ?2 AND a.asked = ?3 AND r.ran_at > ?4
               AND coalesce(r.branches, ?5) = ?5 AND coalesce(r.funds, ?6) = ?6
             ORDER BY r.id DESC LIMIT 1",
            params![draft.id, draft.revision, asked, since, branches, funds],
            |row| row.get(0),
        )
        .optional()
        .map_err(failed)?;
    let Some(id) = kept else {
        return Ok(None);
    };
    match page(
        db,
        operator,
        (draft.id, ResultId(id)),
        periods,
        today,
        lines,
    ) {
        Ok(page) => Ok(Some(page)),
        // The library keeps results for less than the report answers.
        Err(OpenError::Unknown) => Ok(None),
        Err(error) => Err(error),
    }
}

fn insert(db: &Connection, operator: StaffId, keep: &Keep) -> rusqlite::Result<i64> {
    let whole = &keep.whole;
    let (branches, names): (Option<Vec<_>>, Option<Vec<_>>) = match &whole.branches {
        Some(branches) => (
            Some(branches.iter().map(|(branch, _)| branch.0).collect()),
            Some(branches.iter().map(|(_, name)| name.clone()).collect()),
        ),
        None => (None, None),
    };
    let funds: Option<Vec<_>> =
        (whole.funds.as_ref()).map(|funds| funds.iter().map(|fund| fund.0).collect());
    let content = Stored {
        name: keep.name.clone(),
        body: keep.body.clone(),
        answered: keep.answered.clone(),
        heads: stored(&whole.heads),
        totals: whole.totals.as_deref().map(stored),
        branches: names,
    };
    db.execute(
        "INSERT INTO report_results
             (report_id, revision, ran_on, ran_at, ran_by, lines, personal, anyone, branches,
              funds, content)
         VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            keep.report_id,
            keep.revision,
            keep.ran_on.to_string(),
            operator.0,
            i64::try_from(whole.lines.len()).unwrap_or(i64::MAX),
            Value::from(whole.personal.clone()).to_string(),
            whole.patrons.anyone.is_some(),
            branches.map(|branches| listed(&branches)),
            funds.map(|funds| listed(&funds)),
            serde_json::to_string(&content).map_err(unwritable)?,
        ],
    )?;
    let id = db.last_insert_rowid();
    let mut line_of = db.prepare_cached(
        "INSERT INTO report_result_lines (result_id, place, cells) VALUES (?1, ?2, ?3)",
    )?;
    for (place, line) in (0_i64..).zip(&whole.lines) {
        line_of.execute(params![id, place, Value::Array(stored(line)).to_string()])?;
    }
    Ok(id)
}

fn unwritable(error: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(error))
}

fn unreadable(error: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
}

/// The columns of a result in a list, with who ran it as the last.
pub(super) const LISTED: &str =
    "SELECT r.id, r.ran_at, a.login, r.lines, r.personal <> '[]', r.ran_on,
                             r.emptied_at IS NOT NULL, r.ran_by, r.revision,
                             EXISTS (SELECT 1 FROM report_answers a WHERE a.result_id = r.id),
                             (SELECT s.name FROM report_scheduled_results g
                              JOIN report_schedules s ON s.id = g.schedule_id
                              WHERE g.result_id = r.id)
                      FROM report_results r LEFT JOIN staff_accounts a ON a.id = r.ran_by";

/// A result, with the number of who ran it, unless its validity is over.
pub(super) fn result(
    row: &Row<'_>,
    periods: Periods,
    today: Date,
) -> rusqlite::Result<Option<(KeptResult, Option<i64>)>> {
    let ran_on: String = row.get(5)?;
    let ran_on: Date = ran_on.parse().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(error))
    })?;
    let personal = row.get(4)?;
    let until = periods.period(personal).until(ran_on);
    if until.is_some_and(|until| until <= today) {
        return Ok(None);
    }
    let kept = KeptResult {
        id: ResultId(row.get(0)?),
        revision: row.get(8)?,
        ran_on,
        ran_at: row.get(1)?,
        ran_by: row.get(2)?,
        lines: Some(count(row.get(3)?)),
        personal,
        until,
        from: match (row.get(9)?, row.get(10)?) {
            (_, Some(schedule)) => KeptFrom::Schedule(schedule),
            (true, None) => KeptFrom::Address,
            (false, None) => KeptFrom::Person,
        },
        emptied: row.get(6)?,
    };
    Ok(Some((kept, row.get(7)?)))
}

pub(in crate::reports) fn list(
    db: &Connection,
    account: StaffId,
    report: i64,
    periods: Periods,
    today: Date,
) -> rusqlite::Result<Vec<KeptResult>> {
    if !runs(db, account, report)? {
        return Ok(Vec::new());
    }
    let kept: Vec<_> = db
        .prepare(&format!(
            "{LISTED} WHERE r.report_id = ?1 ORDER BY r.id DESC"
        ))?
        .query_map([report], |row| result(row, periods, today))?
        .collect::<rusqlite::Result<_>>()?;
    // An account that runs no report opens none.
    let granted = granted(db, account, false).ok();
    Ok((kept.into_iter().flatten())
        .map(|(kept, _)| {
            let opens = granted
                .as_ref()
                .is_some_and(|held| opens(db, kept.id, held));
            KeptResult {
                // How many lines there are is something of what they are of.
                lines: kept.lines.filter(|_| opens),
                ..kept
            }
        })
        .collect())
}

/// A page of a result, of up to `most` lines after the first `skip`.
pub(in crate::reports) fn page(
    db: &mut Connection,
    account: StaffId,
    (report, id): (i64, ResultId),
    periods: Periods,
    today: Date,
    (skip, most): (u64, u64),
) -> Result<KeptPage, OpenError> {
    let failed = |error: rusqlite::Error| OpenError::Unavailable(error.to_string());
    let tx = db.transaction().map_err(failed)?;
    let granted = granted(&tx, account, false).map_err(|error| match error {
        RunError::Unavailable(why) => OpenError::Unavailable(why),
        _ => OpenError::Unknown,
    })?;
    if !runs(&tx, account, report).map_err(failed)? {
        return Err(OpenError::Unknown);
    }
    let found = tx
        .query_row(
            &format!("{LISTED} WHERE r.report_id = ?1 AND r.id = ?2"),
            [report, id.0],
            |row| result(row, periods, today),
        )
        .optional()
        .map_err(failed)?
        .flatten();
    let Some((result, ran_by)) = found else {
        return Err(OpenError::Unknown);
    };
    let may_delete = may_delete(&tx, account, report, ran_by).map_err(failed)?;
    let content = if result.emptied {
        None
    } else {
        Some(content(&tx, id, &granted, (skip, most))?)
    };
    let report = tx
        .query_row(
            "SELECT name FROM report_definitions WHERE id = ?1",
            [report],
            |row| row.get(0),
        )
        .map_err(failed)?;
    let result = KeptResult {
        lines: result.lines.filter(|_| content.is_some()),
        ..result
    };
    Ok(KeptPage {
        report,
        result,
        may_delete,
        content,
    })
}

/// Whether a result opens for an account that may read this. Nothing of what is in it, not even
/// how many lines it has, is said to another.
pub(super) fn opens(db: &Connection, id: ResultId, granted: &Granted) -> bool {
    opened(db, id, granted).is_ok()
}

/// What a result says besides its lines, with the names of the personal fields it read, when it
/// opens for an account that may read this.
fn opened(
    db: &Connection,
    id: ResultId,
    granted: &Granted,
) -> Result<(Stored, Vec<String>), OpenError> {
    let failed = |error: rusqlite::Error| OpenError::Unavailable(error.to_string());
    let list = |row: &Row<'_>, at| -> rusqlite::Result<Option<Vec<i64>>> {
        let list: Option<String> = row.get(at)?;
        list.map(|list| serde_json::from_str(&list).map_err(unreadable))
            .transpose()
    };
    let (content, personal, branches, funds): (Stored, Vec<String>, _, _) = db
        .query_row(
            "SELECT content, personal, branches, funds FROM report_results WHERE id = ?1",
            [id.0],
            |row| {
                let [content, personal]: [String; 2] = [row.get(0)?, row.get(1)?];
                Ok((
                    serde_json::from_str(&content).map_err(unreadable)?,
                    serde_json::from_str(&personal).map_err(unreadable)?,
                    list(row, 2)?,
                    list(row, 3)?,
                ))
            },
        )
        .map_err(failed)?;
    // The words of a report of version 1 do not decide who may read it.
    let report = definition::open_in(&content.body, &|_| None)
        .map_err(|_| OpenError::Unavailable("its definition is of another version".to_owned()))?;
    may_read(&report, granted.access(), FundValues::default())?;
    let lacks = |read: Option<Vec<i64>>, held: &BTreeSet<i64>| -> Vec<bool> {
        (read.into_iter().flatten())
            .map(|one| !held.contains(&one))
            .collect()
    };
    let held = granted.branches.iter().map(|branch| branch.0).collect();
    let lacked = lacks(branches, &held);
    if lacked.contains(&true) {
        let names = content.branches.into_iter().flatten().zip(lacked);
        return Err(OpenError::Branches(
            names
                .filter(|(_, lacked)| *lacked)
                .map(|(name, _)| name)
                .collect(),
        ));
    }
    let held = granted.funds.iter().map(|fund| fund.0).collect();
    if lacks(funds, &held).contains(&true) {
        return Err(OpenError::Funds);
    }
    Ok((content, personal))
}

fn content(
    db: &Connection,
    id: ResultId,
    granted: &Granted,
    (skip, most): (u64, u64),
) -> Result<Content, OpenError> {
    let failed = |error: rusqlite::Error| OpenError::Unavailable(error.to_string());
    let (content, personal) = opened(db, id, granted)?;
    let bounds =
        [skip, most.min(MOST_LINES as u64)].map(|bound| i64::try_from(bound).unwrap_or(i64::MAX));
    let lines = db
        .prepare(
            "SELECT cells FROM report_result_lines
             WHERE result_id = ?1 AND place >= ?2 ORDER BY place LIMIT ?3",
        )
        .and_then(|mut lines| {
            lines
                .query_map([id.0, bounds[0], bounds[1]], |row| {
                    let line: String = row.get(0)?;
                    serde_json::from_str(&line).map(cells).map_err(unreadable)
                })?
                .collect::<rusqlite::Result<_>>()
        })
        .map_err(failed)?;
    Ok(Content {
        name: content.name,
        body: content.body,
        answered: content.answered,
        heads: cells(content.heads),
        lines,
        totals: content.totals.map(cells),
        branches: content.branches,
        personal,
    })
}

pub(crate) fn delete(
    tx: &WriteTx<'_>,
    by: StaffId,
    report: i64,
    result: ResultId,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    let ran_by: Option<i64> = db
        .query_row(
            "SELECT ran_by FROM report_results WHERE id = ?1 AND report_id = ?2",
            [result.0, report],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?
        .ok_or_else(refused)?;
    let may = may_delete(db, by, report, ran_by).map_err(StoreError::from)?;
    if tx.actor() != Some(by.0) || !may || of_institution(db, report).is_err() {
        return Err(refused());
    }
    db.execute("DELETE FROM report_results WHERE id = ?1", [result.0])
        .map_err(StoreError::from)?;
    Ok(WriteOutput::ReportLibraryChanged)
}

/// Empties every result that has something of a patron who leaves, and those that cannot tell.
/// It comes before the record of the patron goes (item 6).
pub(crate) fn forget_patron(db: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    let results: Vec<i64> = db
        .prepare_cached(
            "SELECT result_id FROM report_result_patrons WHERE patron_id = ?1
             UNION SELECT id FROM report_results WHERE anyone = 1 AND emptied_at IS NULL",
        )?
        .query_map([patron.0], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for result in results {
        // One that no person kept has nobody to tell.
        let answer = "DELETE FROM report_results WHERE id = ?1
                      AND EXISTS (SELECT 1 FROM report_answers WHERE result_id = ?1)";
        if db.execute(answer, [result])? > 0 {
            continue;
        }
        for sql in [
            "UPDATE report_results SET content = NULL, branches = NULL, funds = NULL,
                    emptied_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
            "DELETE FROM report_result_lines WHERE result_id = ?1",
            "DELETE FROM report_result_patrons WHERE result_id = ?1",
        ] {
            db.execute(sql, [result])?;
        }
    }
    Ok(())
}

/// The condition of the results that are over, with whether they have something personal and
/// the last day of those over as its parameters.
const OVER: &str = "(personal <> '[]') = ?1 AND ran_on <= ?2";

/// Deletes the results whose validity is over, and counts them.
pub(crate) fn purge(
    db: &Connection,
    policy: &CirculationPolicy,
    today: Date,
) -> rusqlite::Result<usize> {
    let periods = Periods::of(policy);
    let mut deleted = 0;
    for personal in [true, false] {
        if let Some(over) = periods.period(personal).over(today) {
            deleted += db.execute(
                &format!("DELETE FROM report_results WHERE {OVER}"),
                params![personal, over.to_string()],
            )?;
        }
    }
    Ok(deleted)
}

/// How many results are kept now, and how many of them another period would end.
pub(crate) fn impact(
    db: &Connection,
    policy: &CirculationPolicy,
    personal: bool,
    chosen: &str,
    today: Date,
) -> rusqlite::Result<Option<Impact>> {
    let Some(chosen) = KeptFor::from_name(chosen) else {
        return Ok(None);
    };
    let over = |period: KeptFor| match period.over(today) {
        Some(over) => db.query_row(
            &format!("SELECT count(*) FROM report_results WHERE {OVER}"),
            params![personal, over.to_string()],
            |row| row.get(0).map(count),
        ),
        None => Ok(0),
    };
    let all = db.query_row(
        "SELECT count(*) FROM report_results WHERE (personal <> '[]') = ?1",
        [personal],
        |row| row.get(0).map(count),
    )?;
    let already = over(Periods::of(policy).period(personal))?;
    Ok(Some(Impact::KeptReports {
        now: all.saturating_sub(already),
        over: over(chosen)?.saturating_sub(already),
    }))
}

/// The key of the patron's copy of their data: which results name them, and until when they
/// were read (lgpd.md, item 9).
pub(crate) const EXPORTED: &str = "SELECT d.name AS report, r.ran_on, r.personal AS fields,
            (SELECT group_concat(o.name, ', ') FROM report_deliveries v
             JOIN report_destinations o ON o.id = v.destination_id
             WHERE v.result_id = r.id AND v.state = 'sent') AS sent_to
     FROM report_result_patrons p
     JOIN report_results r ON r.id = p.result_id
     JOIN report_definitions d ON d.id = r.report_id
     WHERE p.patron_id = ?1 ORDER BY r.id";

impl KeptReports for ElzevirStore {
    fn read_whole(&self, operator: StaffId, filled: Filled<'_>) -> Result<Whole, KeepError> {
        let mut reader = self
            .readers()
            .export_reader()
            .map_err(|error| RunError::Unavailable(error.to_string()))?;
        whole(&mut reader, operator, filled)
    }

    fn keep_result(&self, operator: StaffId, keep: Keep) -> Result<ResultId, PreviewError> {
        let command = WriteCommand::KeepReportResult(operator, Box::new(keep));
        match self.change_reports(operator, command)? {
            WriteOutput::ReportResultKept(id) => Ok(ResultId(id)),
            _ => Err(PreviewError::Unavailable),
        }
    }

    fn kept_results(
        &self,
        operator: StaffId,
        report_id: i64,
        today: Date,
    ) -> Result<Vec<KeptResult>, ReportError> {
        self.readers()
            .read(|db| {
                let policy = crate::policy::circulation_policy(db, &self.circulation)?;
                list(db, operator, report_id, Periods::of(&policy), today)
            })
            .map_err(crate::reports::failed)
    }

    fn kept_page(
        &self,
        operator: StaffId,
        which: (i64, ResultId),
        today: Date,
        lines: (u64, u64),
    ) -> Result<KeptPage, OpenError> {
        let unavailable = |error: String| OpenError::Unavailable(error);
        let mut reader =
            (self.readers().export_reader()).map_err(|error| unavailable(error.to_string()))?;
        let policy = crate::policy::circulation_policy(&reader, &self.circulation)
            .map_err(|error| unavailable(error.to_string()))?;
        page(
            &mut reader,
            operator,
            which,
            Periods::of(&policy),
            today,
            lines,
        )
    }

    fn delete_result(
        &self,
        operator: StaffId,
        report_id: i64,
        result: ResultId,
    ) -> Result<(), PreviewError> {
        let command = WriteCommand::DeleteReportResult(operator, report_id, result);
        self.change_reports(operator, command).map(|_| ())
    }
}
