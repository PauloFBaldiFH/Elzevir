// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own style on SQLite (docs/specs/interface/library-style.md, items 11, 12
//! and 15).

use elzevir_app::appearance::{AppearanceOutput, AppearanceRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::content_images::ImageId;
use elzevir_app::library_style::{
    FormerStyle, LibraryStyle, MAX_FORMER_STYLES, StyleBook, StyleCommand, StyleId, StyleSource,
};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::appearance::refused;
use crate::{CommandFailed, ElzevirStore, StoreError};

/// Applies a command on the style.
pub(crate) fn apply(
    connection: &Connection,
    command: &StyleCommand,
) -> Result<AppearanceOutput, CommandFailed<WriteRefusal>> {
    change(connection, command)?;
    Ok(AppearanceOutput::Done)
}

fn change(
    connection: &Connection,
    command: &StyleCommand,
) -> Result<(), CommandFailed<WriteRefusal>> {
    match command {
        StyleCommand::Draft {
            source,
            row_version,
        } => changed(connection.execute(
            "UPDATE library_style SET draft = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![source.as_str(), row_version],
        )),
        StyleCommand::Publish {
            source,
            row_version,
            author,
            at,
        } => {
            // An empty style is no style.
            if source.as_str().is_empty() {
                return take_off(connection, *row_version);
            }
            changed(connection.execute(
                "UPDATE library_style SET draft = NULL, row_version = row_version + 1
                 WHERE id = 1 AND row_version = ?1",
                [row_version],
            ))?;
            publish(connection, source, author.0, at.as_second()).map_err(StoreError::from)?;
            Ok(())
        }
        StyleCommand::TakeOff { row_version } => take_off(connection, *row_version),
    }
}

fn take_off(connection: &Connection, version: i64) -> Result<(), CommandFailed<WriteRefusal>> {
    changed(connection.execute(
        "UPDATE library_style SET shown_id = NULL, row_version = row_version + 1
         WHERE id = 1 AND row_version = ?1",
        [version],
    ))
}

/// The row changed, or someone changed it first.
fn changed(rows: rusqlite::Result<usize>) -> Result<(), CommandFailed<WriteRefusal>> {
    match rows.map_err(StoreError::from)? {
        0 => Err(refused(AppearanceRefusal::Stale)),
        _ => Ok(()),
    }
}

/// Keeps `source` as the style shown, and forgets the earliest ones past the limit.
fn publish(
    connection: &Connection,
    source: &StyleSource,
    author: i64,
    at: i64,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO library_style_versions (source, author_id, published_at)
         VALUES (?1, ?2, ?3)",
        params![source.as_str(), author, at],
    )?;
    connection.execute(
        "UPDATE library_style SET shown_id = ?1 WHERE id = 1",
        [connection.last_insert_rowid()],
    )?;
    connection.execute(
        "DELETE FROM library_style_versions WHERE id NOT IN
             (SELECT id FROM library_style_versions ORDER BY id DESC LIMIT ?1)",
        [i64::try_from(MAX_FORMER_STYLES).unwrap_or(i64::MAX)],
    )?;
    Ok(())
}

/// The images that the styles show, whichever of them: an earlier one can come back.
pub(crate) fn images(connection: &Connection) -> rusqlite::Result<Vec<ImageId>> {
    let mut sources = connection.prepare_cached(
        "SELECT draft FROM library_style WHERE draft IS NOT NULL
         UNION SELECT source FROM library_style_versions",
    )?;
    let mut rows = sources.query([])?;
    let mut images = Vec::new();
    while let Some(row) = rows.next()? {
        images.extend(source(&row.get::<_, String>(0)?, 0)?.read().images());
    }
    Ok(images)
}

fn source(text: &str, column: usize) -> rusqlite::Result<StyleSource> {
    StyleSource::new(text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
    })
}

impl StyleBook for ElzevirStore {
    fn style(&self) -> Result<LibraryStyle, String> {
        self.readers()
            .read(|connection| {
                connection.query_row(
                    "SELECT s.draft, s.row_version, v.id, v.source FROM library_style s
                     LEFT JOIN library_style_versions v ON v.id = s.shown_id WHERE s.id = 1",
                    [],
                    |row| {
                        let shown = match row.get::<_, Option<i64>>(2)? {
                            Some(id) => Some((StyleId(id), source(&row.get::<_, String>(3)?, 3)?)),
                            None => None,
                        };
                        Ok(LibraryStyle {
                            draft: row
                                .get::<_, Option<String>>(0)?
                                .map(|text| source(&text, 0))
                                .transpose()?,
                            shown,
                            row_version: row.get(1)?,
                        })
                    },
                )
            })
            .map_err(|error: rusqlite::Error| error.to_string())
    }

    fn former_styles(&self) -> Result<Vec<FormerStyle>, String> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare_cached(
                        "SELECT v.id, v.published_at, a.login FROM library_style_versions v
                         LEFT JOIN staff_accounts a ON a.id = v.author_id ORDER BY v.id DESC",
                    )?
                    .query_map([], |row| {
                        let at = jiff::Timestamp::from_second(row.get(1)?).map_err(|error| {
                            rusqlite::Error::FromSqlConversionFailure(
                                1,
                                Type::Integer,
                                error.into(),
                            )
                        })?;
                        Ok(FormerStyle {
                            id: StyleId(row.get(0)?),
                            at,
                            author: row.get(2)?,
                        })
                    })?
                    .collect()
            })
            .map_err(|error: rusqlite::Error| error.to_string())
    }

    fn former_style(&self, id: StyleId) -> Result<Option<StyleSource>, String> {
        self.readers()
            .read(|connection| {
                connection
                    .query_row(
                        "SELECT source FROM library_style_versions WHERE id = ?1",
                        [id.0],
                        |row| source(&row.get::<_, String>(0)?, 0),
                    )
                    .optional()
            })
            .map_err(|error: rusqlite::Error| error.to_string())
    }
}
