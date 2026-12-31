// SPDX-License-Identifier: GPL-3.0-or-later
//! The repositories to harvest and each harvest of them, on SQLite
//! (docs/specs/catalog/oai-harvesting.md, section 3).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::harvest_sources::{
    AuthorityThere, BATCHES_ASKED, DELETED_SHOWN, DailyOperator, DailyResults, DeletedThere,
    HarvestCounts, HarvestEnd, HarvestMail, HarvestProblem, HarvestRun, HarvestRunId,
    HarvestSource, HarvestSourceCommand, HarvestSourceError, HarvestSourceFields, HarvestSourceId,
    HarvestSourceRefusal, HarvestSources, HarvestState, Holds, MAX_SOURCES, RUNS_SHOWN, SeenRecord,
};
use elzevir_app::import::harvest::ChangedThere;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Applied<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: HarvestSourceRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::HarvestSources(refusal))
}

/// Adds the columns of the daily harvest and of the authorities (oai-harvesting.md,
/// sections 4 and 5), when they are not there yet.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    let there = connection
        .prepare("SELECT 1 FROM pragma_table_info('harvest_sources') WHERE name = 'daily_by'")?
        .exists([])?;
    if there {
        return Ok(());
    }
    connection.execute_batch(include_str!("harvest_columns.sql"))
}

/// Applies a change of the repositories or of a harvest.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &HarvestSourceCommand) -> Applied<WriteOutput> {
    let connection = tx.connection();
    let source = match command {
        HarvestSourceCommand::Add(fields) => add(connection, tx.actor(), fields)?,
        HarvestSourceCommand::Change {
            source,
            row_version,
            fields,
        } => {
            change(connection, tx.actor(), (*source, *row_version), fields)?;
            *source
        }
        HarvestSourceCommand::Delete {
            source,
            row_version,
            ..
        } => {
            current(connection, *source, Some(*row_version))?;
            run(
                connection,
                "DELETE FROM harvest_sources WHERE id = ?1",
                [source.0],
            )?;
            *source
        }
        HarvestSourceCommand::Start {
            source,
            from,
            again,
            at,
            ..
        } => {
            // Only an account has batches.
            let operator = tx
                .actor()
                .ok_or_else(|| refused(HarvestSourceRefusal::Nothing))?;
            start(connection, *source, operator, (*from, *again, false), *at)?;
            *source
        }
        HarvestSourceCommand::Daily { source, from, at } => {
            daily(connection, *source, *from, *at)?;
            *source
        }
        HarvestSourceCommand::Stop { source, at, .. } => {
            let stopped = run(
                connection,
                "UPDATE harvest_runs SET state = 'stopped', ended_at = ?2
                 WHERE source_id = ?1 AND state IN ('waiting', 'running')",
                params![source.0, at.to_string()],
            )?;
            some(stopped)?;
            *source
        }
        HarvestSourceCommand::Keep {
            source, identifier, ..
        } => {
            let kept = run(
                connection,
                "UPDATE harvest_records SET kept = 1
                 WHERE source_id = ?1 AND identifier = ?2
                       AND (deleted_at IS NOT NULL OR changed_at IS NOT NULL)",
                params![source.0, identifier],
            )?;
            some(kept)?;
            *source
        }
        HarvestSourceCommand::Progress {
            run: going,
            pages,
            records,
        } => progress(connection, *going, (*pages, *records))?,
        HarvestSourceCommand::Seen {
            run: going,
            records,
            at,
        } => {
            let source = open_run(connection, *going)?;
            keep_seen(connection, source, records, *at).map_err(StoreError::from)?;
            source
        }
        HarvestSourceCommand::End { end, at } => finish(connection, end, *at)?,
        HarvestSourceCommand::Told { run: ended, mail } => {
            let told = run(
                connection,
                "UPDATE harvest_runs SET mail = ?2 WHERE id = ?1",
                params![ended.0, mail.as_str()],
            )?;
            some(told)?;
            run_source(connection, *ended)?
        }
    };
    Ok(WriteOutput::HarvestSources(source))
}

