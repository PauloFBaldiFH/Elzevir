// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a title stands in the lists: without its initial article
//! (docs/specs/catalog/title-order.md).

use elzevir_app::catalog::{CatalogRefusal, TitleStart};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::listing::{filing_key, hub_nonsort, sort_key};
use elzevir_app::marc_mapping::SourceTitles;
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::initial_articles::is_start;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, StoreError};

/// The columns, each with its table. `nonsort` is how many characters of the title do not
/// count, empty when nobody said; `title_key` is the whole title of a Hub, which finds it.
const COLUMNS: [(&str, &str, &str); 4] = [
    (
        "works",
        "nonsort",
        "ALTER TABLE works ADD COLUMN nonsort INTEGER CHECK (nonsort BETWEEN 0 AND 255);",
    ),
    (
        "instances",
        "nonsort",
        "ALTER TABLE instances ADD COLUMN nonsort INTEGER CHECK (nonsort BETWEEN 0 AND 255);",
    ),
    (
        "hubs",
        "nonsort",
        "ALTER TABLE hubs ADD COLUMN nonsort INTEGER CHECK (nonsort BETWEEN 0 AND 255);",
    ),
    (
        "hubs",
        "title_key",
        "ALTER TABLE hubs ADD COLUMN title_key TEXT NOT NULL DEFAULT '';
         CREATE INDEX hubs_by_title ON hubs (title_key, id);",
    ),
];

/// Adds each column its table lacks.
fn add_columns(connection: &Connection) -> Result<(), StoreError> {
    for (table, column, sql) in COLUMNS {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
            [table, column],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(sql)?;
        }
    }
    Ok(())
}

/// Adds the columns, reads the counts of the stored source records, and puts every title in
/// order again.
pub(crate) fn migrate(connection: &Connection) -> Result<(), StoreError> {
    add_columns(connection)?;
    count_from_sources(connection)?;
    for work in ids(connection, "SELECT id FROM works")? {
        refile_work(connection, WorkId(work))?;
    }
    for hub in ids(connection, "SELECT id FROM hubs")? {
        count_hub(connection, hub)?;
    }
    Ok(())
}

fn ids(connection: &Connection, sql: &str) -> rusqlite::Result<Vec<i64>> {
    connection
        .prepare(sql)?
        .query_map([], |row| row.get(0))?
        .collect()
}

/// Gives every Instance the count of its source record, and every Work the one of its
/// first Instance that has a record, when their titles still are the record's.
fn count_from_sources(connection: &Connection) -> Result<(), StoreError> {
    let mut sources = connection.prepare(
        "SELECT w.id, w.title, i.id, i.title, s.record FROM source_records s
         JOIN instances i ON i.id = s.instance_id JOIN works w ON w.id = i.work_id
         ORDER BY w.id, i.id",
    )?;
    let mut of_work = connection.prepare("UPDATE works SET nonsort = ?2 WHERE id = ?1")?;
    let mut of_instance = connection.prepare("UPDATE instances SET nonsort = ?2 WHERE id = ?1")?;
    let mut rows = sources.query([])?;
    let mut done = None;
    while let Some(row) = rows.next()? {
        let titles = SourceTitles::read(&row.get::<_, Vec<u8>>(4)?);
        let work: i64 = row.get(0)?;
        if done.replace(work) != Some(work)
            && let Some(count) = titles.of(&row.get::<_, String>(1)?)
        {
            of_work.execute(params![work, count])?;
        }
        if let Some(count) = titles.of(&row.get::<_, String>(3)?) {
            of_instance.execute(params![row.get::<_, i64>(2)?, count])?;
        }
    }
    Ok(())
}

/// Gives a stored Hub the count of the record that made it, which is its first Work's.
fn count_hub(connection: &Connection, hub: i64) -> Result<(), StoreError> {
    let title: String =
        connection.query_row("SELECT title FROM hubs WHERE id = ?1", [hub], |row| {
            row.get(0)
        })?;
    let first: Option<(i64, String, Option<Vec<u8>>)> = connection
        .query_row_cached(
            "SELECT w.id, w.title,
                    (SELECT s.record FROM instances i
                     JOIN source_records s ON s.instance_id = i.id
                     WHERE i.work_id = w.id ORDER BY i.id LIMIT 1)
             FROM works w WHERE w.hub_id = ?1 ORDER BY w.id LIMIT 1",
            [hub],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let nonsort = match first {
        Some((work, work_title, source)) => {
            let uniform = source.and_then(|source| SourceTitles::read(&source).of_hub(&title));
            hub_nonsort(&title, uniform, &work_title, &languages(connection, work)?)
        }
        None => None,
    };
    connection.execute_cached(
        "UPDATE hubs SET nonsort = ?2, sort_key = ?3, title_key = ?4 WHERE id = ?1",
        params![
            hub,
            nonsort,
            filing_key::<&str>(&title, nonsort, &[]),
            sort_key(&title)
        ],
    )?;
    Ok(())
}

/// The codes of the languages of a Work, in order.
fn languages(connection: &Connection, work: i64) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare_cached(
            "SELECT t.code FROM work_languages l JOIN terms t ON t.id = l.language
             WHERE l.work_id = ?1 ORDER BY l.position",
        )?
        .query_map([work], |row| row.get(0))?
        .collect()
}

