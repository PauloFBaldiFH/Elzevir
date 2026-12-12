// SPDX-License-Identifier: GPL-3.0-or-later
//! Library images on SQLite (docs/specs/circulation/patron-cards.md, items 7 to 10).
//!
//! [`ImageFile::read`] checks a file before a command carries it; names already taken, the
//! version read and the limit of [`MAX_LIBRARY_IMAGES`] are checked here, in the command's
//! transaction.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::print_settings::{
    ImageCommand, ImageFile, LibraryImageId, LibraryImageType, MAX_LIBRARY_IMAGES,
    PrintSettingsOutput, PrintSettingsRefusal, RowState, ServedImage, StoredImage,
    checked_image_name,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, StoreError};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: PrintSettingsRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::PrintSettings(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies an image command.
pub(crate) fn apply(
    connection: &Connection,
    command: &ImageCommand,
) -> Checked<PrintSettingsOutput> {
    match command {
        ImageCommand::Add { name, file } => add(connection, name, file),
        ImageCommand::Edit {
            id,
            row_version,
            name,
            file,
        } => edit(connection, *id, *row_version, name, file.as_ref()),
        ImageCommand::SetState {
            id,
            row_version,
            state,
        } => set_state(connection, *id, *row_version, *state),
        ImageCommand::Delete { id, row_version } => delete(connection, *id, *row_version),
    }
}

/// Refuses an unknown image, or one changed since `row_version` was read.
fn current(connection: &Connection, id: LibraryImageId, row_version: i64) -> Checked<()> {
    let stored: Option<i64> = connection
        .query_row(
            "SELECT row_version FROM print_images WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match stored {
        None => Err(refused(PrintSettingsRefusal::UnknownImage(id))),
        Some(stored) if stored != row_version => Err(refused(PrintSettingsRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

/// Refuses a name another image has, ignoring case. `SQLite`'s `NOCASE` folds only ASCII
/// letters, so names are compared here, with every letter folded ("Brasão" and "BRASÃO"
/// are one name); a library keeps at most 50 images, so reading them all is cheap.
fn name_free(connection: &Connection, name: &str, except: Option<LibraryImageId>) -> Checked<()> {
    let folded = name.to_lowercase();
    let mut statement = connection
        .prepare("SELECT name FROM print_images WHERE id IS NOT ?1")
        .map_err(storage)?;
    let names = statement
        .query_map([except.map(|id| id.0)], |row| row.get::<_, String>(0))
        .map_err(storage)?;
    for other in names {
        if other.map_err(storage)?.to_lowercase() == folded {
            return Err(refused(PrintSettingsRefusal::NameTaken));
        }
    }
    Ok(())
}

/// Adds an image, unless the library keeps [`MAX_LIBRARY_IMAGES`] already (item 8).
fn add(connection: &Connection, name: &str, file: &ImageFile) -> Checked<PrintSettingsOutput> {
    let name = checked_image_name(name).map_err(refused)?;
    let kept: i64 = connection
        .query_row("SELECT count(*) FROM print_images", [], |row| row.get(0))
        .map_err(storage)?;
    if usize::try_from(kept).unwrap_or(usize::MAX) >= MAX_LIBRARY_IMAGES {
        return Err(refused(PrintSettingsRefusal::TooManyImages));
    }
    name_free(connection, &name, None)?;
    connection
        .execute(
            "INSERT INTO print_images (name, media_type, bytes, sha256, width, height)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                name,
                file.kind().media_type(),
                file.bytes(),
                file.sha256(),
                file.width(),
                file.height(),
            ],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::ImageSaved {
        id: LibraryImageId(connection.last_insert_rowid()),
        row_version: 1,
    })
}

/// Renames an image, and gives it `file` when there is one (item 9).
fn edit(
    connection: &Connection,
    id: LibraryImageId,
    row_version: i64,
    name: &str,
    file: Option<&ImageFile>,
) -> Checked<PrintSettingsOutput> {
    current(connection, id, row_version)?;
    let name = checked_image_name(name).map_err(refused)?;
    name_free(connection, &name, Some(id))?;
    connection
        .execute(
            "UPDATE print_images SET name = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![id.0, name],
        )
        .map_err(storage)?;
    if let Some(file) = file {
        connection
            .execute(
                "UPDATE print_images SET media_type = ?2, bytes = ?3, sha256 = ?4, width = ?5,
                     height = ?6
                 WHERE id = ?1",
                params![
                    id.0,
                    file.kind().media_type(),
                    file.bytes(),
                    file.sha256(),
                    file.width(),
                    file.height(),
                ],
            )
            .map_err(storage)?;
    }
    Ok(PrintSettingsOutput::ImageSaved {
        id,
        row_version: row_version + 1,
    })
}

/// Retires an image or brings it back (item 9).
fn set_state(
    connection: &Connection,
    id: LibraryImageId,
    row_version: i64,
    state: RowState,
) -> Checked<PrintSettingsOutput> {
    current(connection, id, row_version)?;
    connection
        .execute(
            "UPDATE print_images SET state = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![id.0, state.code()],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::ImageSaved {
        id,
        row_version: row_version + 1,
    })
}

/// Deletes an image no card design places (item 9).
fn delete(
    connection: &Connection,
    id: LibraryImageId,
    row_version: i64,
) -> Checked<PrintSettingsOutput> {
    current(connection, id, row_version)?;
    let designs = crate::card_designs::placing_image(connection, id).map_err(storage)?;
    if designs > 0 {
        return Err(refused(PrintSettingsRefusal::ImageInUse { designs }));
    }
    connection
        .execute("DELETE FROM print_images WHERE id = ?1", [id.0])
        .map_err(storage)?;
    crate::koha_print_settings::forget(connection, crate::koha_print_settings::IMAGE_KEY, id.0)
        .map_err(storage)?;
    Ok(PrintSettingsOutput::ImageDeleted(id))
}

fn unknown_code(column: usize, code: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Text,
        format!("unknown code {code}").into(),
    )
}

fn kind_at(row: &Row<'_>, column: usize) -> Result<LibraryImageType, rusqlite::Error> {
    let code: String = row.get(column)?;
    LibraryImageType::from_media_type(&code).ok_or_else(|| unknown_code(column, &code))
}

/// The columns of a listed image; the last counts the card designs that place it, with
/// the query of [`crate::card_designs::PLACING_IMAGE`] on this row.
macro_rules! image_columns {
    () => {
        "SELECT i.id, i.row_version, i.name, i.state, i.media_type, length(i.bytes), i.width,
             i.height,
             (SELECT count(*) FROM card_designs d
              WHERE EXISTS (SELECT 1 FROM json_each(d.design, '$.elements') e
                            WHERE json_extract(e.value, '$.Image.image') = i.id))
         FROM print_images i"
    };
}

const ALL: &str = concat!(image_columns!(), " ORDER BY i.name, i.id");

const ONE: &str = concat!(image_columns!(), " WHERE i.id = ?1");

fn image_row(row: &Row<'_>) -> Result<StoredImage, rusqlite::Error> {
    let state: String = row.get(3)?;
    Ok(StoredImage {
        id: LibraryImageId(row.get(0)?),
        row_version: row.get(1)?,
        name: row.get(2)?,
        state: RowState::from_code(&state).ok_or_else(|| unknown_code(3, &state))?,
        kind: kind_at(row, 4)?,
        bytes: row.get(5)?,
        width: row.get(6)?,
        height: row.get(7)?,
        designs: row.get(8)?,
    })
}

/// Every image, by name without regard to case, then by number.
pub(crate) fn read_all(connection: &Connection) -> Result<Vec<StoredImage>, rusqlite::Error> {
    let mut statement = connection.prepare(ALL)?;
    statement.query_map([], image_row)?.collect()
}

/// One image, without its bytes.
pub(crate) fn read_one(
    connection: &Connection,
    id: LibraryImageId,
) -> Result<Option<StoredImage>, rusqlite::Error> {
    connection.query_row(ONE, [id.0], image_row).optional()
}

/// One image's file.
pub(crate) fn read_file(
    connection: &Connection,
    id: LibraryImageId,
) -> Result<Option<ServedImage>, rusqlite::Error> {
    connection
        .query_row(
            "SELECT media_type, bytes FROM print_images WHERE id = ?1",
            [id.0],
            |row| {
                Ok(ServedImage {
                    kind: kind_at(row, 0)?,
                    bytes: row.get(1)?,
                })
            },
        )
        .optional()
}