/// How far a harvest is, and the repository it is of.
fn progress(
    connection: &Connection,
    going: HarvestRunId,
    (pages, brought): (usize, usize),
) -> Applied<HarvestSourceId> {
    let source = open_run(connection, going)?;
    let counts = HarvestCounts {
        pages,
        brought,
        ..HarvestCounts::default()
    };
    run(
        connection,
        "UPDATE harvest_runs SET state = 'running', counts = ?2 WHERE id = ?1",
        params![going.0, json(&counts)?],
    )?;
    Ok(source)
}

fn run(connection: &Connection, sql: &str, values: impl rusqlite::Params) -> Applied<usize> {
    Ok(connection.execute(sql, values).map_err(StoreError::from)?)
}

/// Refuses a change that found nothing to change.
fn some(changed: usize) -> Applied<()> {
    if changed == 0 {
        return Err(refused(HarvestSourceRefusal::Nothing));
    }
    Ok(())
}

fn json(value: &impl serde::Serialize) -> Applied<String> {
    serde_json::to_string(value).map_err(|error| StoreError::Sqlite(error.to_string()).into())
}

fn add(
    connection: &Connection,
    actor: Option<i64>,
    fields: &HarvestSourceFields,
) -> Applied<HarvestSourceId> {
    let fields = fields.checked().map_err(refused)?;
    let kept: i64 = connection
        .query_row("SELECT count(*) FROM harvest_sources", [], |row| row.get(0))
        .map_err(StoreError::from)?;
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_SOURCES) {
        return Err(refused(HarvestSourceRefusal::TooMany));
    }
    free(connection, &fields.name, None)?;
    run(
        connection,
        "INSERT INTO harvest_sources
             (name, address, format, set_spec, own_network, paused, report_to, daily_by, holds)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            fields.name,
            fields.address,
            fields.format,
            fields.set,
            fields.own_network,
            fields.paused,
            fields.report_to,
            actor.filter(|_| fields.daily),
            fields.holds.as_str()
        ],
    )?;
    Ok(HarvestSourceId(connection.last_insert_rowid()))
}

fn change(
    connection: &Connection,
    actor: Option<i64>,
    (source, row_version): (HarvestSourceId, i64),
    fields: &HarvestSourceFields,
) -> Applied<()> {
    let fields = fields.checked().map_err(refused)?;
    let before = current(connection, source, Some(row_version))?;
    if has_open(connection, source)? {
        return Err(refused(HarvestSourceRefusal::GoingOn));
    }
    free(connection, &fields.name, Some(source))?;
    let asks = |fields: &HarvestSourceFields| {
        (
            fields.address.clone(),
            fields.format.clone(),
            fields.set.clone(),
            fields.holds,
        )
    };
    if asks(&before) != asks(&fields) {
        // What the new question brings never came: the next harvest is of everything.
        run(
            connection,
            "UPDATE harvest_sources
             SET counted_after = coalesce((SELECT max(id) FROM harvest_runs WHERE source_id = ?1), 0)
             WHERE id = ?1",
            [source.0],
        )?;
    }
    run(
        connection,
        "UPDATE harvest_sources SET name = ?2, address = ?3, format = ?4, set_spec = ?5,
                own_network = ?6, paused = ?7, report_to = ?8,
                -- Whoever turns it on is the one the batches are of, until it is turned off.
                daily_by = CASE WHEN ?9 THEN coalesce(daily_by, ?10) END, holds = ?11,
                row_version = row_version + 1
         WHERE id = ?1",
        params![
            source.0,
            fields.name,
            fields.address,
            fields.format,
            fields.set,
            fields.own_network,
            fields.paused,
            fields.report_to,
            fields.daily,
            actor,
            fields.holds.as_str()
        ],
    )?;
    Ok(())
}

