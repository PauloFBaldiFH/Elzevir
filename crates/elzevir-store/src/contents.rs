// SPDX-License-Identifier: GPL-3.0-or-later
//! News, pages and home page blocks on SQLite (docs/specs/interface/news-and-pages.md
//! and appearance.md, items 10 to 13).

use std::collections::HashMap;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::content_images::{ContentImage, ImageId};
use elzevir_app::content_translations::{StoredTranslation, WrittenLanguage};
use elzevir_app::contents::{
    BlockBranches, BlockPlace, Content, ContentAudience, ContentBody, ContentCommand, ContentDates,
    ContentDraft, ContentError, ContentFormat, ContentId, ContentKind, ContentLibrary,
    ContentOutput, ContentReader, ContentRefusal, ContentTitle, MAX_CONTENTS, PageLinks,
    PageReaders, PageState, Position, display_order,
};
use elzevir_app::page_address::PageSlug;
use elzevir_app::page_history::{PageVersion, VersionId, VersionLine};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::language::Language;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::content_translations::Written;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

const COLUMNS: &str = "contents.id, contents.kind, contents.title, contents.body,
     contents.audience, contents.branch_id, contents.published_on, contents.expires_on,
     contents.position, staff_accounts.login, contents.updated_at, contents.row_version,
     contents.place, contents.slug, contents.state, contents.on_home, contents.in_footer,
     contents.format, contents.restricted
     FROM contents LEFT JOIN staff_accounts ON staff_accounts.id = contents.author_id";

pub(crate) fn refused(refusal: ContentRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Content(refusal))
}

/// Applies a news and pages command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &ContentCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let output = match command {
        ContentCommand::Create {
            draft,
            slug,
            author,
            at,
        } => create(connection, draft, slug.as_ref(), *author, *at)?,
        ContentCommand::Update {
            id,
            row_version,
            draft,
            slug,
            author,
            at,
        } => update(
            connection,
            (*id, *row_version),
            (draft, slug.as_ref()),
            (*author, *at),
        )?,
        ContentCommand::SetPageState {
            id,
            row_version,
            state,
        } => set_page_state(connection, *id, *row_version, *state)?,
        ContentCommand::Remove { id, row_version } => {
            if stored_version(connection, *id)? != *row_version {
                return Err(refused(ContentRefusal::Stale));
            }
            connection
                .execute("DELETE FROM contents WHERE id = ?1", params![id.0])
                .map_err(StoreError::from)?;
            ContentOutput::Done
        }
        ContentCommand::Translate {
            id,
            language,
            row_version,
            said,
            author,
            at,
        } => {
            let written = Written {
                author: *author,
                at: *at,
            };
            crate::content_translations::write(
                connection,
                *id,
                *language,
                *row_version,
                said,
                &written,
            )?;
            ContentOutput::Done
        }
        ContentCommand::RemoveTranslation {
            id,
            language,
            row_version,
        } => {
            crate::content_translations::remove(connection, *id, *language, *row_version)?;
            ContentOutput::Done
        }
        ContentCommand::AddImage { image, author, at } => ContentOutput::Image(
            crate::content_images::add(connection, image, Some(*author), *at)?,
        ),
        ContentCommand::ForgetImages { uploaded_before } => {
            crate::content_images::forget(connection, *uploaded_before)?
        }
        ContentCommand::MigrateKoha { batch, at } => {
            ContentOutput::KohaMigrated(crate::koha_contents::migrate(connection, batch, *at)?)
        }
    };
    if !matches!(
        command,
        ContentCommand::AddImage { .. } | ContentCommand::ForgetImages { .. }
    ) {
        crate::page_index::announce(tx)?;
    }
    Ok(WriteOutput::Content(output))
}

