// SPDX-License-Identifier: GPL-3.0-or-later
//! How much the titles of a platform were used, on `SQLite`
//! (docs/specs/acquisitions/electronic-resources.md, section 9).

use elzevir_app::authority_duplicates::folded;
use elzevir_app::online_collection::platforms::PlatformId;
use elzevir_app::online_collection::usage::{
    CLEAN_SLICE, KeyedUsage, LoadState, MAX_MONTHS, USAGE_SLICE, UsageCommand, UsageCommandRefusal,
    UsageDone, UsageEnd, UsageHead, UsageLine, UsageLoad, UsageLoadId, UsagePage, UsageQuery,
    UsageYear, UsedMonth, UsedTitleId, UsedTitleSheet,
};
use elzevir_domain::acquisitions::counter::{Metric, Month, Release, UsedTitle};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::titles::{json, written};
use super::{Failed, count, count_at, day, refused, storage, word};
use crate::cached::CachedStatements as _;

/// A month as it is kept.
pub(super) fn kept_month(month: Month) -> String {
    format!("{:04}-{:02}", month.year, month.month)
}

fn kept_months(months: &[Month]) -> Result<String, Failed> {
    written(&months.iter().copied().map(kept_month).collect::<Vec<_>>())
}

pub(super) fn month(row: &Row<'_>, at: usize) -> rusqlite::Result<Month> {
    word(row, at, Month::read)
}

fn months(row: &Row<'_>, at: usize) -> rusqlite::Result<Vec<Month>> {
    let kept: Vec<String> = json(row, at)?;
    Ok(kept.iter().filter_map(|month| Month::read(month)).collect())
}

const fn release_name(release: Release) -> &'static str {
    match release {
        Release::Five => "5",
        Release::FiveOne => "5.1",
    }
}

fn release(name: &str) -> Option<Release> {
    [Release::Five, Release::FiveOne]
        .into_iter()
        .find(|one| release_name(*one) == name)
}

const LOAD: &str = "SELECT id, platform_id, file, report, release, institution, months, state,
        titles, problems, problem_count, sent_on
    FROM online_usage_loads";

fn load_row(row: &Row<'_>) -> rusqlite::Result<UsageLoad> {
    Ok(UsageLoad {
        id: UsageLoadId(row.get(0)?),
        head: UsageHead {
            platform: PlatformId(row.get(1)?),
            file: row.get(2)?,
            report: row.get(3)?,
            release: word(row, 4, release)?,
            institution: row.get(5)?,
            months: months(row, 6)?,
            on: day(row, 11)?.ok_or(rusqlite::Error::InvalidQuery)?,
        },
        state: word(row, 7, LoadState::named)?,
        titles: count_at(row, 8)?,
        replaces: Vec::new(),
        problems: json(row, 9)?,
        problem_count: count_at(row, 10)?,
    })
}

/// The last report sent for the platform, with the months it would replace (item 47).
pub(super) fn last_load(
    connection: &Connection,
    platform: PlatformId,
) -> rusqlite::Result<Option<UsageLoad>> {
    let load = connection
        .prepare_cached(&format!(
            "{LOAD} WHERE platform_id = ?1 AND state <> 'discarded' ORDER BY id DESC LIMIT 1"
        ))?
        .query_row([platform.0], load_row)
        .optional()?;
    let Some(mut load) = load else {
        return Ok(None);
    };
    if load.state == LoadState::Waiting {
        load.replaces = connection
            .prepare_cached(
                "SELECT m.month FROM online_usage_months m
                 WHERE m.platform_id = ?1 AND m.report = ?2
                   AND m.month IN (SELECT value FROM online_usage_loads l, json_each(l.months)
                                   WHERE l.id = ?3)
                 ORDER BY m.month",
            )?
            .query_map(params![platform.0, load.head.report, load.id.0], |row| {
                month(row, 0)
            })?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(Some(load))
}

/// The years there are of each report in use, the last year first (item 50).
pub(super) fn years(
    connection: &Connection,
    platform: PlatformId,
) -> rusqlite::Result<Vec<UsageYear>> {
    let mut years: Vec<UsageYear> = Vec::new();
    let mut statement = connection.prepare_cached(
        "SELECT report, month FROM online_usage_months WHERE platform_id = ?1
         ORDER BY substr(month, 1, 4) DESC, report, month",
    )?;
    let mut rows = statement.query([platform.0])?;
    while let Some(row) = rows.next()? {
        let report: String = row.get(0)?;
        let month = month(row, 1)?;
        match years.last_mut() {
            Some(last) if last.report == report && last.year == month.year => {
                last.months.push(month.month);
            }
            _ => years.push(UsageYear {
                report,
                year: month.year,
                months: vec![month.month],
                metrics: Vec::new(),
            }),
        }
    }
    let mut asked = connection.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM online_usage_months m
             JOIN online_usage u ON u.load_id = m.load_id AND u.month = m.month AND u.metric = ?4
             WHERE m.platform_id = ?1 AND m.report = ?2 AND m.month GLOB ?3)",
    )?;
    for year in &mut years {
        let of_year = format!("{:04}-*", year.year);
        for metric in Metric::ALL {
            if asked.query_row(
                params![platform.0, year.report, of_year, metric.name()],
                |row| row.get(0),
            )? {
                year.metrics.push(metric);
            }
        }
    }
    Ok(years)
}