/// The columns [`source_of`] reads of the repository `s`, before the time of its last harvest.
const SOURCE: &str = "s.id, s.name, s.address, s.format, s.set_spec, s.own_network, s.paused,
    s.row_version, s.report_to, s.daily_by,
    (SELECT login FROM staff_accounts WHERE id = s.daily_by), s.holds";

/// What is kept of `source`, when it still is at `row_version`.
fn current(
    connection: &Connection,
    source: HarvestSourceId,
    row_version: Option<i64>,
) -> Applied<HarvestSourceFields> {
    let found = connection
        .query_row(
            &format!("SELECT {SOURCE}, NULL FROM harvest_sources s WHERE id = ?1"),
            [source.0],
            source_of,
        )
        .optional()
        .map_err(StoreError::from)?
        .ok_or_else(|| refused(HarvestSourceRefusal::Unknown))?;
    if row_version.is_some_and(|version| version != found.row_version) {
        return Err(refused(HarvestSourceRefusal::Stale));
    }
    Ok(found.fields)
}

/// Refuses a name that a repository other than `except` has.
fn free(connection: &Connection, name: &str, except: Option<HarvestSourceId>) -> Applied<()> {
    let taken: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM harvest_sources WHERE name = ?1 AND id IS NOT ?2)",
            params![name, except.map(|source| source.0)],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if taken {
        return Err(refused(HarvestSourceRefusal::NameTaken));
    }
    Ok(())
}

fn has_open(connection: &Connection, source: HarvestSourceId) -> Applied<bool> {
    Ok(connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM harvest_runs
                            WHERE source_id = ?1 AND state IN ('waiting', 'running'))",
            [source.0],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?)
}

fn start(
    connection: &Connection,
    source: HarvestSourceId,
    operator: i64,
    (from, again, automatic): (Option<Date>, bool, bool),
    at: Timestamp,
) -> Applied<()> {
    if current(connection, source, None)?.paused {
        return Err(refused(HarvestSourceRefusal::Paused));
    }
    if has_open(connection, source)? {
        return Err(refused(HarvestSourceRefusal::GoingOn));
    }
    run(
        connection,
        "INSERT INTO harvest_runs
             (source_id, operator, asked_at, from_day, again, state, counts, refused, automatic,
              holds, mail)
         VALUES (?1, ?2, ?3, ?4, ?5, 'waiting', ?6, '[]', ?7,
                 (SELECT holds FROM harvest_sources WHERE id = ?1),
                 CASE WHEN ?7 AND EXISTS (SELECT 1 FROM harvest_sources
                                          WHERE id = ?1 AND report_to IS NOT NULL)
                      THEN 'waiting' END)",
        params![
            source.0,
            operator,
            at.to_string(),
            from.map(|day| day.to_string()),
            again,
            json(&HarvestCounts::default())?,
            automatic
        ],
    )?;
    Ok(())
}

/// Asks for the daily harvest of `source`. When the account it is of may no longer import,
/// the harvest fails at once, so that its page and the message say it.
fn daily(
    connection: &Connection,
    source: HarvestSourceId,
    from: Option<Date>,
    at: Timestamp,
) -> Applied<()> {
    let operator: i64 = connection
        .query_row(
            "SELECT daily_by FROM harvest_sources WHERE id = ?1",
            [source.0],
            |row| row.get::<_, Option<i64>>(0),
        )
        .optional()
        .map_err(StoreError::from)?
        .flatten()
        .ok_or_else(|| refused(HarvestSourceRefusal::Nothing))?;
    start(connection, source, operator, (from, false, true), at)?;
    if imports(connection, operator)? {
        return Ok(());
    }
    run(
        connection,
        "UPDATE harvest_runs SET state = 'failed', ended_at = ?2, problem = ?3
         WHERE source_id = ?1 AND state = 'waiting'",
        params![source.0, at.to_string(), json(&HarvestProblem::Operator)?],
    )?;
    Ok(())
}

