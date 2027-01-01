// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of titles of a package, and the file it comes from, on `SQLite`
//! (docs/specs/acquisitions/electronic-resources.md, section 7).

use elzevir_app::authority_duplicates::folded;
use elzevir_app::online_collection::packages::PackageId;
use elzevir_app::online_collection::titles::{
    Fate, FileEnd, KeyedTitle, ListId, ListSample, ListState, LoadedList, PackageTitle, SHOWN,
    SLICE, Tie, TitleCommand, TitleCounts, TitleFilter, TitleId, TitlePage, TitleQuery, TitlesDone,
    TitlesRefusal, asks_again, number_key,
};
use elzevir_domain::acquisitions::kbart::ListedTitle;
use elzevir_domain::catalog::InstanceId;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, Row, params};
use serde::de::DeserializeOwned;

use super::{Failed, count, count_at, day, refused, storage, word};
use crate::cached::CachedStatements as _;

/// How many Instances with one number the page of a title offers.
const CANDIDATES: i64 = 20;
/// Two Instances with one number are already a doubt.
const TWO: i64 = 2;

/// The value kept as JSON in the column `at`.
pub(super) fn json<T: DeserializeOwned>(row: &Row<'_>, at: usize) -> rusqlite::Result<T> {
    let stored: String = row.get(at)?;
    serde_json::from_str(&stored)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(at, Type::Text, error.into()))
}

/// The value as JSON.
pub(super) fn written(value: &impl serde::Serialize) -> Result<String, Failed> {
    serde_json::to_string(value)
        .map_err(|error| storage(rusqlite::Error::ToSqlConversionFailure(error.into())))
}

const LIST: &str = "SELECT id, package_id, file, state, total, new, changed, same, gone,
        problems, problem_count, sent_on
    FROM online_title_lists";

fn list_row(row: &Row<'_>) -> rusqlite::Result<LoadedList> {
    Ok(LoadedList {
        id: ListId(row.get(0)?),
        package: PackageId(row.get(1)?),
        file: row.get(2)?,
        state: word(row, 3, ListState::named)?,
        total: count_at(row, 4)?,
        new: count_at(row, 5)?,
        changed: count_at(row, 6)?,
        same: count_at(row, 7)?,
        gone: count_at(row, 8)?,
        problems: json(row, 9)?,
        problem_count: count_at(row, 10)?,
        on: day(row, 11)?.ok_or(rusqlite::Error::InvalidQuery)?,
    })
}

/// The file of this number.
pub(super) fn list(connection: &Connection, id: ListId) -> rusqlite::Result<Option<LoadedList>> {
    connection
        .prepare_cached(&format!("{LIST} WHERE id = ?1"))?
        .query_row([id.0], list_row)
        .optional()
}

/// The last file of the package.
pub(super) fn last_list(
    connection: &Connection,
    package: PackageId,
) -> rusqlite::Result<Option<LoadedList>> {
    connection
        .prepare_cached(&format!(
            "{LIST} WHERE package_id = ?1 ORDER BY id DESC LIMIT 1"
        ))?
        .query_row([package.0], list_row)
        .optional()
}

/// The titles of the package that are there and not in the file.
const GONE: &str = "FROM online_titles t
    WHERE t.package_id = ?1 AND t.left_on IS NULL
      AND NOT EXISTS (SELECT 1 FROM online_title_rows r
                      WHERE r.title_id = t.id AND r.list_id = ?2)";