/// Puts a stored Work in order again, after its title, its count or its languages changed.
pub(crate) fn refile_work(connection: &Connection, work: WorkId) -> Result<(), StoreError> {
    let (title, nonsort): (String, Option<u8>) = connection.query_row_cached(
        "SELECT title, nonsort FROM works WHERE id = ?1",
        [work.0],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let key = filing_key(&title, nonsort, &languages(connection, work.0)?);
    connection.execute_cached(
        "UPDATE works SET sort_key = ?2 WHERE id = ?1",
        params![work.0, key],
    )?;
    Ok(())
}

/// Puts a stored Work in order by the word a cataloguer chose, and with it its Hub and its
/// Instances that have the same title: one title has one place (title-order.md, item 18).
pub(crate) fn start_at(
    connection: &Connection,
    work: WorkId,
    start: TitleStart,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let title: String = connection
        .query_row_cached("SELECT title FROM works WHERE id = ?1", [work.0], |row| {
            row.get(0)
        })
        .map_err(StoreError::from)?;
    let said = match start {
        TitleStart::Automatic => None,
        TitleStart::After(count) if is_start(&title, count) => Some(count),
        TitleStart::After(count) => {
            return Err(crate::catalog::refused(CatalogRefusal::NotAWordOfTheTitle(
                count,
            )));
        }
    };
    Ok(count_work(connection, work, said)?)
}

/// Stores how many characters of the title of a Work do not count, `None` for the articles of
/// its language, for its Hub and its Instances of the same title too.
pub(crate) fn count_work(
    connection: &Connection,
    work: WorkId,
    said: Option<u8>,
) -> Result<(), StoreError> {
    let (title, hub): (String, Option<i64>) = connection.query_row_cached(
        "SELECT title, hub_id FROM works WHERE id = ?1",
        [work.0],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    connection.execute_cached(
        "UPDATE works SET nonsort = ?2 WHERE id = ?1",
        params![work.0, said],
    )?;
    connection.execute_cached(
        "UPDATE instances SET nonsort = ?2 WHERE work_id = ?1 AND title = ?3",
        params![work.0, said, title],
    )?;
    refile_work(connection, work)?;
    if let Some(hub) = hub {
        let of_hub = match said {
            Some(count) => Some(count),
            None => hub_nonsort(&title, None, &title, &languages(connection, work.0)?),
        };
        connection.execute_cached(
            "UPDATE hubs SET nonsort = ?2, sort_key = ?3 WHERE id = ?1 AND title = ?4",
            params![hub, of_hub, filing_key::<&str>(&title, of_hub, &[]), title],
        )?;
    }
    Ok(())
}

/// Stores how many characters of the title of an Instance do not count.
pub(crate) fn count_instance(
    connection: &Connection,
    instance: InstanceId,
    said: Option<u8>,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "UPDATE instances SET nonsort = ?2 WHERE id = ?1",
        params![instance.0, said],
    )?;
    Ok(())
}

/// Creates the Hub of a stored Work that had none, titled and ordered as the Work.
pub(crate) fn hub_beside(connection: &Connection, work: WorkId) -> Result<HubId, StoreError> {
    let (title, nonsort): (String, Option<u8>) = connection.query_row_cached(
        "SELECT title, nonsort FROM works WHERE id = ?1",
        [work.0],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let nonsort = hub_nonsort(&title, nonsort, &title, &languages(connection, work.0)?);
    crate::catalog::new_hub(connection, &title, nonsort)
}

/// Where the title of a stored Instance puts it, in the languages of its Work.
pub(crate) fn instance_key(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<String> {
    let (title, nonsort, work): (String, Option<u8>, i64) = connection.query_row_cached(
        "SELECT title, nonsort, work_id FROM instances WHERE id = ?1",
        [instance.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(filing_key(&title, nonsort, &languages(connection, work)?))
}