/// Whether the account may import, as it must to have a batch.
fn imports(connection: &Connection, operator: i64) -> Applied<bool> {
    Ok(connection
        .query_row(
            "SELECT count(*) = 2 FROM staff_permissions p JOIN staff_accounts a ON a.id = p.staff_id
             WHERE a.id = ?1 AND p.permission IN ('cataloguing', 'staff_interface')",
            [operator],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?)
}

fn run_source(connection: &Connection, ended: HarvestRunId) -> Applied<HarvestSourceId> {
    Ok(connection
        .query_row(
            "SELECT source_id FROM harvest_runs WHERE id = ?1",
            [ended.0],
            |row| row.get(0).map(HarvestSourceId),
        )
        .map_err(StoreError::from)?)
}

/// The repository of a harvest that has not ended.
fn open_run(connection: &Connection, going: HarvestRunId) -> Applied<HarvestSourceId> {
    connection
        .query_row(
            "SELECT source_id FROM harvest_runs WHERE id = ?1 AND state IN ('waiting', 'running')",
            [going.0],
            |row| row.get(0).map(HarvestSourceId),
        )
        .optional()
        .map_err(StoreError::from)?
        .ok_or_else(|| refused(HarvestSourceRefusal::Nothing))
}

/// Keeps the number of what came, which is there again if it was deleted, and the word of
/// what the repository deleted. A record that never came from it has nothing to keep.
fn keep_seen(
    connection: &Connection,
    source: HarvestSourceId,
    records: &[SeenRecord],
    at: Timestamp,
) -> rusqlite::Result<()> {
    let mut came = connection.prepare_cached(
        "INSERT INTO harvest_records (source_id, identifier, number, agency)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (source_id, identifier) DO UPDATE
             SET number = excluded.number, agency = excluded.agency, deleted_at = NULL, kept = 0,
                 changed_at = NULL, changed_to = NULL, changed_said = NULL
             WHERE number <> excluded.number OR agency <> excluded.agency
                   OR deleted_at IS NOT NULL OR changed_at IS NOT NULL",
    )?;
    // What a person looked at stays looked at until it changes again.
    let mut changed = connection.prepare_cached(
        "INSERT INTO harvest_records
             (source_id, identifier, number, agency, changed_at, changed_to, changed_said)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (source_id, identifier) DO UPDATE
             SET number = excluded.number, agency = excluded.agency, deleted_at = NULL, kept = 0,
                 changed_at = excluded.changed_at, changed_to = excluded.changed_to,
                 changed_said = excluded.changed_said
             WHERE changed_said IS NOT excluded.changed_said OR deleted_at IS NOT NULL",
    )?;
    let mut deleted = connection.prepare_cached(
        "UPDATE harvest_records SET deleted_at = ?3
         WHERE source_id = ?1 AND identifier = ?2 AND deleted_at IS NULL",
    )?;
    for record in records {
        match record {
            SeenRecord::Numbered(numbered) => came.execute(params![
                source.0,
                numbered.identifier,
                numbered.number,
                numbered.agency
            ])?,
            SeenRecord::Deleted(identifier) => {
                deleted.execute(params![source.0, identifier, at.to_string()])?
            }
            SeenRecord::Changed(ChangedThere {
                numbered,
                heading,
                said,
            }) => changed.execute(params![
                source.0,
                numbered.identifier,
                numbered.number,
                numbered.agency,
                at.to_string(),
                heading,
                said
            ])?,
        };
    }
    Ok(())
}

fn finish(connection: &Connection, end: &HarvestEnd, at: Timestamp) -> Applied<HarvestSourceId> {
    let source = open_run(connection, end.run)?;
    let state = if end.problem.is_some() {
        HarvestState::Failed
    } else {
        HarvestState::Done
    };
    run(
        connection,
        "UPDATE harvest_runs SET state = ?2, ended_at = ?3, counts = ?4, refused = ?5, batch = ?6,
                problem = ?7, files = ?8
         WHERE id = ?1",
        params![
            end.run.0,
            state.as_str(),
            at.to_string(),
            json(&end.counts)?,
            json(&end.refused)?,
            end.batch,
            end.problem.as_ref().map(json).transpose()?,
            json(&end.files)?
        ],
    )?;
    Ok(source)
}

fn source_of(row: &Row<'_>) -> rusqlite::Result<HarvestSource> {
    let daily_by: Option<i64> = row.get(9)?;
    Ok(HarvestSource {
        id: HarvestSourceId(row.get(0)?),
        fields: HarvestSourceFields {
            name: row.get(1)?,
            address: row.get(2)?,
            holds: Holds::from_name(&row.get::<_, String>(11)?),
            format: row.get(3)?,
            set: row.get(4)?,
            own_network: row.get(5)?,
            paused: row.get(6)?,
            daily: daily_by.is_some(),
            report_to: row.get(8)?,
        },
        row_version: row.get(7)?,
        last_done: parsed(row, 12)?,
        daily_by: daily_by
            .map(|id| {
                Ok::<_, rusqlite::Error>(DailyOperator {
                    id: StaffId(id),
                    login: row.get(10)?,
                })
            })
            .transpose()?,
    })
}

/// A value kept as text that has its own form.
fn parsed<T: std::str::FromStr>(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<T>>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    let text: Option<String> = row.get(column)?;
    text.map(|text| text.parse().map_err(|error| unread(column, error)))
        .transpose()
}

fn unread(column: usize, error: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(error))
}

