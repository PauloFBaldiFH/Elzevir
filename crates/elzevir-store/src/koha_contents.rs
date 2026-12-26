// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's news, pages and home page blocks written by the switch (docs/specs/interface/news-and-pages.md,
//! items 20 to 24). Koha's `id` stays in `koha_keys`, kind 7, never in the content.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::contents::{ContentDates, ContentRefusal, MAX_CONTENTS, Position};
use elzevir_app::koha_migration::{
    KohaContent, KohaContentsBatch, KohaContentsMigrated, KohaHtml, KohaTranslation,
};
use elzevir_app::page_address::PageSlug;
use elzevir_app::staff::StaffId;
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError};

/// `koha_keys.kind` of a news item, page or block.
const CONTENT_KEY: i64 = 7;

fn refused(refusal: ContentRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Content(refusal))
}

fn count(connection: &Connection, sql: &str) -> Result<usize, StoreError> {
    let count: i64 = connection.query_row(sql, [], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

/// Replaces what an earlier switch brought, then writes the batch, in the one
/// transaction of the command (item 24).
pub(crate) fn migrate(
    connection: &Connection,
    batch: &KohaContentsBatch,
    at: Timestamp,
) -> Result<KohaContentsMigrated, CommandFailed<WriteRefusal>> {
    let mut done = KohaContentsMigrated {
        replaced: connection
            .execute(
                "DELETE FROM contents WHERE id IN
                     (SELECT local_id FROM koha_keys WHERE kind = ?1)",
                params![CONTENT_KEY],
            )
            .map_err(StoreError::from)?,
        ..KohaContentsMigrated::default()
    };
    connection
        .execute(
            "DELETE FROM koha_keys WHERE kind = ?1",
            params![CONTENT_KEY],
        )
        .map_err(StoreError::from)?;
    let contents = count(connection, "SELECT count(*) FROM contents")?;
    if contents.saturating_add(batch.contents.len()) > MAX_CONTENTS {
        return Err(refused(ContentRefusal::Full));
    }
    for content in &batch.contents {
        let author = author(connection, content.author.as_deref())?;
        done.without_author += usize::from(content.author.is_some() && author.is_none());
        let body = keep(connection, &content.text, (author, at), &mut done)?;
        let id = write(connection, content, &body, author, at)?;
        for translation in &content.translations {
            let body = keep(connection, &translation.text, (author, at), &mut done)?;
            translate(connection, (id, translation), &body, (author, at))?;
            done.translations += 1;
        }
        match content.dates {
            ContentDates::News { .. } => done.news += 1,
            ContentDates::Page { .. } => done.pages += 1,
            ContentDates::Block(_) => done.blocks += 1,
        }
    }
    Ok(done)
}

/// Keeps the images `text` wrote into its HTML, once each, and gives it with their
/// addresses.
fn keep(
    connection: &Connection,
    text: &KohaHtml,
    (author, at): (Option<StaffId>, Timestamp),
    done: &mut KohaContentsMigrated,
) -> Result<String, CommandFailed<WriteRefusal>> {
    let mut urls = Vec::with_capacity(text.images.len());
    for image in &text.images {
        let known = connection
            .query_row(
                "SELECT id FROM content_images WHERE sha256 = ?1",
                params![image.sha256()],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map_err(StoreError::from)?;
        *if known.is_some() {
            &mut done.images_known
        } else {
            &mut done.images_added
        } += 1;
        let id = crate::content_images::add(connection, image, author, at)?;
        urls.push(id.url());
    }
    Ok(text.markdown(&urls).trim().to_owned())
}

/// What the content `id` says in another language (docs/specs/opac/language.md, item 25).
fn translate(
    connection: &Connection,
    (id, translation): (i64, &KohaTranslation),
    body: &str,
    (author, at): (Option<StaffId>, Timestamp),
) -> Result<(), StoreError> {
    connection.execute(
        "INSERT INTO content_translations
             (content_id, language, title, format, body, author_id, updated_at)
         VALUES (?1, ?2, ?3, 'markdown', ?4, ?5, ?6)",
        params![
            id,
            translation.language.tag(),
            translation.title.as_str(),
            body,
            author.map(|author| author.0),
            at.as_second()
        ],
    )?;
    Ok(())
}

/// The staff account with the login, if it is in the Elzevir.
fn author(connection: &Connection, login: Option<&str>) -> Result<Option<StaffId>, StoreError> {
    let Some(login) = login else {
        return Ok(None);
    };
    Ok(connection
        .query_row(
            "SELECT id FROM staff_accounts WHERE login = ?1",
            params![login],
            |row| row.get(0),
        )
        .optional()?
        .map(StaffId))
}

/// Writes the content and gives its number.
fn write(
    connection: &Connection,
    content: &KohaContent,
    body: &str,
    author: Option<StaffId>,
    at: Timestamp,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    let branch = match content.branch.as_deref() {
        Some(code) => Some(
            by_code(connection, Coded::Branch, code)?
                .ok_or_else(|| refused(ContentRefusal::UnknownBranch))?,
        ),
        None => None,
    };
    let (published, expires) = crate::contents::days(content.dates);
    let (state, on_home, in_footer, restricted) = crate::contents::page_columns(content.dates);
    // A page gets its address name from its title, in the order the switch writes them
    // (page-builder.md, item 36).
    let slug = match content.dates {
        ContentDates::Page { .. } => Some(crate::contents::page_slug(
            connection,
            None,
            content.title.as_str(),
            None,
        )?),
        ContentDates::News { .. } | ContentDates::Block(_) => None,
    };
    connection
        .execute(
            "INSERT INTO contents (kind, title, body, audience, branch_id, published_on,
                 expires_on, position, author_id, updated_at, place, slug, state, on_home,
                 in_footer, restricted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                content.dates.kind().as_str(),
                content.title.as_str(),
                body,
                content.audience.as_str(),
                branch,
                published,
                expires,
                content.position.map(Position::get),
                author.map(|author| author.0),
                at.as_second(),
                crate::contents::place(content.dates),
                slug.as_ref().map(PageSlug::as_str),
                state,
                on_home,
                in_footer,
                restricted
            ],
        )
        .map_err(StoreError::from)?;
    let id = connection.last_insert_rowid();
    connection
        .execute(
            "INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![CONTENT_KEY, content.koha_id.to_string(), id],
        )
        .map_err(StoreError::from)?;
    Ok(id)
}

/// The content that came from Koha's `additional_contents.id` `koha_id`, if the switch
/// brought it (page-builder.md, item 37).
pub(crate) fn local_id(
    connection: &Connection,
    koha_id: i64,
) -> rusqlite::Result<Option<elzevir_app::contents::ContentId>> {
    connection
        .query_row(
            "SELECT local_id FROM koha_keys WHERE kind = ?1 AND koha_key = ?2",
            params![CONTENT_KEY, koha_id.to_string()],
            |row| row.get(0).map(elzevir_app::contents::ContentId),
        )
        .optional()
}
