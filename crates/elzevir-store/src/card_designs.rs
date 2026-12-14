// SPDX-License-Identifier: GPL-3.0-or-later
//! Card designs on SQLite (docs/specs/circulation/patron-cards.md, items 11 to 22).
//!
//! [`CardDesignFields::checked`] applies the rules of the form; names already taken, the
//! version read, the preferred sheet (a cards sheet, not newly chosen while retired), the
//! images placed (existing, not newly placed while retired) and the additional fields
//! printed (existing and printed on cards) are checked here, in the command's transaction.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::print_settings::{
    CardDesignCommand, CardDesignFields, CardDesignId, FactoryCardDesign, LibraryImageId,
    PrintSettingsOutput, PrintSettingsRefusal, RowState, SheetId, StoredCardDesign,
};
use elzevir_domain::card_design::CardDesign;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::print_defaults::Default;
use crate::{CommandFailed, StoreError};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: PrintSettingsRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::PrintSettings(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies a card design command.
pub(crate) fn apply(
    connection: &Connection,
    command: &CardDesignCommand,
) -> Checked<PrintSettingsOutput> {
    match command {
        CardDesignCommand::Add(fields) => add(connection, fields),
        CardDesignCommand::Edit {
            id,
            row_version,
            fields,
        } => edit(connection, *id, *row_version, fields),
        CardDesignCommand::SetState {
            id,
            row_version,
            state,
        } => set_state(connection, *id, *row_version, *state),
        CardDesignCommand::Delete { id, row_version } => delete(connection, *id, *row_version),
    }
}

/// The stored document of `design`.
fn document(design: &CardDesign) -> Checked<String> {
    serde_json::to_string(design)
        .map_err(|error| storage(rusqlite::Error::ToSqlConversionFailure(Box::new(error))))
}

/// What a stored design is checked against: whether it is a factory row, and the design
/// it had, for the sheet and images it already named.
struct Current {
    factory: bool,
    fields: CardDesignFields,
}

/// Refuses an unknown design, or one changed since `row_version` was read.
fn current(connection: &Connection, id: CardDesignId, row_version: i64) -> Checked<Current> {
    let stored = read_one(connection, id).map_err(storage)?;
    match stored {
        None => Err(refused(PrintSettingsRefusal::UnknownCardDesign(id))),
        Some(stored) if stored.row_version != row_version => {
            Err(refused(PrintSettingsRefusal::Stale))
        }
        Some(stored) => Ok(Current {
            factory: stored.factory.is_some(),
            fields: stored.fields,
        }),
    }
}

/// Refuses a name another card design has, ignoring case. `SQLite`'s `NOCASE` folds only
/// ASCII letters, so names are compared here with every letter folded.
fn name_free(
    connection: &Connection,
    name: Option<&str>,
    except: Option<CardDesignId>,
) -> Checked<()> {
    let Some(name) = name else { return Ok(()) };
    let folded = name.to_lowercase();
    let mut statement = connection
        .prepare("SELECT name FROM card_designs WHERE name IS NOT NULL AND id IS NOT ?1")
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

/// Refuses an unknown sheet, a labels sheet, or a retired sheet the design did not name
/// already (item 18).
fn sheet_offered(
    connection: &Connection,
    sheet: Option<SheetId>,
    already: Option<SheetId>,
) -> Checked<()> {
    let Some(id) = sheet else { return Ok(()) };
    let row: Option<(String, String)> = connection
        .query_row(
            "SELECT kind, state FROM print_sheets WHERE id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    match row {
        None => Err(refused(PrintSettingsRefusal::UnknownSheet(id))),
        Some((kind, _)) if kind != "cards" => Err(refused(PrintSettingsRefusal::NotCardsSheet(id))),
        Some((_, state)) if state == RowState::Retired.code() && already != Some(id) => {
            Err(refused(PrintSettingsRefusal::RetiredSheet(id)))
        }
        Some(_) => Ok(()),
    }
}

/// Refuses an image that does not exist, or a retired one the design did not place
/// already (items 9 and 18).
fn images_offered(
    connection: &Connection,
    images: &[LibraryImageId],
    already: &[LibraryImageId],
) -> Checked<()> {
    for id in images {
        let state: Option<String> = connection
            .query_row(
                "SELECT state FROM print_images WHERE id = ?1",
                [id.0],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        match state.as_deref().and_then(RowState::from_code) {
            None => return Err(refused(PrintSettingsRefusal::UnknownImage(*id))),
            Some(RowState::Retired) if !already.contains(id) => {
                return Err(refused(PrintSettingsRefusal::RetiredImage(*id)));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

/// Refuses an additional field that does not exist or is not printed on cards (items 15
/// and 18).
fn fields_printed(connection: &Connection, design: &CardDesign) -> Checked<()> {
    for field in design.additional_fields() {
        let printed: bool = connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM card_printed_fields WHERE field_id = ?1)",
                [field],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if !printed {
            return Err(refused(PrintSettingsRefusal::FieldNotPrinted(field)));
        }
    }
    Ok(())
}

/// Every check the writer makes of `fields`, against what the design had.
fn offered(
    connection: &Connection,
    fields: &CardDesignFields,
    except: Option<CardDesignId>,
    already: Option<&CardDesignFields>,
) -> Checked<()> {
    name_free(connection, fields.name.as_deref(), except)?;
    sheet_offered(
        connection,
        fields.sheet,
        already.and_then(|stored| stored.sheet),
    )?;
    let placed = already.map(CardDesignFields::images).unwrap_or_default();
    images_offered(connection, &fields.images(), &placed)?;
    fields_printed(connection, &fields.design)
}

fn add(connection: &Connection, fields: &CardDesignFields) -> Checked<PrintSettingsOutput> {
    let fields = fields.checked(false).map_err(refused)?;
    offered(connection, &fields, None, None)?;
    connection
        .execute(
            "INSERT INTO card_designs (name, description, sheet_id, design)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                fields.name,
                fields.description,
                fields.sheet.map(|id| id.0),
                document(&fields.design)?,
            ],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::CardDesignSaved {
        id: CardDesignId(connection.last_insert_rowid()),
        row_version: 1,
    })
}

fn edit(
    connection: &Connection,
    id: CardDesignId,
    row_version: i64,
    fields: &CardDesignFields,
) -> Checked<PrintSettingsOutput> {
    let stored = current(connection, id, row_version)?;
    let fields = fields.checked(stored.factory).map_err(refused)?;
    offered(connection, &fields, Some(id), Some(&stored.fields))?;
    connection
        .execute(
            "UPDATE card_designs SET name = ?2, description = ?3, sheet_id = ?4, design = ?5,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                fields.name,
                fields.description,
                fields.sheet.map(|sheet| sheet.0),
                document(&fields.design)?,
            ],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::CardDesignSaved {
        id,
        row_version: row_version + 1,
    })
}

fn set_state(
    connection: &Connection,
    id: CardDesignId,
    row_version: i64,
    state: RowState,
) -> Checked<PrintSettingsOutput> {
    current(connection, id, row_version)?;
    if state == RowState::Retired {
        crate::print_defaults::refuse_default(connection, Default::CardDesign, id.0)?;
    }
    connection
        .execute(
            "UPDATE card_designs SET state = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![id.0, state.code()],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::CardDesignSaved {
        id,
        row_version: row_version + 1,
    })
}

/// Deletes a design the card printing defaults do not name (items 22 and 45).
fn delete(
    connection: &Connection,
    id: CardDesignId,
    row_version: i64,
) -> Checked<PrintSettingsOutput> {
    current(connection, id, row_version)?;
    crate::print_defaults::refuse_default(connection, Default::CardDesign, id.0)?;
    connection
        .execute("DELETE FROM card_designs WHERE id = ?1", [id.0])
        .map_err(storage)?;
    crate::koha_print_settings::forget(
        connection,
        crate::koha_print_settings::CARD_DESIGN_KEY,
        id.0,
    )
    .map_err(storage)?;
    Ok(PrintSettingsOutput::CardDesignDeleted(id))
}

/// How many card designs name `sheet` as their preferred sheet.
pub(crate) fn naming_sheet(
    connection: &Connection,
    sheet: SheetId,
) -> Result<usize, rusqlite::Error> {
    let count: i64 = connection.query_row(
        "SELECT count(*) FROM card_designs WHERE sheet_id = ?1",
        [sheet.0],
        |row| row.get(0),
    )?;
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

/// The card designs that place `image`, read from their documents (item 9).
pub(crate) const PLACING_IMAGE: &str = "SELECT count(*) FROM card_designs d
    WHERE EXISTS (SELECT 1 FROM json_each(d.design, '$.elements') e
                  WHERE json_extract(e.value, '$.Image.image') = ?1)";

/// How many card designs place `image`.
pub(crate) fn placing_image(
    connection: &Connection,
    image: LibraryImageId,
) -> Result<usize, rusqlite::Error> {
    let count: i64 = connection.query_row(PLACING_IMAGE, [image.0], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

const ALL: &str = "SELECT id, row_version, factory, state, name, description, sheet_id, design,
        (SELECT count(*) FROM card_print_defaults WHERE design_id = card_designs.id)
    FROM card_designs ORDER BY coalesce(name, factory) COLLATE NOCASE, id";

const ONE: &str = "SELECT id, row_version, factory, state, name, description, sheet_id, design,
        (SELECT count(*) FROM card_print_defaults WHERE design_id = card_designs.id)
    FROM card_designs WHERE id = ?1";

/// A stored code or document the schema allows but this build cannot read.
fn unreadable(
    column: usize,
    error: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(error))
}

/// An unknown factory or state code.
#[derive(Debug, thiserror::Error)]
#[error("unknown code {0:?}")]
struct UnknownCode(String);

fn design_row(row: &Row<'_>) -> Result<StoredCardDesign, rusqlite::Error> {
    let factory: Option<String> = row.get(2)?;
    let state: String = row.get(3)?;
    let design: String = row.get(7)?;
    Ok(StoredCardDesign {
        id: CardDesignId(row.get(0)?),
        row_version: row.get(1)?,
        factory: factory
            .map(|code| {
                FactoryCardDesign::from_code(&code).ok_or_else(|| unreadable(2, UnknownCode(code)))
            })
            .transpose()?,
        state: RowState::from_code(&state).ok_or_else(|| unreadable(3, UnknownCode(state)))?,
        fields: CardDesignFields {
            name: row.get(4)?,
            description: row.get(5)?,
            sheet: row.get::<_, Option<i64>>(6)?.map(SheetId),
            design: serde_json::from_str(&design).map_err(|error| unreadable(7, error))?,
        },
        uses: row.get(8)?,
    })
}

/// Every card design, by name without regard to case (a factory name by its code), then
/// number.
pub(crate) fn read_all(connection: &Connection) -> Result<Vec<StoredCardDesign>, rusqlite::Error> {
    let mut statement = connection.prepare(ALL)?;
    statement.query_map([], design_row)?.collect()
}

/// One card design.
pub(crate) fn read_one(
    connection: &Connection,
    id: CardDesignId,
) -> Result<Option<StoredCardDesign>, rusqlite::Error> {
    connection.query_row(ONE, [id.0], design_row).optional()
}