const RUNS: &str =
    "SELECT r.id, r.source_id, r.operator, a.login, r.asked_at, r.from_day, r.again, r.state,
            r.ended_at, r.counts, r.refused, r.batch, r.problem, r.automatic, r.mail, r.holds
     FROM harvest_runs r LEFT JOIN staff_accounts a ON a.id = r.operator";

fn run_of(row: &Row<'_>) -> rusqlite::Result<HarvestRun> {
    let state: String = row.get(7)?;
    let (counts, refused): (String, String) = (row.get(9)?, row.get(10)?);
    Ok(HarvestRun {
        id: HarvestRunId(row.get(0)?),
        source: HarvestSourceId(row.get(1)?),
        operator: StaffId(row.get(2)?),
        login: row.get(3)?,
        asked: parsed(row, 4)?.unwrap_or(Timestamp::UNIX_EPOCH),
        from: parsed(row, 5)?,
        again: row.get(6)?,
        holds: Holds::from_name(&row.get::<_, String>(15)?),
        // The table refuses any other name.
        state: HarvestState::from_name(&state).unwrap_or(HarvestState::Failed),
        ended: parsed(row, 8)?,
        counts: serde_json::from_str(&counts).map_err(|error| unread(9, error))?,
        refused: serde_json::from_str(&refused).map_err(|error| unread(10, error))?,
        batch: row.get(11)?,
        problem: row
            .get::<_, Option<String>>(12)?
            .map(|problem| serde_json::from_str(&problem).map_err(|error| unread(12, error)))
            .transpose()?,
        automatic: row.get(13)?,
        mail: row
            .get::<_, Option<String>>(14)?
            .and_then(|mail| HarvestMail::from_name(&mail)),
    })
}

/// The Instances of the records that `?1` deleted and nobody chose to keep.
const DELETED: &str = "FROM harvest_records h
     JOIN control_numbers n ON n.number = h.number AND n.agency = h.agency
     JOIN instances i ON i.id = n.instance_id
     WHERE h.source_id = ?1 AND h.deleted_at IS NOT NULL AND h.kept = 0";