/// Writes `draft` over the content, at the address asked for when it is a page.
fn update(
    connection: &Connection,
    (id, row_version): (ContentId, i64),
    (draft, slug): (&ContentDraft, Option<&PageSlug>),
    (author, at): (StaffId, Timestamp),
) -> Result<ContentOutput, CommandFailed<WriteRefusal>> {
    if stored_version(connection, id)? != row_version {
        return Err(refused(ContentRefusal::Stale));
    }
    check_branch(connection, draft.branch)?;
    check_images(connection, &draft.body)?;
    check_card_branches(connection, &draft.body)?;
    let slug = match draft.dates.kind() {
        ContentKind::Page => Some(page_slug(connection, Some(id), draft.title.as_str(), slug)?),
        ContentKind::News | ContentKind::Block => None,
    };
    rename(connection, id, slug.as_ref())?;
    crate::content_versions::keep(connection, id, draft)?;
    let (published, expires) = days(draft.dates);
    let (state, on_home, in_footer, restricted) = page_columns(draft.dates);
    connection
        .execute(
            "UPDATE contents SET kind = ?1, title = ?2, body = ?3, audience = ?4,
                 branch_id = ?5, published_on = ?6, expires_on = ?7, position = ?8,
                 author_id = ?9, updated_at = ?10, row_version = row_version + 1,
                 place = ?12, slug = ?13, state = ?14, on_home = ?15, in_footer = ?16,
                 format = ?17, restricted = ?18
             WHERE id = ?11",
            params![
                draft.dates.kind().as_str(),
                draft.title.as_str(),
                draft.body.stored(),
                draft.shown_on().as_str(),
                draft.branch.map(|branch| branch.0),
                published,
                expires,
                draft.position.map(Position::get),
                author.0,
                at.as_second(),
                id.0,
                place(draft.dates),
                slug.as_ref().map(PageSlug::as_str),
                state,
                on_home,
                in_footer,
                draft.body.format().as_str(),
                restricted
            ],
        )
        .map_err(StoreError::from)?;
    Ok(ContentOutput::Done)
}

/// Publishes a page or returns it to draft, changing nothing else (page-builder.md,
/// item 7).
fn set_page_state(
    connection: &Connection,
    id: ContentId,
    row_version: i64,
    state: PageState,
) -> Result<ContentOutput, CommandFailed<WriteRefusal>> {
    if stored_version(connection, id)? != row_version {
        return Err(refused(ContentRefusal::Stale));
    }
    // Only a page has a state; any other content is no page to publish.
    let changed = connection
        .execute(
            "UPDATE contents SET state = ?1, row_version = row_version + 1
             WHERE id = ?2 AND kind = 'page'",
            params![state.as_str(), id.0],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(ContentRefusal::NotFound));
    }
    Ok(ContentOutput::Done)
}

fn create(
    connection: &Connection,
    draft: &ContentDraft,
    slug: Option<&PageSlug>,
    author: StaffId,
    at: Timestamp,
) -> Result<ContentOutput, CommandFailed<WriteRefusal>> {
    let count: i64 = connection
        .query_row("SELECT count(*) FROM contents", [], |row| row.get(0))
        .map_err(StoreError::from)?;
    if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_CONTENTS {
        return Err(refused(ContentRefusal::Full));
    }
    check_branch(connection, draft.branch)?;
    check_images(connection, &draft.body)?;
    check_card_branches(connection, &draft.body)?;
    let slug = match draft.dates.kind() {
        ContentKind::Page => {
            let slug = page_slug(connection, None, draft.title.as_str(), slug)?;
            take_former(connection, &slug)?;
            Some(slug)
        }
        ContentKind::News | ContentKind::Block => None,
    };
    let (published, expires) = days(draft.dates);
    let (state, on_home, in_footer, restricted) = page_columns(draft.dates);
    connection
        .execute(
            "INSERT INTO contents (kind, title, body, audience, branch_id, published_on,
                 expires_on, position, author_id, updated_at, place, slug, state, on_home,
                 in_footer, format, restricted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                draft.dates.kind().as_str(),
                draft.title.as_str(),
                draft.body.stored(),
                draft.shown_on().as_str(),
                draft.branch.map(|branch| branch.0),
                published,
                expires,
                draft.position.map(Position::get),
                author.0,
                at.as_second(),
                place(draft.dates),
                slug.as_ref().map(PageSlug::as_str),
                state,
                on_home,
                in_footer,
                draft.body.format().as_str(),
                restricted
            ],
        )
        .map_err(StoreError::from)?;
    Ok(ContentOutput::Created(ContentId(
        connection.last_insert_rowid(),
    )))
}

