// SPDX-License-Identifier: GPL-3.0-or-later
//! News, pages and home page blocks on SQLite (docs/specs/interface/news-and-pages.md
//! and appearance.md, items 10 to 13).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::content_images::{ContentImage, ImageId};
use elzevir_app::contents::{
    BlockBranches, BlockPlace, Content, ContentAudience, ContentCommand, ContentDates,
    ContentDraft, ContentError, ContentId, ContentKind, ContentLibrary, ContentOutput,
    ContentReader, ContentRefusal, ContentText, ContentTitle, MAX_CONTENTS, Position,
    display_order,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

const COLUMNS: &str = "contents.id, contents.kind, contents.title, contents.body,
     contents.audience, contents.branch_id, contents.published_on, contents.expires_on,
     contents.position, staff_accounts.login, contents.updated_at, contents.row_version,
     contents.place
     FROM contents LEFT JOIN staff_accounts ON staff_accounts.id = contents.author_id";

fn refused(refusal: ContentRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Content(refusal))
}

/// Applies a news and pages command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &ContentCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let output = match command {
        ContentCommand::Create { draft, author, at } => create(connection, draft, *author, *at)?,
        ContentCommand::Update {
            id,
            row_version,
            draft,
            author,
            at,
        } => {
            if stored_version(connection, *id)? != *row_version {
                return Err(refused(ContentRefusal::Stale));
            }
            check_branch(connection, draft.branch)?;
            let (published, expires) = days(draft.dates);
            connection
                .execute(
                    "UPDATE contents SET kind = ?1, title = ?2, body = ?3, audience = ?4,
                         branch_id = ?5, published_on = ?6, expires_on = ?7, position = ?8,
                         author_id = ?9, updated_at = ?10, row_version = row_version + 1,
                         place = ?12
                     WHERE id = ?11",
                    params![
                        draft.dates.kind().as_str(),
                        draft.title.as_str(),
                        draft.text.as_str(),
                        draft.shown_on().as_str(),
                        draft.branch.map(|branch| branch.0),
                        published,
                        expires,
                        draft.position.map(Position::get),
                        author.0,
                        at.as_second(),
                        id.0,
                        place(draft.dates)
                    ],
                )
                .map_err(StoreError::from)?;
            ContentOutput::Done
        }
        ContentCommand::Remove { id, row_version } => {
            if stored_version(connection, *id)? != *row_version {
                return Err(refused(ContentRefusal::Stale));
            }
            connection
                .execute("DELETE FROM contents WHERE id = ?1", params![id.0])
                .map_err(StoreError::from)?;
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
    Ok(WriteOutput::Content(output))
}

fn create(
    connection: &Connection,
    draft: &ContentDraft,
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
    let (published, expires) = days(draft.dates);
    connection
        .execute(
            "INSERT INTO contents (kind, title, body, audience, branch_id, published_on,
                 expires_on, position, author_id, updated_at, place)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                draft.dates.kind().as_str(),
                draft.title.as_str(),
                draft.text.as_str(),
                draft.shown_on().as_str(),
                draft.branch.map(|branch| branch.0),
                published,
                expires,
                draft.position.map(Position::get),
                author.0,
                at.as_second(),
                place(draft.dates)
            ],
        )
        .map_err(StoreError::from)?;
    Ok(ContentOutput::Created(ContentId(
        connection.last_insert_rowid(),
    )))
}

/// The stored publication and expiry days, as civil dates.
pub(crate) fn days(dates: ContentDates) -> (Option<String>, Option<String>) {
    match dates {
        ContentDates::News { published, expires } => (
            Some(published.to_string()),
            expires.map(|day| day.to_string()),
        ),
        ContentDates::Page | ContentDates::Block(_) => (None, None),
    }
}

/// The stored place of a block; `None` for news and pages.
pub(crate) fn place(dates: ContentDates) -> Option<&'static str> {
    match dates {
        ContentDates::Block(place) => Some(place.as_str()),
        ContentDates::News { .. } | ContentDates::Page => None,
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
        Some(ContentKind::Page) => Ok(ContentDates::Page),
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
            text: ContentText::new(&body).map_err(|error| unexpected(3, error.to_string()))?,
            audience: ContentAudience::from_name(&audience)
                .ok_or_else(|| unexpected(4, format!("unexpected audience `{audience}`")))?,
            branch: row.get::<_, Option<i64>>(5)?.map(BranchId),
            position: position
                .map(Position::new)
                .transpose()
                .map_err(|error| unexpected(8, error.to_string()))?,
        },
        author: row.get(9)?,
        updated_at: Timestamp::from_second(updated_at)
            .map_err(|error| unexpected(10, error.to_string()))?,
        row_version: row.get(11)?,
    })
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
            .read(|c| {
                c.query_row(
                    &format!("SELECT {COLUMNS} WHERE contents.id = ?1"),
                    params![id.0],
                    content,
                )
                .optional()
            })
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))
    }

    fn visible(&self, reader: ContentReader, today: Date) -> Result<Vec<Content>, ContentError> {
        let [first, second] = reader.audiences();
        let (staff, patron) = match reader {
            ContentReader::Staff => (true, None),
            ContentReader::Opac { patron } => (false, patron.map(|patron| patron.0)),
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
                            OR contents.branch_id = (SELECT branch_id FROM patrons WHERE id = ?4))"
                ))?;
                statement
                    .query_map(
                        params![first.as_str(), second.as_str(), staff, patron],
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
            BlockBranches::Every => (false, None),
        };
        let mut blocks = self
            .readers()
            .read(|c| {
                let mut statement = c.prepare_cached(&format!(
                    "SELECT {COLUMNS}
                     WHERE contents.kind = 'block' AND contents.place = ?1
                       AND (?2 OR contents.branch_id IS NULL
                            OR contents.branch_id = (SELECT branch_id FROM patrons WHERE id = ?3))"
                ))?;
                statement
                    .query_map(params![place.as_str(), any, patron], content)?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|error: rusqlite::Error| ContentError::Unavailable(error.to_string()))?;
        blocks.sort_by(display_order);
        Ok(blocks)
    }

    fn image(&self, id: ImageId) -> Result<Option<ContentImage>, ContentError> {
        self.readers()
            .read(|c| crate::content_images::read(c, id))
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