fn deleted(
    connection: &Connection,
    source: HarvestSourceId,
) -> rusqlite::Result<(Vec<DeletedThere>, usize)> {
    let total: i64 =
        connection.query_row(&format!("SELECT count(*) {DELETED}"), [source.0], |row| {
            row.get(0)
        })?;
    let shown = connection
        .prepare_cached(&format!(
            "SELECT h.identifier, i.id, i.title, h.deleted_at,
                    (SELECT count(*) FROM items WHERE instance_id = i.id)
             {DELETED} ORDER BY i.title, i.id LIMIT ?2"
        ))?
        .query_map(params![source.0, limit(DELETED_SHOWN)], |row| {
            Ok(DeletedThere {
                identifier: row.get(0)?,
                instance: InstanceId(row.get(1)?),
                title: row.get(2)?,
                since: parsed(row, 3)?.unwrap_or(Timestamp::UNIX_EPOCH),
                copies: usize::try_from(row.get::<_, i64>(4)?).unwrap_or_default(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok((shown, usize::try_from(total).unwrap_or_default()))
}

/// The authorities that came from `?2` and that `?1` changed or deleted, and nobody looked at.
const AUTHORITIES: &str = "FROM harvest_records h
     JOIN authority_nodes n ON n.origin = ?2 AND n.agency = h.agency AND n.external_id = h.number
     JOIN subjects s ON s.id = n.subject_id
     WHERE h.source_id = ?1 AND h.kept = 0
           AND (h.deleted_at IS NOT NULL OR h.changed_at IS NOT NULL)";

fn authorities_there(
    connection: &Connection,
    source: HarvestSourceId,
    origin: &str,
) -> rusqlite::Result<(Vec<AuthorityThere>, usize)> {
    let total: i64 = connection.query_row(
        &format!("SELECT count(*) {AUTHORITIES}"),
        params![source.0, origin],
        |row| row.get(0),
    )?;
    let shown = connection
        .prepare_cached(&format!(
            "SELECT h.identifier, s.heading, n.agent_id IS NOT NULL,
                    CASE WHEN h.deleted_at IS NULL THEN h.changed_to END,
                    (SELECT count(*) FROM (
                         SELECT work_id FROM contributions WHERE agent_id = n.agent_id
                         UNION SELECT work_id FROM work_subjects WHERE subject_id = n.subject_id)),
                    coalesce(h.deleted_at, h.changed_at)
             {AUTHORITIES} ORDER BY s.heading, n.id LIMIT ?3"
        ))?
        .query_map(params![source.0, origin, limit(DELETED_SHOWN)], |row| {
            Ok(AuthorityThere {
                identifier: row.get(0)?,
                heading: row.get(1)?,
                agent: row.get(2)?,
                there: row.get(3)?,
                works: usize::try_from(row.get::<_, i64>(4)?).unwrap_or_default(),
                since: parsed(row, 5)?.unwrap_or(Timestamp::UNIX_EPOCH),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok((shown, usize::try_from(total).unwrap_or_default()))
}

fn daily_results(connection: &Connection, operator: StaffId) -> rusqlite::Result<DailyResults> {
    // A batch of authorities stays open after it is confirmed, so its files say it.
    let batches = |holds: Holds| {
        connection
            .prepare_cached(
                "SELECT batch FROM harvest_runs r
                 WHERE operator = ?1 AND automatic = 1 AND batch IS NOT NULL AND holds = ?3
                       AND (holds = 'records' OR EXISTS (
                           SELECT 1 FROM json_each(r.files) f
                           WHERE f.value NOT IN (SELECT sha256 FROM authority_documents)))
                 ORDER BY id DESC LIMIT ?2",
            )?
            .query_map(
                params![operator.0, limit(BATCHES_ASKED), holds.as_str()],
                |row| row.get(0),
            )?
            .collect::<rusqlite::Result<_>>()
    };
    let failed: i64 = connection
        .prepare_cached(
            "SELECT count(*) FROM harvest_sources s
             JOIN harvest_runs r ON r.id = (SELECT max(id) FROM harvest_runs WHERE source_id = s.id)
             WHERE s.daily_by = ?1 AND s.paused = 0 AND r.automatic = 1 AND r.state = 'failed'",
        )?
        .query_row([operator.0], |row| row.get(0))?;
    Ok(DailyResults {
        batches: batches(Holds::Records)?,
        authorities: batches(Holds::Authorities)?,
        failed: usize::try_from(failed).unwrap_or_default(),
    })
}

fn limit(shown: usize) -> i64 {
    i64::try_from(shown).unwrap_or(i64::MAX)
}

fn unavailable(error: impl std::fmt::Display) -> HarvestSourceError {
    HarvestSourceError::Unavailable(error.to_string())
}

impl HarvestSources for ElzevirStore {
    fn harvest_sources(&self) -> Result<Vec<HarvestSource>, HarvestSourceError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(&format!(
                    "SELECT {SOURCE},
                            (SELECT asked_at FROM harvest_runs
                             WHERE source_id = s.id AND state = 'done' AND id > s.counted_after
                             ORDER BY id DESC LIMIT 1)
                     FROM harvest_sources s ORDER BY name"
                ))?
                .query_map([], source_of)?
                .collect::<rusqlite::Result<_>>()
            })
            .map_err(unavailable)
    }

    fn harvest_runs(&self, source: HarvestSourceId) -> Result<Vec<HarvestRun>, HarvestSourceError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(&format!(
                    "{RUNS} WHERE r.source_id = ?1 ORDER BY r.id DESC LIMIT ?2"
                ))?
                .query_map(params![source.0, limit(RUNS_SHOWN)], run_of)?
                .collect::<rusqlite::Result<_>>()
            })
            .map_err(unavailable)
    }

    fn open_harvest(&self) -> Result<Option<HarvestRun>, HarvestSourceError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(&format!(
                    "{RUNS} WHERE r.state IN ('waiting', 'running') ORDER BY r.id LIMIT 1"
                ))?
                .query_row([], run_of)
                .optional()
            })
            .map_err(unavailable)
    }

    fn harvest_to_tell(&self) -> Result<Option<HarvestRun>, HarvestSourceError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(&format!(
                    "{RUNS} WHERE r.mail = 'waiting' AND r.state NOT IN ('waiting', 'running')
                     ORDER BY r.id LIMIT 1"
                ))?
                .query_row([], run_of)
                .optional()
            })
            .map_err(unavailable)
    }

    fn daily_results(&self, operator: StaffId) -> Result<DailyResults, HarvestSourceError> {
        self.readers()
            .read(|c| daily_results(c, operator))
            .map_err(unavailable)
    }

    fn deleted_there(
        &self,
        source: HarvestSourceId,
    ) -> Result<(Vec<DeletedThere>, usize), HarvestSourceError> {
        self.readers()
            .read(|c| deleted(c, source))
            .map_err(unavailable)
    }

    fn authorities_there(
        &self,
        source: HarvestSourceId,
        origin: &str,
    ) -> Result<(Vec<AuthorityThere>, usize), HarvestSourceError> {
        self.readers()
            .read(|c| authorities_there(c, source, origin))
            .map_err(unavailable)
    }

    fn record_numbered(
        &self,
        number: &str,
        agency: &str,
    ) -> Result<Option<Vec<u8>>, HarvestSourceError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(
                    "SELECT s.record FROM control_numbers n
                     JOIN source_records s ON s.instance_id = n.instance_id
                     WHERE n.number = ?1 AND n.agency = ?2 LIMIT 1",
                )?
                .query_row(params![number, agency], |row| row.get(0))
                .optional()
            })
            .map_err(unavailable)
    }

    fn change_harvest(
        &self,
        actor: Option<StaffId>,
        command: HarvestSourceCommand,
    ) -> Result<HarvestSourceId, HarvestSourceError> {
        let command = WriteCommand::HarvestSources(command);
        let pending = match actor {
            Some(actor) => self.submit_as(actor.0, command),
            None => self.submit(command),
        }
        .map_err(|error| match error {
            SubmitError::Busy => HarvestSourceError::Busy,
            SubmitError::Closed => unavailable(error),
        })?;
        match pending.wait() {
            Ok(WriteOutput::HarvestSources(source)) => Ok(source),
            Ok(_) => Err(unavailable("another command answered")),
            Err(CommandFailed::Rejected(WriteRefusal::HarvestSources(refusal))) => {
                Err(refusal.into())
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(HarvestSourceError::Denied)
            }
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