fn title(row: &Row<'_>, from: usize) -> rusqlite::Result<UsedTitle> {
    Ok(UsedTitle {
        title: row.get(from)?,
        print_issn: row.get(from + 1)?,
        online_issn: row.get(from + 2)?,
        isbn: row.get(from + 3)?,
        vendor_id: row.get(from + 4)?,
    })
}

/// A page of the usage, the most used first (item 50).
pub(super) fn usage(
    connection: &Connection,
    platform: PlatformId,
    query: &UsageQuery,
) -> rusqlite::Result<UsagePage> {
    // Every word of the name, or the whole number: `instr` takes any character as it is.
    let words = serde_json::to_string(&folded(&query.words).split_whitespace().collect::<Vec<_>>())
        .unwrap_or_default();
    let number: String = query
        .words
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let of_year = format!("{:04}-*", query.year);
    let of_the_year = "SELECT u.title_id AS id, sum(u.uses) AS uses
         FROM online_usage_months m
         JOIN online_usage u ON u.load_id = m.load_id AND u.month = m.month AND u.metric = ?4
         JOIN online_usage_titles t ON t.id = u.title_id
         WHERE m.platform_id = ?1 AND m.report = ?2 AND m.month GLOB ?3
           AND (NOT EXISTS (SELECT 1 FROM json_each(?5) w WHERE instr(t.folded, w.value) = 0)
                OR (?6 <> '' AND ?6 IN (replace(upper(t.print_issn), '-', ''),
                                        replace(upper(t.online_issn), '-', ''),
                                        replace(upper(t.isbn), '-', ''))))
         GROUP BY u.title_id";
    let (total, uses) = connection
        .prepare_cached(&format!(
            "SELECT count(*), coalesce(sum(uses), 0) FROM ({of_the_year})"
        ))?
        .query_row(
            params![
                platform.0,
                query.report,
                of_year,
                query.metric.name(),
                words,
                number
            ],
            |row| Ok((count_at(row, 0)?, count_at(row, 1)?)),
        )?;
    let lines = connection
        .prepare_cached(&format!(
            "SELECT s.id, s.uses, t.title, t.print_issn, t.online_issn, t.isbn, t.vendor_id
             FROM ({of_the_year}) s JOIN online_usage_titles t ON t.id = s.id
             ORDER BY s.uses DESC, t.folded, t.id LIMIT ?7 OFFSET ?8"
        ))?
        .query_map(
            params![
                platform.0,
                query.report,
                of_year,
                query.metric.name(),
                words,
                number,
                i64::try_from(elzevir_app::online_collection::PAGE_SIZE).unwrap_or(i64::MAX),
                i64::try_from(query.offset).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok(UsageLine {
                    id: UsedTitleId(row.get(0)?),
                    uses: count_at(row, 1)?,
                    title: title(row, 2)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(UsagePage { total, uses, lines })
}

/// A title with all of its months in use (item 50).
pub(super) fn used_title(
    connection: &Connection,
    id: UsedTitleId,
) -> rusqlite::Result<Option<UsedTitleSheet>> {
    let kept = connection
        .query_row_cached(
            "SELECT platform_id, title, print_issn, online_issn, isbn, vendor_id
             FROM online_usage_titles WHERE id = ?1",
            [id.0],
            |row| Ok((PlatformId(row.get(0)?), title(row, 1)?)),
        )
        .optional()?;
    let Some((platform, title)) = kept else {
        return Ok(None);
    };
    let months = connection
        .prepare_cached(
            "SELECT m.report, u.metric, u.month, u.uses FROM online_usage u
             JOIN online_usage_months m ON m.load_id = u.load_id AND m.month = u.month
             WHERE u.title_id = ?1 ORDER BY m.report, u.metric, u.month",
        )?
        .query_map([id.0], |row| {
            Ok(UsedMonth {
                report: row.get(0)?,
                metric: word(row, 1, Metric::named)?,
                month: month(row, 2)?,
                uses: count_at(row, 3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(UsedTitleSheet {
        id,
        platform,
        title,
        months,
    }))
}

/// How many months of the platform are in use (item 52).
pub(super) fn months_in_use(
    connection: &Connection,
    platform: PlatformId,
) -> rusqlite::Result<u64> {
    count(
        connection,
        "SELECT count(*) FROM online_usage_months WHERE platform_id = ?1",
        platform.0,
    )
}

/// Applies one command inside the writer's transaction.
pub(super) fn apply(connection: &Connection, command: &UsageCommand) -> Result<UsageDone, Failed> {
    match command {
        UsageCommand::Begin(head) => begin(connection, head),
        UsageCommand::Read { load, usage, end } => read(connection, *load, usage, end.as_ref()),
        UsageCommand::Use { load } => put_to_use(connection, *load),
        UsageCommand::Discard { load } => {
            let load = at(connection, *load, &[LoadState::Reading, LoadState::Waiting])?;
            move_to(connection, load.id, LoadState::Discarded)?;
            Ok(finished(&load))
        }
        UsageCommand::Clean { platform } => clean(connection, *platform),
    }
}

/// Everything a command of the report had to do is done.
const fn finished(load: &UsageLoad) -> UsageDone {
    UsageDone {
        platform: load.head.platform,
        load: Some(load.id),
        is_finished: true,
    }
}

/// The report, when it is at one of `states`.
fn at(connection: &Connection, id: UsageLoadId, states: &[LoadState]) -> Result<UsageLoad, Failed> {
    let load = connection
        .prepare_cached(&format!("{LOAD} WHERE id = ?1"))
        .and_then(|mut statement| statement.query_row([id.0], load_row).optional())
        .map_err(storage)?
        .ok_or_else(|| refused(UsageCommandRefusal::UnknownLoad))?;
    if states.contains(&load.state) {
        Ok(load)
    } else {
        Err(refused(UsageCommandRefusal::NotNow(load.state)))
    }
}

fn move_to(connection: &Connection, id: UsageLoadId, state: LoadState) -> Result<(), Failed> {
    connection
        .execute_cached(
            "UPDATE online_usage_loads SET state = ?2 WHERE id = ?1",
            params![id.0, state.name()],
        )
        .map_err(storage)?;
    Ok(())
}

fn begin(connection: &Connection, head: &UsageHead) -> Result<UsageDone, Failed> {
    if head.months.is_empty() || head.months.len() > MAX_MONTHS {
        return Err(refused(UsageCommandRefusal::TooMany));
    }
    let found = count(
        connection,
        "SELECT count(*) FROM online_platforms WHERE id = ?1",
        head.platform.0,
    )
    .map_err(storage)?;
    if found == 0 {
        return Err(refused(UsageCommandRefusal::UnknownPlatform));
    }
    // One that nobody used gives its place; what entered of it is cleaned afterwards.
    connection
        .execute_cached(
            "UPDATE online_usage_loads SET state = 'discarded'
             WHERE platform_id = ?1 AND state IN ('reading', 'waiting')",
            [head.platform.0],
        )
        .map_err(storage)?;
    connection
        .execute_cached(
            "INSERT INTO online_usage_loads
                 (platform_id, file, report, release, institution, months, state, problems,
                  problem_count, sent_on)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'reading', '[]', 0, ?7)",
            params![
                head.platform.0,
                head.file,
                head.report,
                release_name(head.release),
                head.institution,
                kept_months(&head.months)?,
                head.on.to_string()
            ],
        )
        .map_err(storage)?;
    Ok(UsageDone {
        platform: head.platform,
        load: Some(UsageLoadId(connection.last_insert_rowid())),
        is_finished: false,
    })
}

/// Takes titles of the report. A month that the report does not cover is not kept, so that
/// what is in use is always of a month that somebody saw.
fn read(
    connection: &Connection,
    id: UsageLoadId,
    usage: &[KeyedUsage],
    end: Option<&UsageEnd>,
) -> Result<UsageDone, Failed> {
    if usage.len() > USAGE_SLICE {
        return Err(refused(UsageCommandRefusal::TooMany));
    }
    let load = at(connection, id, &[LoadState::Reading])?;
    for one in usage {
        let title = keep_title(connection, load.head.platform, one)?;
        for (month, uses) in &one.months {
            if !load.head.months.contains(month) || *uses == 0 {
                continue;
            }
            connection
                .execute_cached(
                    "INSERT INTO online_usage (load_id, month, metric, title_id, uses)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT DO UPDATE SET uses = uses + excluded.uses",
                    params![
                        id.0,
                        kept_month(*month),
                        one.metric.name(),
                        title,
                        i64::try_from(*uses).unwrap_or(i64::MAX)
                    ],
                )
                .map_err(storage)?;
        }
    }
    if let Some(end) = end {
        connection
            .execute_cached(
                "UPDATE online_usage_loads
                 SET state = 'waiting', problems = ?2, problem_count = ?3,
                     titles = (SELECT count(DISTINCT title_id) FROM online_usage
                               WHERE load_id = ?1)
                 WHERE id = ?1",
                params![
                    id.0,
                    written(&end.problems)?,
                    i64::try_from(end.problem_count).unwrap_or(i64::MAX)
                ],
            )
            .map_err(storage)?;
    }
    Ok(UsageDone {
        is_finished: end.is_some(),
        ..finished(&load)
    })
}

/// The number of the title on the platform, with what the last report says of it.
fn keep_title(
    connection: &Connection,
    platform: PlatformId,
    one: &KeyedUsage,
) -> Result<i64, Failed> {
    connection
        .query_row_cached(
            "INSERT INTO online_usage_titles
                 (platform_id, key, folded, title, print_issn, online_issn, isbn, vendor_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (platform_id, key) DO UPDATE SET
                 folded = excluded.folded, title = excluded.title,
                 print_issn = excluded.print_issn, online_issn = excluded.online_issn,
                 isbn = excluded.isbn, vendor_id = excluded.vendor_id
             RETURNING id",
            params![
                platform.0,
                one.key,
                folded(&one.title.title),
                one.title.title,
                one.title.print_issn,
                one.title.online_issn,
                one.title.isbn,
                one.title.vendor_id
            ],
            |row| row.get(0),
        )
        .map_err(storage)
}

/// Gives the months of the report to it, whoever had them (item 48).
fn put_to_use(connection: &Connection, id: UsageLoadId) -> Result<UsageDone, Failed> {
    let load = at(connection, id, &[LoadState::Waiting])?;
    for month in &load.head.months {
        connection
            .execute_cached(
                "INSERT INTO online_usage_months (platform_id, report, month, load_id)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (platform_id, report, month)
                     DO UPDATE SET load_id = excluded.load_id",
                params![
                    load.head.platform.0,
                    load.head.report,
                    kept_month(*month),
                    id.0
                ],
            )
            .map_err(storage)?;
    }
    move_to(connection, id, LoadState::Used)?;
    Ok(finished(&load))
}

/// Deletes numbers that no month has any more, and then the reports left with none
/// (item 49).
fn clean(connection: &Connection, platform: PlatformId) -> Result<UsageDone, Failed> {
    let done = |is_finished| UsageDone {
        platform,
        load: None,
        is_finished,
    };
    let left: Option<(i64, String)> = connection
        .query_row_cached(
            "SELECT l.id, each.value FROM online_usage_loads l, json_each(l.months) each
             WHERE l.platform_id = ?1 AND l.state IN ('used', 'discarded')
               AND NOT EXISTS (SELECT 1 FROM online_usage_months m
                               WHERE m.load_id = l.id AND m.month = each.value)
               AND EXISTS (SELECT 1 FROM online_usage u
                           WHERE u.load_id = l.id AND u.month = each.value)
             LIMIT 1",
            [platform.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    if let Some((load, month)) = left {
        connection
            .execute_cached(
                "DELETE FROM online_usage WHERE (load_id, month, metric, title_id) IN
                     (SELECT load_id, month, metric, title_id FROM online_usage
                      WHERE load_id = ?1 AND month = ?2 LIMIT ?3)",
                params![load, month, i64::try_from(CLEAN_SLICE).unwrap_or(i64::MAX)],
            )
            .map_err(storage)?;
        return Ok(done(false));
    }
    connection
        .execute_cached(
            "DELETE FROM online_usage_loads
             WHERE platform_id = ?1 AND state IN ('used', 'discarded')
               AND NOT EXISTS (SELECT 1 FROM online_usage_months m
                               WHERE m.load_id = online_usage_loads.id)",
            [platform.0],
        )
        .map_err(storage)?;
    Ok(done(true))
}
