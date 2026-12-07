// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of a page on SQLite (docs/specs/interface/page-builder.md, item 35):
//! migration 147's `content_versions`, filled by the writer on each save of a page.

use elzevir_app::contents::{ContentBody, ContentDraft, ContentFormat, ContentId, ContentTitle};
use elzevir_app::page_history::{KEPT_VERSIONS, PageVersion, VersionId, VersionLine};
use jiff::Timestamp;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::StoreError;

/// Keeps what page `id` says before `draft` replaces it, unless the save leaves its title
/// and text as they are; then drops the versions past [`KEPT_VERSIONS`], oldest first.
/// Nothing is kept for news or area entries.
pub(crate) fn keep(
    connection: &Connection,
    id: ContentId,
    draft: &ContentDraft,
) -> Result<(), StoreError> {
    let kept = connection.execute(
        "INSERT INTO content_versions (page_id, title, format, body, author_id, saved_at)
         SELECT id, title, format, body, author_id, updated_at FROM contents
          WHERE id = ?1 AND kind = 'page'
            AND NOT (title = ?2 AND format = ?3 AND body = ?4)",
        params![
            id.0,
            draft.title.as_str(),
            draft.body.format().as_str(),
            draft.body.stored()
        ],
    )?;
    if kept > 0 {
        connection.execute(
            "DELETE FROM content_versions
              WHERE page_id = ?1
                AND id NOT IN (SELECT id FROM content_versions WHERE page_id = ?1
                                ORDER BY id DESC LIMIT ?2)",
            params![id.0, i64::try_from(KEPT_VERSIONS).unwrap_or(i64::MAX)],
        )?;
    }
    Ok(())
}

fn unexpected(index: usize, detail: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, detail.into())
}

fn saved_at(row: &Row<'_>, index: usize) -> rusqlite::Result<Timestamp> {
    let second: i64 = row.get(index)?;
    Timestamp::from_second(second).map_err(|error| unexpected(index, error.to_string()))
}

/// The versions kept of `page`, newest first.
pub(crate) fn lines(
    connection: &Connection,
    page: ContentId,
) -> rusqlite::Result<Vec<VersionLine>> {
    let mut statement = connection.prepare_cached(
        "SELECT content_versions.id, staff_accounts.login, content_versions.saved_at
           FROM content_versions
           LEFT JOIN staff_accounts ON staff_accounts.id = content_versions.author_id
          WHERE content_versions.page_id = ?1
          ORDER BY content_versions.id DESC",
    )?;
    statement
        .query_map(params![page.0], |row| {
            Ok(VersionLine {
                id: VersionId(row.get(0)?),
                author: row.get(1)?,
                saved_at: saved_at(row, 2)?,
            })
        })?
        .collect()
}

/// One kept version of `page`.
pub(crate) fn read(
    connection: &Connection,
    page: ContentId,
    version: VersionId,
) -> rusqlite::Result<Option<PageVersion>> {
    connection
        .query_row(
            "SELECT content_versions.id, content_versions.title, content_versions.format,
                    content_versions.body, staff_accounts.login, content_versions.saved_at
               FROM content_versions
               LEFT JOIN staff_accounts ON staff_accounts.id = content_versions.author_id
              WHERE content_versions.page_id = ?1 AND content_versions.id = ?2",
            params![page.0, version.0],
            |row| {
                let title: String = row.get(1)?;
                let format: String = row.get(2)?;
                let body: String = row.get(3)?;
                let format = ContentFormat::from_name(&format).ok_or_else(|| {
                    unexpected(2, format!("unexpected content format `{format}`"))
                })?;
                Ok(PageVersion {
                    id: VersionId(row.get(0)?),
                    title: ContentTitle::new(&title)
                        .map_err(|error| unexpected(1, error.to_string()))?,
                    body: ContentBody::read(format, &body).map_err(|error| unexpected(3, error))?,
                    author: row.get(4)?,
                    saved_at: saved_at(row, 5)?,
                })
            },
        )
        .optional()
}