/// The first titles of each kind of the file (item 26).
pub(super) fn sample(connection: &Connection, list: &LoadedList) -> rusqlite::Result<ListSample> {
    let most = i64::try_from(SHOWN).unwrap_or(i64::MAX);
    let new = connection
        .prepare_cached(
            "SELECT listed FROM online_title_rows
             WHERE list_id = ?1 AND fate = 'new' ORDER BY position LIMIT ?2",
        )?
        .query_map([list.id.0, most], |row| json(row, 0))?
        .collect::<rusqlite::Result<_>>()?;
    let changed = connection
        .prepare_cached(
            "SELECT t.listed, r.listed FROM online_title_rows r
             JOIN online_titles t ON t.id = r.title_id
             WHERE r.list_id = ?1 AND r.fate = 'changed' ORDER BY r.position LIMIT ?2",
        )?
        .query_map([list.id.0, most], |row| Ok((json(row, 0)?, json(row, 1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let gone = connection
        .prepare_cached(&format!(
            "SELECT t.listed {GONE} ORDER BY t.folded, t.id LIMIT ?3"
        ))?
        .query_map([list.package.0, list.id.0, most], |row| json(row, 0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ListSample { new, changed, gone })
}

const TITLE: &str = "SELECT t.id, t.package_id, t.listed, t.tie, t.instance_id, i.title, t.left_on
    FROM online_titles t LEFT JOIN instances i ON i.id = t.instance_id";

fn title_row(row: &Row<'_>) -> rusqlite::Result<PackageTitle> {
    let instance: Option<i64> = row.get(4)?;
    let tie = word(row, 3, Tie::named)?;
    Ok(PackageTitle {
        id: TitleId(row.get(0)?),
        package: PackageId(row.get(1)?),
        title: json(row, 2)?,
        // The Instance it was tied to is gone.
        tie: match tie {
            Tie::Found | Tie::Chosen if instance.is_none() => Tie::Missing,
            tie => tie,
        },
        instance: instance
            .map(|id| Ok::<_, rusqlite::Error>((InstanceId(id), row.get(5)?)))
            .transpose()?,
        left_on: day(row, 6)?,
    })
}

/// The title of this number.
pub(super) fn title(
    connection: &Connection,
    id: TitleId,
) -> rusqlite::Result<Option<PackageTitle>> {
    connection
        .prepare_cached(&format!("{TITLE} WHERE t.id = ?1"))?
        .query_row([id.0], title_row)
        .optional()
}

/// What a filter asks of a title.
const fn asked(show: TitleFilter) -> &'static str {
    match show {
        TitleFilter::There => "t.left_on IS NULL",
        TitleFilter::Tied => "t.left_on IS NULL AND t.instance_id IS NOT NULL",
        TitleFilter::Untied => "t.left_on IS NULL AND t.instance_id IS NULL AND t.tie <> 'doubt'",
        TitleFilter::Doubts => "t.left_on IS NULL AND t.instance_id IS NULL AND t.tie = 'doubt'",
        TitleFilter::Left => "t.left_on IS NOT NULL",
    }
}

/// A page of the list of the package (item 32).
pub(super) fn titles(
    connection: &Connection,
    package: PackageId,
    query: &TitleQuery,
) -> rusqlite::Result<TitlePage> {
    // Every word of the name, or the whole number: `instr` takes any character as it is.
    let words = serde_json::to_string(&folded(&query.words).split_whitespace().collect::<Vec<_>>())
        .unwrap_or_default();
    let number: String = query
        .words
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let of = format!(
        "t.package_id = ?1 AND {}
         AND (NOT EXISTS (SELECT 1 FROM json_each(?2) w WHERE instr(t.folded, w.value) = 0)
              OR (?3 <> '' AND ?3 IN (t.print_number, t.online_number)))",
        asked(query.show)
    );
    let total = connection
        .prepare_cached(&format!("SELECT count(*) FROM online_titles t WHERE {of}"))?
        .query_row(params![package.0, words, number], |row| count_at(row, 0))?;
    let most = i64::try_from(elzevir_app::online_collection::PAGE_SIZE).unwrap_or(i64::MAX);
    let offset = i64::try_from(query.offset).unwrap_or(i64::MAX);
    let titles = connection
        .prepare_cached(&format!(
            "{TITLE} WHERE {of} ORDER BY t.folded, t.id LIMIT ?4 OFFSET ?5"
        ))?
        .query_map(params![package.0, words, number, most, offset], title_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(TitlePage { total, titles })
}

/// How many titles the package has.
pub(super) fn counts(connection: &Connection, package: PackageId) -> rusqlite::Result<TitleCounts> {
    let how_many = |show: TitleFilter| {
        let sql = format!(
            "SELECT count(*) FROM online_titles t WHERE t.package_id = ?1 AND {}",
            asked(show)
        );
        count(connection, &sql, package.0)
    };
    Ok(TitleCounts {
        there: how_many(TitleFilter::There)?,
        tied: how_many(TitleFilter::Tied)?,
        doubts: how_many(TitleFilter::Doubts)?,
        left: how_many(TitleFilter::Left)?,
    })
}

/// Applies one command inside the writer's transaction.
pub(super) fn apply(connection: &Connection, command: &TitleCommand) -> Result<TitlesDone, Failed> {
    match command {
        TitleCommand::Begin {
            package,
            file,
            total,
            on,
        } => begin(connection, *package, file, (*total, *on)),
        TitleCommand::Read { list, rows, end } => read(connection, *list, rows, end.as_ref()),
        TitleCommand::Apply {
            list,
            on,
            many_leave,
        } => use_slice(connection, *list, *on, *many_leave),
        TitleCommand::Discard { list } => {
            let list = at(connection, *list, &[ListState::Reading, ListState::Waiting])?;
            forget(connection, list.id)?;
            Ok(finished(&list))
        }
        TitleCommand::Tie { title, instance } => tie_by_hand(connection, *title, *instance),
        TitleCommand::LookAgain { package, after } => look_again(connection, *package, *after),
    }
}

/// Everything a command of the file had to do is done.
const fn finished(list: &LoadedList) -> TitlesDone {
    TitlesDone {
        package: list.package,
        list: Some(list.id),
        next: None,
        is_finished: true,
    }
}

/// The file, when it is at one of `states`.
fn at(connection: &Connection, id: ListId, states: &[ListState]) -> Result<LoadedList, Failed> {
    let list = list(connection, id)
        .map_err(storage)?
        .ok_or_else(|| refused(TitlesRefusal::UnknownList))?;
    if states.contains(&list.state) {
        Ok(list)
    } else {
        Err(refused(TitlesRefusal::NotNow(list.state)))
    }
}

fn forget(connection: &Connection, id: ListId) -> Result<(), Failed> {
    // Its rows go with it, by the foreign key.
    connection
        .execute_cached("DELETE FROM online_title_lists WHERE id = ?1", [id.0])
        .map_err(storage)?;
    Ok(())
}

fn begin(
    connection: &Connection,
    package: PackageId,
    file: &str,
    (total, on): (u64, Date),
) -> Result<TitlesDone, Failed> {
    if super::packages::one(connection, package)
        .map_err(storage)?
        .is_none()
    {
        return Err(refused(TitlesRefusal::UnknownPackage));
    }
    if let Some(last) = last_list(connection, package).map_err(storage)? {
        if last.state.is_midway() {
            return Err(refused(TitlesRefusal::AnotherMidway(last.id)));
        }
        if last.state != ListState::Done {
            forget(connection, last.id)?;
        }
    }
    connection
        .execute_cached(
            "INSERT INTO online_title_lists
                 (package_id, file, state, total, problems, problem_count, sent_on)
             VALUES (?1, ?2, 'reading', ?3, '[]', 0, ?4)",
            params![
                package.0,
                file,
                i64::try_from(total).unwrap_or(i64::MAX),
                on.to_string()
            ],
        )
        .map_err(storage)?;
    Ok(TitlesDone {
        package,
        list: Some(ListId(connection.last_insert_rowid())),
        next: None,
        is_finished: false,
    })
}

/// Takes rows of the file, each compared with the title of its key (items 25 and 26).
fn read(
    connection: &Connection,
    id: ListId,
    rows: &[KeyedTitle],
    end: Option<&FileEnd>,
) -> Result<TitlesDone, Failed> {
    if rows.len() > SLICE {
        return Err(refused(TitlesRefusal::TooManyRows));
    }
    let list = at(connection, id, &[ListState::Reading])?;
    let mut position = count(
        connection,
        "SELECT count(*) FROM online_title_rows WHERE list_id = ?1",
        id.0,
    )
    .map_err(storage)?;
    for row in rows {
        let listed = written(&row.title)?;
        let known: Option<(i64, String, bool)> = connection
            .query_row_cached(
                "SELECT id, listed, left_on IS NOT NULL FROM online_titles
                 WHERE package_id = ?1 AND key = ?2 AND place = ?3",
                params![list.package.0, row.key, row.place],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(storage)?;
        let (fate, title) = match known {
            None => (Fate::New, None),
            Some((title, was, false)) if was == listed => (Fate::Same, Some(title)),
            Some((title, ..)) => (Fate::Changed, Some(title)),
        };
        connection
            .execute_cached(
                "INSERT INTO online_title_rows
                     (list_id, position, key, place, listed, fate, title_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id.0,
                    i64::try_from(position).unwrap_or(i64::MAX),
                    row.key,
                    row.place,
                    listed,
                    fate.name(),
                    title
                ],
            )
            .map_err(storage)?;
        connection
            .execute_cached(
                match fate {
                    Fate::New => "UPDATE online_title_lists SET new = new + 1 WHERE id = ?1",
                    Fate::Changed => {
                        "UPDATE online_title_lists SET changed = changed + 1 WHERE id = ?1"
                    }
                    Fate::Same => "UPDATE online_title_lists SET same = same + 1 WHERE id = ?1",
                },
                [id.0],
            )
            .map_err(storage)?;
        position = position.saturating_add(1);
    }
    if let Some(end) = end {
        connection
            .execute_cached(
                &format!(
                    "UPDATE online_title_lists
                     SET state = 'waiting', total = ?3, gone = (SELECT count(*) {GONE}),
                         problems = ?4, problem_count = ?5
                     WHERE id = ?2"
                ),
                params![
                    list.package.0,
                    id.0,
                    i64::try_from(position).unwrap_or(i64::MAX),
                    written(&end.problems)?,
                    i64::try_from(end.problem_count).unwrap_or(i64::MAX)
                ],
            )
            .map_err(storage)?;
    }
    Ok(TitlesDone {
        is_finished: end.is_some(),
        ..finished(&list)
    })
}

fn move_to(connection: &Connection, id: ListId, state: ListState) -> Result<(), Failed> {
    connection
        .execute_cached(
            "UPDATE online_title_lists SET state = ?2 WHERE id = ?1",
            params![id.0, state.name()],
        )
        .map_err(storage)?;
    Ok(())
}

/// Puts a slice of the changes in the list: first those that leave, then the others, whose
/// rows go away as they enter, so that a reading that stopped goes on from where it was
/// (item 28).
fn use_slice(
    connection: &Connection,
    id: ListId,
    on: Date,
    many_leave: bool,
) -> Result<TitlesDone, Failed> {
    let list = at(
        connection,
        id,
        &[ListState::Waiting, ListState::Leaving, ListState::Entering],
    )?;
    let most = i64::try_from(SLICE).unwrap_or(i64::MAX);
    if list.state == ListState::Waiting {
        let there = counts(connection, list.package).map_err(storage)?.there;
        if asks_again(list.gone, there) && !many_leave {
            return Err(refused(TitlesRefusal::ManyLeave {
                gone: list.gone,
                of: there,
            }));
        }
        move_to(connection, id, ListState::Leaving)?;
    }
    let mut changed = 0;
    if list.state != ListState::Entering {
        changed = connection
            .execute_cached(
                &format!(
                    "UPDATE online_titles SET left_on = ?3
                     WHERE id IN (SELECT t.id {GONE} ORDER BY t.id LIMIT ?4)"
                ),
                params![list.package.0, id.0, on.to_string(), most],
            )
            .map_err(storage)?;
        if changed == 0 {
            move_to(connection, id, ListState::Entering)?;
        }
    }
    let is_finished = changed == 0 && enter(connection, &list, most)?;
    if is_finished {
        move_to(connection, id, ListState::Done)?;
    }
    Ok(TitlesDone {
        is_finished,
        ..finished(&list)
    })
}

/// Enters the next rows, and says whether there were none.
fn enter(connection: &Connection, list: &LoadedList, most: i64) -> Result<bool, Failed> {
    let rows: Vec<(i64, KeyedTitle, Fate, Option<i64>)> = connection
        .prepare_cached(
            "SELECT position, key, place, listed, fate, title_id FROM online_title_rows
             WHERE list_id = ?1 ORDER BY position LIMIT ?2",
        )
        .and_then(|mut statement| {
            statement
                .query_map([list.id.0, most], |row| {
                    let keyed = KeyedTitle {
                        key: row.get(1)?,
                        place: row.get(2)?,
                        title: json(row, 3)?,
                    };
                    Ok((row.get(0)?, keyed, word(row, 4, Fate::named)?, row.get(5)?))
                })?
                .collect()
        })
        .map_err(storage)?;
    for (position, row, fate, title) in &rows {
        match (fate, title) {
            (Fate::Same, _) => {}
            (Fate::Changed, Some(title)) => correct(connection, *title, &row.title)?,
            (Fate::New | Fate::Changed, _) => add(connection, list.package, row)?,
        }
        connection
            .execute_cached(
                "DELETE FROM online_title_rows WHERE list_id = ?1 AND position = ?2",
                [list.id.0, *position],
            )
            .map_err(storage)?;
    }
    Ok(rows.is_empty())
}

fn add(connection: &Connection, package: PackageId, row: &KeyedTitle) -> Result<(), Failed> {
    connection
        .execute_cached(
            "INSERT INTO online_titles
                 (package_id, key, place, folded, print_number, online_number, listed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                package.0,
                row.key,
                row.place,
                folded(&row.title.title),
                row.title.print_number,
                row.title.online_number,
                written(&row.title)?
            ],
        )
        .map_err(storage)?;
    Ok(())
}

/// Writes what changed. A tie found by a number that is another now is looked for again; one
/// made by hand stays (item 31).
fn correct(connection: &Connection, id: i64, title: &ListedTitle) -> Result<(), Failed> {
    connection
        .execute_cached(
            "UPDATE online_titles
             SET folded = ?2, listed = ?5, left_on = NULL,
                 instance_id = CASE WHEN tie = 'found'
                     AND (print_number <> ?3 OR online_number <> ?4) THEN NULL
                     ELSE instance_id END,
                 tie = CASE WHEN tie IN ('found', 'doubt')
                     AND (print_number <> ?3 OR online_number <> ?4) THEN 'missing'
                     ELSE tie END,
                 print_number = ?3, online_number = ?4
             WHERE id = ?1",
            params![
                id,
                folded(&title.title),
                title.print_number,
                title.online_number,
                written(title)?
            ],
        )
        .map_err(storage)?;
    Ok(())
}

fn tie_by_hand(
    connection: &Connection,
    id: TitleId,
    instance: Option<InstanceId>,
) -> Result<TitlesDone, Failed> {
    let kept = title(connection, id)
        .map_err(storage)?
        .ok_or_else(|| refused(TitlesRefusal::UnknownTitle))?;
    if let Some(instance) = instance {
        let found = count(
            connection,
            "SELECT count(*) FROM instances WHERE id = ?1",
            instance.0,
        )
        .map_err(storage)?;
        if found == 0 {
            return Err(refused(TitlesRefusal::UnknownInstance));
        }
    }
    let tie = instance.map_or(Tie::NoRecord, |_| Tie::Chosen);
    write_tie(connection, id, tie, instance)?;
    Ok(TitlesDone {
        package: kept.package,
        list: None,
        next: None,
        is_finished: true,
    })
}

fn write_tie(
    connection: &Connection,
    id: TitleId,
    tie: Tie,
    instance: Option<InstanceId>,
) -> Result<(), Failed> {
    connection
        .execute_cached(
            "UPDATE online_titles SET tie = ?2, instance_id = ?3 WHERE id = ?1",
            params![id.0, tie.name(), instance.map(|instance| instance.0)],
        )
        .map_err(storage)?;
    Ok(())
}

/// Looks in the catalog for the next titles without an Instance (item 30).
fn look_again(
    connection: &Connection,
    package: PackageId,
    after: Option<TitleId>,
) -> Result<TitlesDone, Failed> {
    let most = i64::try_from(SLICE).unwrap_or(i64::MAX);
    let waiting: Vec<(TitleId, String, String)> = connection
        .prepare_cached(
            "SELECT id, online_number, print_number FROM online_titles
             WHERE package_id = ?1 AND id > ?2 AND instance_id IS NULL
               AND tie <> 'no_record' AND left_on IS NULL
             ORDER BY id LIMIT ?3",
        )
        .and_then(|mut statement| {
            statement
                .query_map([package.0, after.map_or(0, |title| title.0), most], |row| {
                    Ok((TitleId(row.get(0)?), row.get(1)?, row.get(2)?))
                })?
                .collect()
        })
        .map_err(storage)?;
    for (id, online, print) in &waiting {
        let (tie, instance) = match found(connection, online, TWO)
            .and_then(|instances| {
                if instances.is_empty() {
                    found(connection, print, TWO)
                } else {
                    Ok(instances)
                }
            })
            .map_err(storage)?
            .as_slice()
        {
            [] => (Tie::Missing, None),
            [one] => (Tie::Found, Some(*one)),
            _ => (Tie::Doubt, None),
        };
        write_tie(connection, *id, tie, instance)?;
    }
    let next = waiting.last().map(|(id, ..)| *id);
    Ok(TitlesDone {
        package,
        list: None,
        next,
        is_finished: next.is_none(),
    })
}

/// The Instances that wait for a choice for the title: those with its online number, or, when
/// there is none, those with the printed one.
pub(super) fn candidates(
    connection: &Connection,
    id: TitleId,
) -> rusqlite::Result<Vec<(InstanceId, String)>> {
    let Some(title) = title(connection, id)? else {
        return Ok(Vec::new());
    };
    let mut instances = found(connection, &title.title.online_number, CANDIDATES)?;
    if instances.is_empty() {
        instances = found(connection, &title.title.print_number, CANDIDATES)?;
    }
    instances
        .into_iter()
        .map(|instance| {
            connection
                .query_row_cached(
                    "SELECT title FROM instances WHERE id = ?1",
                    [instance.0],
                    |row| row.get(0),
                )
                .map(|name| (instance, name))
        })
        .collect()
}

/// Up to `most` Instances with the number.
fn found(connection: &Connection, number: &str, most: i64) -> rusqlite::Result<Vec<InstanceId>> {
    let Some(key) = number_key(number) else {
        return Ok(Vec::new());
    };
    connection
        .prepare_cached(
            "SELECT instance_id FROM match_keys WHERE rule = ?1 AND key = ?2
             ORDER BY instance_id LIMIT ?3",
        )?
        .query_map(params![key.rule.code(), key.key, most], |row| {
            row.get(0).map(InstanceId)
        })?
        .collect()
}