/// The address name a page gets (page-builder.md, item 1): the one typed, refused when
/// another page has it; else the one `page` has; else one made from the title, or
/// `page-{id}`, followed by `-2`, `-3` and so on until no page has it now or had it before.
pub(crate) fn page_slug(
    connection: &Connection,
    page: Option<ContentId>,
    title: &str,
    typed: Option<&PageSlug>,
) -> Result<PageSlug, CommandFailed<WriteRefusal>> {
    let other_has = |slug: &PageSlug| -> Result<bool, StoreError> {
        Ok(connection
            .query_row(
                "SELECT 1 FROM contents WHERE slug = ?1 AND id IS NOT ?2",
                params![slug.as_str(), page.map(|page| page.0)],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    };
    if let Some(typed) = typed {
        return if other_has(typed)? {
            Err(refused(ContentRefusal::SlugTaken))
        } else {
            Ok(typed.clone())
        };
    }
    if let Some(page) = page {
        let current: Option<String> = connection
            .query_row(
                "SELECT slug FROM contents WHERE id = ?1",
                params![page.0],
                |row| row.get(0),
            )
            .optional()
            .map_err(StoreError::from)?
            .flatten();
        if let Some(current) = current.and_then(|current| PageSlug::new(&current).ok()) {
            return Ok(current);
        }
    }
    let base = match PageSlug::from_title(title) {
        Some(base) => base,
        // A new row takes the next id, as the writer is the only one adding rows.
        None => PageSlug::numbered(match page {
            Some(page) => page,
            None => ContentId(
                connection
                    .query_row("SELECT coalesce(max(id), 0) + 1 FROM contents", [], |row| {
                        row.get(0)
                    })
                    .map_err(StoreError::from)?,
            ),
        }),
    };
    let was_taken = |slug: &PageSlug| -> Result<bool, StoreError> {
        Ok(connection
            .query_row(
                "SELECT 1 FROM page_former_slugs WHERE slug = ?1",
                params![slug.as_str()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    };
    Ok(first_free(&base, |slug| {
        Ok(other_has(slug)? || was_taken(slug)?)
    })?)
}

/// `base`, or the first of `base-2`, `base-3`… for which `taken` is false. The search
/// stops after twice [`MAX_CONTENTS`] names; the unique index then refuses the last one
/// tried, so a name is never given twice.
fn first_free(
    base: &PageSlug,
    mut taken: impl FnMut(&PageSlug) -> Result<bool, StoreError>,
) -> Result<PageSlug, StoreError> {
    if !taken(base)? {
        return Ok(base.clone());
    }
    let mut candidate = base.clone();
    for number in 2..=MAX_CONTENTS.saturating_mul(2) {
        candidate = base.with_suffix(number);
        if !taken(&candidate)? {
            return Ok(candidate);
        }
    }
    Ok(candidate)
}

/// A former name typed for another page now belongs to it (page-builder.md, item 2).
fn take_former(connection: &Connection, slug: &PageSlug) -> Result<(), StoreError> {
    connection.execute(
        "DELETE FROM page_former_slugs WHERE slug = ?1",
        params![slug.as_str()],
    )?;
    Ok(())
}

/// Keeps the name `page` had as a former name when it changes (page-builder.md, item 2).
fn rename(
    connection: &Connection,
    page: ContentId,
    slug: Option<&PageSlug>,
) -> Result<(), StoreError> {
    let Some(slug) = slug else {
        return Ok(());
    };
    take_former(connection, slug)?;
    connection.execute(
        "INSERT OR REPLACE INTO page_former_slugs (slug, page_id)
             SELECT slug, id FROM contents WHERE id = ?1 AND slug IS NOT NULL AND slug <> ?2",
        params![page.0, slug.as_str()],
    )?;
    Ok(())
}

/// Migration 118: gives every page a name from its title, in the order of their numbers
/// (page-builder.md, item 6).
pub(crate) fn backfill_slugs(tx: &rusqlite::Transaction<'_>) -> Result<(), StoreError> {
    let pages: Vec<(i64, String)> = {
        let mut statement =
            tx.prepare("SELECT id, title FROM contents WHERE kind = 'page' ORDER BY id")?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?
    };
    let mut given = std::collections::HashSet::new();
    for (id, title) in pages {
        let base =
            PageSlug::from_title(&title).unwrap_or_else(|| PageSlug::numbered(ContentId(id)));
        let slug = first_free(&base, |slug| Ok(given.contains(slug.as_str())))?;
        tx.execute(
            "UPDATE contents SET slug = ?1 WHERE id = ?2",
            params![slug.as_str(), id],
        )?;
        given.insert(slug.as_str().to_owned());
    }
    Ok(())
}

/// The stored publication and expiry days, as civil dates.
pub(crate) fn days(dates: ContentDates) -> (Option<String>, Option<String>) {
    match dates {
        ContentDates::News { published, expires } => (
            Some(published.to_string()),
            expires.map(|day| day.to_string()),
        ),
        ContentDates::Page { first, last, .. } => (
            first.map(|day| day.to_string()),
            last.map(|day| day.to_string()),
        ),
        ContentDates::Block(_) => (None, None),
    }
}

/// A page's `state`, `on_home` and `in_footer`, which news and blocks have none of
/// (page-builder.md, item 6), and `restricted`, which only a page may be
/// (docs/specs/opac/restricted-pages.md, item 1).
pub(crate) fn page_columns(
    dates: ContentDates,
) -> (Option<&'static str>, Option<bool>, Option<bool>, bool) {
    match dates {
        ContentDates::Page { state, links, .. } => (
            Some(state.as_str()),
            Some(links.home),
            Some(links.footer),
            dates.restricted(),
        ),
        ContentDates::News { .. } | ContentDates::Block(_) => (None, None, None, false),
    }
}

/// Migration 418: adds whether only who signed in reads a page, no page at first.
pub(crate) fn add_restricted_column(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing_to(
        connection,
        "contents",
        &[(
            "restricted",
            "ALTER TABLE contents ADD COLUMN restricted INTEGER NOT NULL DEFAULT 0
             CHECK (restricted = 0 OR (restricted = 1 AND kind = 'page'
                    AND audience <> 'staff' AND in_footer IS NOT 1))",
        )],
    )
}

/// The stored place of a block; `None` for news and pages.
pub(crate) fn place(dates: ContentDates) -> Option<&'static str> {
    match dates {
        ContentDates::Block(place) => Some(place.as_str()),
        ContentDates::News { .. } | ContentDates::Page { .. } => None,
    }
}

/// Refuses a branch that does not exist before the foreign key would fail the command.
fn check_branch(
    connection: &Connection,
    branch: Option<BranchId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(branch) = branch else {
        return Ok(());
    };
    let exists = connection
        .query_row(
            "SELECT 1 FROM branches WHERE id = ?1",
            params![branch.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(StoreError::from)?;
    exists.ok_or_else(|| refused(ContentRefusal::UnknownBranch))
}

/// Refuses a document whose card shows the contact of a branch that does not exist
/// (page-builder.md, item 28). A branch removed later only leaves its card out.
pub(crate) fn check_card_branches(
    connection: &Connection,
    body: &ContentBody,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let ContentBody::Blocks(document) = body else {
        return Ok(());
    };
    for (block, branch) in document.branches() {
        let exists = connection
            .query_row(
                "SELECT 1 FROM branches WHERE id = ?1",
                params![branch.0],
                |_| Ok(()),
            )
            .optional()
            .map_err(StoreError::from)?;
        if exists.is_none() {
            return Err(refused(ContentRefusal::MissingBranch { block }));
        }
    }
    Ok(())
}

/// Refuses a document whose block shows an image the server no longer keeps
/// (page-builder.md, item 13). Markdown keeps its rule: an image it names that is gone
/// is simply not shown.
pub(crate) fn check_images(
    connection: &Connection,
    body: &ContentBody,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let ContentBody::Blocks(document) = body else {
        return Ok(());
    };
    for (block, image) in document.images() {
        let kept = connection
            .query_row(
                "SELECT 1 FROM content_images WHERE id = ?1",
                params![image.0],
                |_| Ok(()),
            )
            .optional()
            .map_err(StoreError::from)?;
        if kept.is_none() {
            return Err(refused(ContentRefusal::MissingImage { block }));
        }
    }
    Ok(())
}

fn stored_version(
    connection: &Connection,
    id: ContentId,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    connection
        .query_row(
            "SELECT row_version FROM contents WHERE id = ?1",
            params![id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?
        .ok_or_else(|| refused(ContentRefusal::NotFound))
}

fn unexpected(index: usize, detail: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, detail.into())
}

fn dates(row: &Row<'_>) -> rusqlite::Result<ContentDates> {
    let kind: String = row.get(1)?;
    let day = |index: usize| -> rusqlite::Result<Option<Date>> {
        row.get::<_, Option<String>>(index)?
            .map(|day| {
                day.parse()
                    .map_err(|_| unexpected(index, format!("unexpected content day `{day}`")))
            })
            .transpose()
    };
    match ContentKind::from_name(&kind) {
        Some(ContentKind::Page) => {
            let state: Option<String> = row.get(14)?;
            let state = state
                .as_deref()
                .and_then(PageState::from_name)
                .ok_or_else(|| unexpected(14, format!("unexpected page state `{state:?}`")))?;
            let links = PageLinks {
                home: row.get::<_, Option<bool>>(15)?.unwrap_or(false),
                footer: row.get::<_, Option<bool>>(16)?.unwrap_or(false),
            };
            let readers = if row.get(18)? {
                PageReaders::SignedIn
            } else {
                PageReaders::Everyone
            };
            ContentDates::page(state, day(6)?, day(7)?, links)
                .map(|page| page.read_by(readers))
                .map_err(|error| unexpected(7, error.to_string()))
        }
        Some(ContentKind::Block) => {
            let place: Option<String> = row.get(12)?;
            place
                .as_deref()
                .and_then(BlockPlace::from_name)
                .map(ContentDates::Block)
                .ok_or_else(|| unexpected(12, format!("unexpected block place `{place:?}`")))
        }
        Some(ContentKind::News) => {
            let published =
                day(6)?.ok_or_else(|| unexpected(6, "a news item without its day".to_owned()))?;
            ContentDates::news(published, day(7)?).map_err(|error| unexpected(7, error.to_string()))
        }
        None => Err(unexpected(1, format!("unexpected content kind `{kind}`"))),
    }
}

/// The body column read in the row's format.
fn body_of(row: &Row<'_>, stored: &str) -> rusqlite::Result<ContentBody> {
    let format: String = row.get(17)?;
    let format = ContentFormat::from_name(&format)
        .ok_or_else(|| unexpected(17, format!("unexpected content format `{format}`")))?;
    ContentBody::read(format, stored).map_err(|error| unexpected(3, error))
}

fn content(row: &Row<'_>) -> rusqlite::Result<Content> {
    let title: String = row.get(2)?;
    let body: String = row.get(3)?;
    let audience: String = row.get(4)?;
    let position: Option<i64> = row.get(8)?;
    let updated_at: i64 = row.get(10)?;
    Ok(Content {
        id: ContentId(row.get(0)?),
        draft: ContentDraft {
            dates: dates(row)?,
            title: ContentTitle::new(&title).map_err(|error| unexpected(2, error.to_string()))?,
            body: body_of(row, &body)?,
            audience: ContentAudience::from_name(&audience)
                .ok_or_else(|| unexpected(4, format!("unexpected audience `{audience}`")))?,
            branch: row.get::<_, Option<i64>>(5)?.map(BranchId),
            position: position
                .map(Position::new)
                .transpose()
                .map_err(|error| unexpected(8, error.to_string()))?,
        },
        language: None,
        slug: row
            .get::<_, Option<String>>(13)?
            .map(|slug| PageSlug::new(&slug).map_err(|error| unexpected(13, error.to_string())))
            .transpose()?,
        author: row.get(9)?,
        updated_at: Timestamp::from_second(updated_at)
            .map_err(|error| unexpected(10, error.to_string()))?,
        row_version: row.get(11)?,
    })
}

/// One content as stored, in its own words.
pub(crate) fn one(connection: &Connection, id: ContentId) -> rusqlite::Result<Option<Content>> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} WHERE contents.id = ?1"),
            params![id.0],
            content,
        )
        .optional()
}

impl ContentLibrary for ElzevirStore {
    fn contents(&self) -> Result<Vec<Content>, ContentError> {
        let mut contents = self
            .readers()
            .read(|c| {
                let mut statement = c.prepare_cached(&format!("SELECT {COLUMNS}"))?;
                statement
                    .query_map([], content)?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))?;
        contents.sort_by(display_order);
        Ok(contents)
    }

    fn content(&self, id: ContentId) -> Result<Option<Content>, ContentError> {
        self.readers()
            .read(|c| one(c, id))
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))
    }

    fn visible(&self, reader: ContentReader, today: Date) -> Result<Vec<Content>, ContentError> {
        let [first, second] = reader.audiences();
        let (every, patron, chosen) = match reader {
            ContentReader::Staff | ContentReader::OpacAnyBranch => (true, None, None),
            ContentReader::Opac { patron, .. } => (false, patron.map(|patron| patron.0), None),
            ContentReader::OpacBranch(branch) => (false, None, branch.map(|branch| branch.0)),
        };
        // The audience and the branch are picked here; the days by `Content::shown`, the
        // one place that rule lives. A patron who is gone has no branch, so they see
        // only the contents for every branch.
        let mut contents = self
            .readers()
            .read(|c| {
                let mut statement = c.prepare_cached(&format!(
                    "SELECT {COLUMNS}
                     WHERE contents.kind <> 'block' AND contents.audience IN (?1, ?2)
                       AND (?3 OR contents.branch_id IS NULL
                            OR contents.branch_id = ?5
                            OR contents.branch_id = (SELECT branch_id FROM patrons WHERE id = ?4))
                       AND (?6 OR contents.restricted = 0)"
                ))?;
                statement
                    .query_map(
                        params![
                            first.as_str(),
                            second.as_str(),
                            every,
                            patron,
                            chosen,
                            reader.restricted()
                        ],
                        content,
                    )?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))?;
        contents.retain(|content| content.shown(today));
        contents.sort_by(display_order);
        Ok(contents)
    }

    fn blocks(
        &self,
        place: BlockPlace,
        patron: Option<PatronId>,
    ) -> Result<Vec<Content>, ContentError> {
        let (any, patron) = match place.branches() {
            BlockBranches::Any => (true, None),
            BlockBranches::Reader => (false, patron.map(|patron| patron.0)),
            BlockBranches::Every | BlockBranches::Chosen => (false, None),
        };
        self.read_blocks(place, any, patron, None)
    }

    fn branch_blocks(
        &self,
        place: BlockPlace,
        branch: BranchId,
    ) -> Result<Vec<Content>, ContentError> {
        self.read_blocks(place, false, None, Some(branch.0))
    }

    fn former_page(&self, name: &str) -> Result<Option<ContentId>, ContentError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT page_id FROM page_former_slugs WHERE slug = ?1",
                    params![name],
                    |row| row.get(0).map(ContentId),
                )
                .optional()
            })
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))
    }

    fn koha_content(&self, koha_id: i64) -> Result<Option<ContentId>, ContentError> {
        self.readers()
            .read(|c| crate::koha_contents::local_id(c, koha_id))
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))
    }

    fn image(&self, id: ImageId) -> Result<Option<ContentImage>, ContentError> {
        self.readers()
            .read(|c| crate::content_images::read(c, id))
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))
    }

    fn image_restricted(&self, id: ImageId) -> Result<bool, ContentError> {
        self.readers()
            .read(|c| crate::content_images::restricted(c, id))
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))
    }

    fn versions(&self, page: ContentId) -> Result<Vec<VersionLine>, ContentError> {
        self.readers()
            .read(|c| crate::content_versions::lines(c, page))
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))
    }

    fn version(
        &self,
        page: ContentId,
        version: VersionId,
    ) -> Result<Option<PageVersion>, ContentError> {
        self.readers()
            .read(|c| crate::content_versions::read(c, page, version))
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))
    }

    fn said_in(
        &self,
        language: Language,
        mut contents: Vec<Content>,
    ) -> Result<Vec<Content>, ContentError> {
        self.readers()
            .read(|c| crate::content_translations::say_in(c, language, &mut contents))
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))?;
        contents.sort_by(display_order);
        Ok(contents)
    }

    fn translations(&self, content: ContentId) -> Result<Vec<StoredTranslation>, ContentError> {
        self.readers()
            .read(|c| crate::content_translations::of_content(c, content))
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))
    }

    fn written_languages(&self) -> Result<HashMap<ContentId, Vec<WrittenLanguage>>, ContentError> {
        self.readers()
            .read(crate::content_translations::languages)
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))
    }

    fn change(
        &self,
        actor: StaffId,
        command: ContentCommand,
    ) -> Result<ContentOutput, ContentError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Content(command))
            .map_err(|error| match error {
                SubmitError::Busy => ContentError::Busy,
                SubmitError::Closed => ContentError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Content(output)) => Ok(output),
            Ok(_) => Err(ContentError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Content(refusal))) => {
                Err(ContentError::Refused(refusal))
            }
            Err(failure) => Err(ContentError::Unavailable(failure.to_string())),
        }
    }
}

impl ElzevirStore {
    /// The blocks of `place`: of any branch when `any`, else those for every branch, of
    /// `patron`'s home branch and of `branch`.
    fn read_blocks(
        &self,
        place: BlockPlace,
        any: bool,
        patron: Option<i64>,
        branch: Option<i64>,
    ) -> Result<Vec<Content>, ContentError> {
        let mut blocks = self
            .readers()
            .read(|c| {
                let mut statement = c.prepare_cached(&format!(
                    "SELECT {COLUMNS}
                     WHERE contents.kind = 'block' AND contents.place = ?1
                       AND (?2 OR contents.branch_id IS NULL
                            OR contents.branch_id = (SELECT branch_id FROM patrons WHERE id = ?3)
                            OR contents.branch_id = ?4)"
                ))?;
                statement
                    .query_map(params![place.as_str(), any, patron, branch], content)?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))?;
        blocks.sort_by(display_order);
        Ok(blocks)
    }
}
