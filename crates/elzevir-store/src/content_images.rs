// SPDX-License-Identifier: GPL-3.0-or-later
//! The images of news and pages on SQLite (docs/specs/interface/news-and-pages.md, items
//! 17 to 19).

use std::collections::BTreeSet;

use elzevir_app::commands::WriteRefusal;
use elzevir_app::content_images::{
    ContentImage, ImageBytes, ImageId, ImageType, MAX_IMAGES, mentioned_images,
};
use elzevir_app::contents::{ContentOutput, ContentRefusal};
use elzevir_app::staff::StaffId;
use jiff::Timestamp;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError};

/// Keeps `image`, or answers the one with the same bytes (item 19).
pub(crate) fn add(
    connection: &Connection,
    image: &ImageBytes,
    author: Option<StaffId>,
    at: Timestamp,
) -> Result<ImageId, CommandFailed<WriteRefusal>> {
    let kept: Option<i64> = connection
        .query_row(
            "SELECT id FROM content_images WHERE sha256 = ?1",
            params![image.sha256()],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    if let Some(id) = kept {
        return Ok(ImageId(id));
    }
    let count: i64 = connection
        .query_row("SELECT count(*) FROM content_images", [], |row| row.get(0))
        .map_err(StoreError::from)?;
    if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_IMAGES {
        return Err(CommandFailed::Rejected(WriteRefusal::Content(
            ContentRefusal::ImagesFull,
        )));
    }
    connection
        .execute(
            "INSERT INTO content_images (sha256, media_type, bytes, uploader_id, uploaded_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                image.sha256(),
                image.kind().media_type(),
                image.bytes(),
                author.map(|author| author.0),
                at.as_second()
            ],
        )
        .map_err(StoreError::from)?;
    Ok(ImageId(connection.last_insert_rowid()))
}

/// Removes the images uploaded before `before` that no text mentions (item 19).
pub(crate) fn forget(
    connection: &Connection,
    before: Timestamp,
) -> Result<ContentOutput, CommandFailed<WriteRefusal>> {
    // The logo, the background and the icon are kept whatever the texts mention (appearance.md, item 4).
    let mut mentioned: BTreeSet<ImageId> = crate::appearance::images(connection)
        .map_err(StoreError::from)?
        .into_iter()
        .collect();
    {
        let mut bodies = connection
            // An image only an earlier version of a page names is kept, so that
            // version can be restored (page-builder.md, item 35), and so is one that only
            // the text in another language shows.
            .prepare(
                "SELECT body FROM contents UNION ALL SELECT body FROM content_versions
                 UNION ALL SELECT body FROM content_translations",
            )
            .map_err(StoreError::from)?;
        let mut rows = bodies.query([]).map_err(StoreError::from)?;
        while let Some(row) = rows.next().map_err(StoreError::from)? {
            let body: String = row.get(0).map_err(StoreError::from)?;
            mentioned.extend(mentioned_images(&body));
        }
    }
    let old: Vec<i64> = connection
        .prepare("SELECT id FROM content_images WHERE uploaded_at < ?1")
        .and_then(|mut statement| {
            statement
                .query_map(params![before.as_second()], |row| row.get(0))?
                .collect()
        })
        .map_err(StoreError::from)?;
    let mut forgotten = 0;
    for id in old
        .into_iter()
        .filter(|id| !mentioned.contains(&ImageId(*id)))
    {
        forgotten += connection
            .execute("DELETE FROM content_images WHERE id = ?1", params![id])
            .map_err(StoreError::from)?;
    }
    Ok(ContentOutput::Forgotten(forgotten))
}

/// Whether pages only for who signed in show the image, or showed it in an earlier version,
/// and nothing else does (docs/specs/opac/restricted-pages.md, item 5).
pub(crate) fn restricted(connection: &Connection, id: ImageId) -> rusqlite::Result<bool> {
    let shown = |sql: &str| -> rusqlite::Result<bool> {
        let mut statement = connection.prepare_cached(sql)?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            if mentioned_images(row.get_ref(0)?.as_str()?).contains(&id) {
                return Ok(true);
            }
        }
        Ok(false)
    };
    // Few pages are restricted, so most images are answered by this first reading.
    if !shown(
        "SELECT body FROM contents WHERE restricted = 1
         UNION ALL SELECT t.body FROM content_translations t
                     JOIN contents c ON c.id = t.content_id WHERE c.restricted = 1
         UNION ALL SELECT v.body FROM content_versions v
                     JOIN contents c ON c.id = v.page_id WHERE c.restricted = 1",
    )? {
        return Ok(false);
    }
    Ok(!crate::appearance::images(connection)?.contains(&id)
        && !shown(
            "SELECT body FROM contents WHERE restricted = 0
             UNION ALL SELECT t.body FROM content_translations t
                         JOIN contents c ON c.id = t.content_id WHERE c.restricted = 0",
        )?)
}

/// One image, to serve (item 18).
pub(crate) fn read(connection: &Connection, id: ImageId) -> rusqlite::Result<Option<ContentImage>> {
    connection
        .query_row(
            "SELECT media_type, bytes FROM content_images WHERE id = ?1",
            params![id.0],
            |row| {
                let media_type: String = row.get(0)?;
                let kind = ImageType::from_media_type(&media_type).ok_or_else(|| {
                    rusqlite::Error::FromSqlConversionFailure(
                        0,
                        Type::Text,
                        format!("unexpected media type `{media_type}`").into(),
                    )
                })?;
                Ok(ContentImage {
                    id,
                    kind,
                    bytes: row.get(1)?,
                })
            },
        )
        .optional()
}
