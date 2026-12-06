// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's name, logo and accent on SQLite (docs/specs/interface/appearance.md,
//! items 1 to 8).

use elzevir_app::appearance::{
    Accent, Appearance, AppearanceCommand, AppearanceError, AppearanceOutput, AppearanceRefusal,
    AppearanceSettings, LibraryName,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::content_images::ImageId;
use elzevir_app::contents::ContentRefusal;
use elzevir_app::staff::StaffId;
use rusqlite::types::Type;
use rusqlite::{Connection, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

fn refused(refusal: AppearanceRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Appearance(refusal))
}

/// Applies an appearance command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &AppearanceCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let output = match command {
        AppearanceCommand::Save {
            name,
            accent,
            row_version,
        } => {
            let changed = connection
                .execute(
                    "UPDATE appearance SET name = ?1, accent = ?2, row_version = row_version + 1
                     WHERE id = 1 AND row_version = ?3",
                    params![
                        name.as_ref().map(LibraryName::as_str),
                        accent.as_str(),
                        row_version
                    ],
                )
                .map_err(StoreError::from)?;
            if changed == 0 {
                return Err(refused(AppearanceRefusal::Stale));
            }
            AppearanceOutput::Done
        }
        AppearanceCommand::SetLogo { image, author, at } => {
            let kept =
                match crate::content_images::add(connection, image.image(), Some(*author), *at) {
                    Ok(id) => id,
                    Err(CommandFailed::Rejected(WriteRefusal::Content(
                        ContentRefusal::ImagesFull,
                    ))) => {
                        return Err(refused(AppearanceRefusal::ImagesFull));
                    }
                    Err(failure) => return Err(failure),
                };
            set_logo(connection, Some(kept))?;
            AppearanceOutput::Logo(kept)
        }
        AppearanceCommand::RemoveLogo => {
            set_logo(connection, None)?;
            AppearanceOutput::Done
        }
        AppearanceCommand::MigrateKohaName(name) => {
            connection
                .execute(
                    "UPDATE appearance SET name = ?1, row_version = row_version + 1 WHERE id = 1",
                    params![name.as_str()],
                )
                .map_err(StoreError::from)?;
            AppearanceOutput::Done
        }
    };
    Ok(WriteOutput::Appearance(output))
}

fn set_logo(
    connection: &Connection,
    logo: Option<ImageId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    connection
        .execute(
            "UPDATE appearance SET logo_id = ?1, row_version = row_version + 1 WHERE id = 1",
            params![logo.map(|id| id.0)],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

/// The logo, which the hourly run keeps whatever the texts mention (spec, item 4).
pub(crate) fn logo(connection: &Connection) -> rusqlite::Result<Option<ImageId>> {
    connection.query_row("SELECT logo_id FROM appearance WHERE id = 1", [], |row| {
        Ok(row.get::<_, Option<i64>>(0)?.map(ImageId))
    })
}

fn appearance(row: &Row<'_>) -> rusqlite::Result<Appearance> {
    let name: Option<String> = row.get(0)?;
    let accent: String = row.get(2)?;
    let invalid = |column: usize| {
        rusqlite::Error::InvalidColumnType(column, "appearance".to_owned(), Type::Text)
    };
    Ok(Appearance {
        name: match name {
            Some(name) => LibraryName::new(&name).map_err(|_| invalid(0))?,
            None => None,
        },
        logo: row.get::<_, Option<i64>>(1)?.map(ImageId),
        accent: Accent::from_name(&accent).ok_or_else(|| invalid(2))?,
        row_version: row.get(3)?,
    })
}

impl AppearanceSettings for ElzevirStore {
    fn appearance(&self) -> Result<Appearance, AppearanceError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT name, logo_id, accent, row_version FROM appearance WHERE id = 1",
                    [],
                    appearance,
                )
            })
            .map_err(|error: rusqlite::Error| AppearanceError::Unavailable(error.to_string()))
    }

    fn change(
        &self,
        actor: StaffId,
        command: AppearanceCommand,
    ) -> Result<AppearanceOutput, AppearanceError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Appearance(command))
            .map_err(|error| match error {
                SubmitError::Busy => AppearanceError::Busy,
                SubmitError::Closed => AppearanceError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Appearance(output)) => Ok(output),
            Ok(_) => Err(AppearanceError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Appearance(refusal))) => {
                Err(AppearanceError::Refused(refusal))
            }
            Err(failure) => Err(AppearanceError::Unavailable(failure.to_string())),
        }
    }
}
