// SPDX-License-Identifier: GPL-3.0-or-later
//! Label designs on SQLite (docs/specs/catalog/labels.md, items 32 to 38).
//!
//! [`DesignFields::checked`] applies the rules of the form; names already taken, the
//! version read and the preferred sheet (a labels sheet, not newly chosen while retired)
//! are checked here, in the command's transaction.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::print_settings::{
    DesignFields, DesignId, FactoryDesign, PrintSettingsOutput, PrintSettingsRefusal, RowState,
    SheetId, StoredDesign,
};
use elzevir_domain::label_design::Design;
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

/// The stored document of `design`.
pub(crate) fn document(design: &Design) -> Checked<String> {
    serde_json::to_string(design)
        .map_err(|error| storage(rusqlite::Error::ToSqlConversionFailure(Box::new(error))))
}

/// Refuses an unknown design, or one changed since `row_version` was read; gives whether it
/// is a factory row and its preferred sheet.
fn current(
    connection: &Connection,
    id: DesignId,
    row_version: i64,
) -> Checked<(bool, Option<i64>)> {
    let stored: Option<(i64, bool, Option<i64>)> = connection
        .query_row(
            "SELECT row_version, factory IS NOT NULL, sheet_id FROM label_designs WHERE id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(storage)?;
    match stored {
        None => Err(refused(PrintSettingsRefusal::UnknownDesign(id))),
        Some((stored, _, _)) if stored != row_version => Err(refused(PrintSettingsRefusal::Stale)),
        Some((_, factory, sheet)) => Ok((factory, sheet)),
    }
}

/// Refuses a name another design has, ignoring case.
fn name_free(connection: &Connection, name: Option<&str>, except: Option<DesignId>) -> Checked<()> {
    let Some(name) = name else { return Ok(()) };
    let taken: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM label_designs WHERE name = ?1 AND id IS NOT ?2)",
            params![name, except.map(|id| id.0)],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if taken {
        Err(refused(PrintSettingsRefusal::NameTaken))
    } else {
        Ok(())
    }
}

/// Refuses an unknown sheet, a cards sheet, or a retired sheet the design did not name
/// already (items 18 and 35).
fn sheet_offered(
    connection: &Connection,
    sheet: Option<SheetId>,
    already: Option<i64>,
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
        Some((kind, _)) if kind != "labels" => {
            Err(refused(PrintSettingsRefusal::NotLabelsSheet(id)))
        }
        Some((_, state)) if state == RowState::Retired.code() && already != Some(id.0) => {
            Err(refused(PrintSettingsRefusal::RetiredSheet(id)))
        }
        Some(_) => Ok(()),
    }
}

/// Adds a design.
pub(crate) fn add(connection: &Connection, fields: &DesignFields) -> Checked<PrintSettingsOutput> {
    let fields = fields.checked(false).map_err(refused)?;
    name_free(connection, fields.name.as_deref(), None)?;
    sheet_offered(connection, fields.sheet, None)?;
    connection
        .execute(
            "INSERT INTO label_designs (name, description, sheet_id, design)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                fields.name,
                fields.description,
                fields.sheet.map(|id| id.0),
                document(&fields.design)?,
            ],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::DesignSaved {
        id: DesignId(connection.last_insert_rowid()),
        row_version: 1,
    })
}

/// Saves a design.
pub(crate) fn edit(
    connection: &Connection,
    id: DesignId,
    row_version: i64,
    fields: &DesignFields,
) -> Checked<PrintSettingsOutput> {
    let (factory, already) = current(connection, id, row_version)?;
    let fields = fields.checked(factory).map_err(refused)?;
    name_free(connection, fields.name.as_deref(), Some(id))?;
    sheet_offered(connection, fields.sheet, already)?;
    connection
        .execute(
            "UPDATE label_designs SET name = ?2, description = ?3, sheet_id = ?4, design = ?5,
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
    Ok(PrintSettingsOutput::DesignSaved {
        id,
        row_version: row_version + 1,
    })
}

/// Retires a design or brings it back.
pub(crate) fn set_state(
    connection: &Connection,
    id: DesignId,
    row_version: i64,
    state: RowState,
) -> Checked<PrintSettingsOutput> {
    current(connection, id, row_version)?;
    if state == RowState::Retired {
        crate::print_defaults::refuse_default(connection, Default::Design, id.0)?;
    }
    connection
        .execute(
            "UPDATE label_designs SET state = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![id.0, state.code()],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::DesignSaved {
        id,
        row_version: row_version + 1,
    })
}

/// Deletes a design the printing defaults do not name (items 38 and 65).
pub(crate) fn delete(
    connection: &Connection,
    id: DesignId,
    row_version: i64,
) -> Checked<PrintSettingsOutput> {
    current(connection, id, row_version)?;
    crate::print_defaults::refuse_default(connection, Default::Design, id.0)?;
    connection
        .execute("DELETE FROM label_designs WHERE id = ?1", [id.0])
        .map_err(storage)?;
    crate::koha_print_settings::forget(connection, crate::koha_print_settings::DESIGN_KEY, id.0)
        .map_err(storage)?;
    Ok(PrintSettingsOutput::DesignDeleted(id))
}

/// How many designs name `sheet` as their preferred sheet.
pub(crate) fn naming_sheet(
    connection: &Connection,
    sheet: SheetId,
) -> Result<usize, rusqlite::Error> {
    let count: i64 = connection.query_row(
        "SELECT count(*) FROM label_designs WHERE sheet_id = ?1",
        [sheet.0],
        |row| row.get(0),
    )?;
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

const COLUMNS: &str = "id, row_version, factory, state, name, description, sheet_id, design,
    (SELECT count(*) FROM label_print_defaults WHERE design_id = label_designs.id)";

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

fn design_row(row: &Row<'_>) -> Result<StoredDesign, rusqlite::Error> {
    let factory: Option<String> = row.get(2)?;
    let state: String = row.get(3)?;
    let design: String = row.get(7)?;
    Ok(StoredDesign {
        id: DesignId(row.get(0)?),
        row_version: row.get(1)?,
        factory: factory
            .map(|code| {
                FactoryDesign::from_code(&code).ok_or_else(|| unreadable(2, UnknownCode(code)))
            })
            .transpose()?,
        state: RowState::from_code(&state).ok_or_else(|| unreadable(3, UnknownCode(state)))?,
        fields: DesignFields {
            name: row.get(4)?,
            description: row.get(5)?,
            sheet: row.get::<_, Option<i64>>(6)?.map(SheetId),
            design: serde_json::from_str(&design).map_err(|error| unreadable(7, error))?,
        },
        uses: row.get(8)?,
    })
}

/// Every design, by name without regard to case (a factory name by its code), then number.
pub(crate) fn read_all(connection: &Connection) -> Result<Vec<StoredDesign>, rusqlite::Error> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM label_designs
         ORDER BY coalesce(name, factory) COLLATE NOCASE, id"
    ))?;
    statement.query_map([], design_row)?.collect()
}

/// One design.
pub(crate) fn read_one(
    connection: &Connection,
    id: DesignId,
) -> Result<Option<StoredDesign>, rusqlite::Error> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM label_designs WHERE id = ?1"),
            [id.0],
            design_row,
        )
        .optional()
}
