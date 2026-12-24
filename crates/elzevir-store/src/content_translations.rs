// SPDX-License-Identifier: GPL-3.0-or-later
//! The texts of the news, pages and area entries in other languages on SQLite
//! (docs/specs/opac/language.md, items 16 to 21): the table `content_translations`.

use std::collections::HashMap;

use elzevir_app::commands::WriteRefusal;
use elzevir_app::content_translations::{ContentTranslation, StoredTranslation, WrittenLanguage};
use elzevir_app::contents::{
    Content, ContentBody, ContentFormat, ContentId, ContentRefusal, ContentTitle,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::language::Language;
use jiff::Timestamp;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::contents::refused;
use crate::{CommandFailed, StoreError};

/// Who writes a translation, and when.
pub(crate) struct Written {
    /// The person.
    pub(crate) author: StaffId,
    /// The moment.
    pub(crate) at: Timestamp,
}

/// The version of the text of `id` in `language`; 0 when there is none.
fn version(connection: &Connection, id: ContentId, language: Language) -> Result<i64, StoreError> {
    Ok(connection
        .query_row(
            "SELECT row_version FROM content_translations
              WHERE content_id = ?1 AND language = ?2",
            params![id.0, language.tag()],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

/// Writes what `id` says in `language`, over the version `row_version`.
pub(crate) fn write(
    connection: &Connection,
    id: ContentId,
    language: Language,
    row_version: i64,
    said: &ContentTranslation,
    written: &Written,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let content = crate::contents::one(connection, id)
        .map_err(StoreError::from)?
        .ok_or_else(|| refused(ContentRefusal::NotFound))?;
    if version(connection, id, language)? != row_version {
        return Err(refused(ContentRefusal::Stale));
    }
    said.body
        .takes(&content.draft.dates)
        .map_err(|_| refused(ContentRefusal::BlocksNotHere))?;
    crate::contents::check_images(connection, &said.body)?;
    crate::contents::check_card_branches(connection, &said.body)?;
    connection
        .execute(
            "INSERT INTO content_translations
                 (content_id, language, title, format, body, author_id, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (content_id, language) DO UPDATE SET
                 title = excluded.title, format = excluded.format, body = excluded.body,
                 author_id = excluded.author_id, updated_at = excluded.updated_at,
                 row_version = row_version + 1",
            params![
                id.0,
                language.tag(),
                said.title.as_str(),
                said.body.format().as_str(),
                said.body.stored(),
                written.author.0,
                written.at.as_second()
            ],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

/// Takes away the text of `id` in `language`.
pub(crate) fn remove(
    connection: &Connection,
    id: ContentId,
    language: Language,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    match version(connection, id, language)? {
        0 => return Err(refused(ContentRefusal::NotFound)),
        stored if stored != row_version => return Err(refused(ContentRefusal::Stale)),
        _ => {}
    }
    connection
        .execute(
            "DELETE FROM content_translations WHERE content_id = ?1 AND language = ?2",
            params![id.0, language.tag()],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

fn unexpected(index: usize, detail: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, detail.into())
}

/// The title, the format and the text in columns 0 to 2.
fn said(row: &Row<'_>) -> rusqlite::Result<ContentTranslation> {
    let title: String = row.get(0)?;
    let format: String = row.get(1)?;
    let body: String = row.get(2)?;
    let format = ContentFormat::from_name(&format)
        .ok_or_else(|| unexpected(1, format!("unexpected content format `{format}`")))?;
    Ok(ContentTranslation {
        title: ContentTitle::new(&title).map_err(|error| unexpected(0, error.to_string()))?,
        body: ContentBody::read(format, &body).map_err(|error| unexpected(2, error))?,
    })
}

/// Gives each of `contents` its text in `language`, when it has one.
pub(crate) fn say_in(
    connection: &Connection,
    language: Language,
    contents: &mut [Content],
) -> rusqlite::Result<()> {
    let mut statement = connection.prepare_cached(
        "SELECT title, format, body FROM content_translations
          WHERE content_id = ?1 AND language = ?2",
    )?;
    for content in contents {
        let translation = statement
            .query_row(params![content.id.0, language.tag()], said)
            .optional()?;
        if let Some(translation) = translation {
            content.say_in(language, translation);
        }
    }
    Ok(())
}

/// The texts of `id` in other languages. One in a language this version does not know,
/// which only a newer one could have written, is left out.
pub(crate) fn of_content(
    connection: &Connection,
    id: ContentId,
) -> rusqlite::Result<Vec<StoredTranslation>> {
    let mut statement = connection.prepare_cached(
        "SELECT content_translations.title, content_translations.format,
                content_translations.body, content_translations.language,
                staff_accounts.login, content_translations.updated_at,
                content_translations.row_version
           FROM content_translations
           LEFT JOIN staff_accounts ON staff_accounts.id = content_translations.author_id
          WHERE content_translations.content_id = ?1",
    )?;
    let mut found = Vec::new();
    let mut rows = statement.query(params![id.0])?;
    while let Some(row) = rows.next()? {
        let tag: String = row.get(3)?;
        let Some(language) = Language::from_tag(&tag) else {
            continue;
        };
        let updated_at: i64 = row.get(5)?;
        found.push(StoredTranslation {
            language,
            said: said(row)?,
            author: row.get(4)?,
            updated_at: Timestamp::from_second(updated_at)
                .map_err(|error| unexpected(5, error.to_string()))?,
            row_version: row.get(6)?,
        });
    }
    found.sort_by_key(|translation| translation.language);
    Ok(found)
}

/// The languages each content is also written in.
pub(crate) fn languages(
    connection: &Connection,
) -> rusqlite::Result<HashMap<ContentId, Vec<WrittenLanguage>>> {
    let mut statement = connection.prepare_cached(
        "SELECT content_translations.content_id, content_translations.language,
                contents.updated_at > content_translations.updated_at
           FROM content_translations
           JOIN contents ON contents.id = content_translations.content_id
          ORDER BY content_translations.content_id, content_translations.language",
    )?;
    let mut written: HashMap<ContentId, Vec<WrittenLanguage>> = HashMap::new();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let tag: String = row.get(1)?;
        if let Some(language) = Language::from_tag(&tag) {
            written
                .entry(ContentId(row.get(0)?))
                .or_default()
                .push(WrittenLanguage {
                    language,
                    behind: row.get(2)?,
                });
        }
    }
    Ok(written)
}

/// What the published OPAC pages say in other languages, for the pages' search index: a
/// word of any of them finds the page (docs/specs/opac/language.md, item 20).
pub(crate) fn page_words(connection: &Connection) -> rusqlite::Result<HashMap<ContentId, String>> {
    let mut statement = connection.prepare(
        "SELECT content_translations.title, content_translations.format,
                content_translations.body, content_translations.content_id
           FROM content_translations
           JOIN contents ON contents.id = content_translations.content_id
          WHERE contents.kind = 'page' AND contents.state = 'published'
            AND contents.audience IN ('opac', 'both')
          ORDER BY content_translations.content_id, content_translations.language",
    )?;
    let mut words: HashMap<ContentId, String> = HashMap::new();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let said = said(row)?;
        let text = words.entry(ContentId(row.get(3)?)).or_default();
        text.push('\n');
        text.push_str(said.title.as_str());
        text.push('\n');
        text.push_str(&said.body.search_text());
    }
    Ok(words)
}
