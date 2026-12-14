// SPDX-License-Identifier: GPL-3.0-or-later
//! Sheets and printer adjustments on SQLite (docs/specs/catalog/labels.md, items 10 to 20).
//!
//! The rules of a form are checked by [`SheetFields::checked`] and
//! [`AdjustmentFields::checked`]; names already taken, the version read, a retired
//! adjustment newly chosen and rows in use are checked here, in the command's transaction.

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::print_settings::{
    AdjustmentFields, AdjustmentId, CardDesignId, DesignId, FactorySheet, LibraryImageId,
    PrintSettings, PrintSettingsCommand, PrintSettingsError, PrintSettingsOutput,
    PrintSettingsRefusal, RowState, ServedImage, SheetFields, SheetId, StoredAdjustment,
    StoredCardDesign, StoredDesign, StoredImage, StoredSheet,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{SheetDraft, SheetKind};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::print_defaults::Default;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;
type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: PrintSettingsRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::PrintSettings(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies a sheet or adjustment command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &PrintSettingsCommand) -> Applied {
    let connection = tx.connection();
    let output = match command {
        PrintSettingsCommand::AddSheet { kind, fields } => add_sheet(connection, *kind, fields)?,
        PrintSettingsCommand::EditSheet {
            id,
            row_version,
            fields,
        } => edit_sheet(connection, *id, *row_version, fields)?,
        PrintSettingsCommand::SetSheetState {
            id,
            row_version,
            state,
        } => {
            current(connection, Table::Sheets, id.0, *row_version)?;
            if *state == RowState::Retired {
                crate::print_defaults::refuse_default(connection, Default::Sheet, id.0)?;
            }
            set_state(connection, Table::Sheets, id.0, *state)?;
            PrintSettingsOutput::SheetSaved {
                id: *id,
                row_version: row_version + 1,
            }
        }
        PrintSettingsCommand::DeleteSheet { id, row_version } => {
            current(connection, Table::Sheets, id.0, *row_version)?;
            crate::print_defaults::refuse_default(connection, Default::Sheet, id.0)?;
            // Label and card designs name a sheet, and so do the printing defaults (items
            // 19, 38 and 65; patron-cards.md, items 22 and 45).
            let designs = crate::label_designs::naming_sheet(connection, *id).map_err(storage)?
                + crate::card_designs::naming_sheet(connection, *id).map_err(storage)?;
            if designs > 0 {
                return Err(refused(PrintSettingsRefusal::SheetInUse { designs }));
            }
            connection
                .execute("DELETE FROM print_sheets WHERE id = ?1", [id.0])
                .map_err(storage)?;
            crate::koha_print_settings::forget(
                connection,
                crate::koha_print_settings::SHEET_KEY,
                id.0,
            )
            .map_err(storage)?;
            PrintSettingsOutput::SheetDeleted(*id)
        }
        PrintSettingsCommand::AddAdjustment(fields) => add_adjustment(connection, fields)?,
        PrintSettingsCommand::EditAdjustment {
            id,
            row_version,
            fields,
        } => edit_adjustment(connection, *id, *row_version, fields)?,
        PrintSettingsCommand::SetAdjustmentState {
            id,
            row_version,
            state,
        } => {
            current(connection, Table::Adjustments, id.0, *row_version)?;
            set_state(connection, Table::Adjustments, id.0, *state)?;
            PrintSettingsOutput::AdjustmentSaved {
                id: *id,
                row_version: row_version + 1,
            }
        }
        PrintSettingsCommand::DeleteAdjustment { id, row_version } => {
            delete_adjustment(connection, *id, *row_version)?
        }
        PrintSettingsCommand::MigrateKoha(batch) => {
            crate::koha_print_settings::migrate(connection, batch)?
        }
        PrintSettingsCommand::AddDesign(fields) => crate::label_designs::add(connection, fields)?,
        PrintSettingsCommand::EditDesign {
            id,
            row_version,
            fields,
        } => crate::label_designs::edit(connection, *id, *row_version, fields)?,
        PrintSettingsCommand::SetDesignState {
            id,
            row_version,
            state,
        } => crate::label_designs::set_state(connection, *id, *row_version, *state)?,
        PrintSettingsCommand::DeleteDesign { id, row_version } => {
            crate::label_designs::delete(connection, *id, *row_version)?
        }
        PrintSettingsCommand::SetPrintDefaults { design, sheet } => {
            crate::print_defaults::set(connection, *design, *sheet)?
        }
        PrintSettingsCommand::SetCardPrintDefaults { design, sheet } => {
            crate::print_defaults::set_cards(connection, *design, *sheet)?
        }
        PrintSettingsCommand::Image(command) => crate::print_images::apply(connection, command)?,
        PrintSettingsCommand::CardDesign(command) => {
            crate::card_designs::apply(connection, command)?
        }
    };
    Ok(WriteOutput::PrintSettings(output))
}

/// The two tables, whose names are fixed here and never come from outside.
#[derive(Clone, Copy)]
enum Table {
    Sheets,
    Adjustments,
}

/// Refuses an unknown row, or one changed since `row_version` was read.
fn current(connection: &Connection, table: Table, id: i64, row_version: i64) -> Checked<()> {
    let sql = match table {
        Table::Sheets => "SELECT row_version FROM print_sheets WHERE id = ?1",
        Table::Adjustments => "SELECT row_version FROM printer_adjustments WHERE id = ?1",
    };
    let stored: Option<i64> = connection
        .query_row(sql, [id], |row| row.get(0))
        .optional()
        .map_err(storage)?;
    match (stored, table) {
        (None, Table::Sheets) => Err(refused(PrintSettingsRefusal::UnknownSheet(SheetId(id)))),
        (None, Table::Adjustments) => Err(refused(PrintSettingsRefusal::UnknownAdjustment(
            AdjustmentId(id),
        ))),
        (Some(stored), _) if stored != row_version => Err(refused(PrintSettingsRefusal::Stale)),
        (Some(_), _) => Ok(()),
    }
}

fn set_state(connection: &Connection, table: Table, id: i64, state: RowState) -> Checked<()> {
    let sql = match table {
        Table::Sheets => {
            "UPDATE print_sheets SET state = ?2, row_version = row_version + 1 WHERE id = ?1"
        }
        Table::Adjustments => {
            "UPDATE printer_adjustments SET state = ?2, row_version = row_version + 1
             WHERE id = ?1"
        }
    };
    connection
        .execute(sql, params![id, state.code()])
        .map_err(storage)?;
    Ok(())
}

pub(crate) fn kind_code(kind: SheetKind) -> &'static str {
    match kind {
        SheetKind::Labels => "labels",
        SheetKind::Cards => "cards",
    }
}

fn kind_of(code: &str) -> Option<SheetKind> {
    match code {
        "labels" => Some(SheetKind::Labels),
        "cards" => Some(SheetKind::Cards),
        _ => None,
    }
}

/// Refuses a name another sheet of `kind` has, ignoring case.
fn sheet_name_free(
    connection: &Connection,
    kind: SheetKind,
    name: Option<&str>,
    except: Option<SheetId>,
) -> Checked<()> {
    let Some(name) = name else { return Ok(()) };
    let taken: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM print_sheets
                 WHERE kind = ?1 AND name = ?2 AND id IS NOT ?3)",
            params![kind_code(kind), name, except.map(|id| id.0)],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if taken {
        Err(refused(PrintSettingsRefusal::NameTaken))
    } else {
        Ok(())
    }
}

/// Refuses an unknown adjustment, or a retired one the sheet did not name already (item 18).
fn adjustment_offered(
    connection: &Connection,
    adjustment: Option<AdjustmentId>,
    already: Option<AdjustmentId>,
) -> Checked<()> {
    let Some(id) = adjustment else { return Ok(()) };
    let state: Option<String> = connection
        .query_row(
            "SELECT state FROM printer_adjustments WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match state.as_deref().and_then(RowState::from_code) {
        None => Err(refused(PrintSettingsRefusal::UnknownAdjustment(id))),
        Some(RowState::Retired) if already != Some(id) => {
            Err(refused(PrintSettingsRefusal::RetiredAdjustment(id)))
        }
        Some(_) => Ok(()),
    }
}

fn add_sheet(
    connection: &Connection,
    kind: SheetKind,
    fields: &SheetFields,
) -> Checked<PrintSettingsOutput> {
    let (fields, _) = fields.checked(false).map_err(refused)?;
    sheet_name_free(connection, kind, fields.name.as_deref(), None)?;
    adjustment_offered(connection, fields.adjustment, None)?;
    let g = &fields.geometry;
    connection
        .execute(
            "INSERT INTO print_sheets (kind, name, description, unit, page_width, page_height,
                 label_width, label_height, top_margin, left_margin, top_padding, left_padding,
                 columns, rows, column_gap, row_gap, adjustment_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                kind_code(kind),
                fields.name,
                fields.description,
                fields.unit.code(),
                g.page_width.micrometres(),
                g.page_height.micrometres(),
                g.label_width.micrometres(),
                g.label_height.micrometres(),
                g.top_margin.micrometres(),
                g.left_margin.micrometres(),
                g.top_padding.micrometres(),
                g.left_padding.micrometres(),
                g.columns,
                g.rows,
                g.column_gap.micrometres(),
                g.row_gap.micrometres(),
                fields.adjustment.map(|id| id.0),
            ],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::SheetSaved {
        id: SheetId(connection.last_insert_rowid()),
        row_version: 1,
    })
}

fn edit_sheet(
    connection: &Connection,
    id: SheetId,
    row_version: i64,
    fields: &SheetFields,
) -> Checked<PrintSettingsOutput> {
    current(connection, Table::Sheets, id.0, row_version)?;
    let stored = read_sheet(connection, id)
        .map_err(storage)?
        .ok_or_else(|| refused(PrintSettingsRefusal::UnknownSheet(id)))?;
    let (fields, _) = fields.checked(stored.factory.is_some()).map_err(refused)?;
    sheet_name_free(connection, stored.kind, fields.name.as_deref(), Some(id))?;
    adjustment_offered(connection, fields.adjustment, stored.fields.adjustment)?;
    let g = &fields.geometry;
    connection
        .execute(
            "UPDATE print_sheets SET name = ?2, description = ?3, unit = ?4, page_width = ?5,
                 page_height = ?6, label_width = ?7, label_height = ?8, top_margin = ?9,
                 left_margin = ?10, top_padding = ?11, left_padding = ?12, columns = ?13,
                 rows = ?14, column_gap = ?15, row_gap = ?16, adjustment_id = ?17,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                fields.name,
                fields.description,
                fields.unit.code(),
                g.page_width.micrometres(),
                g.page_height.micrometres(),
                g.label_width.micrometres(),
                g.label_height.micrometres(),
                g.top_margin.micrometres(),
                g.left_margin.micrometres(),
                g.top_padding.micrometres(),
                g.left_padding.micrometres(),
                g.columns,
                g.rows,
                g.column_gap.micrometres(),
                g.row_gap.micrometres(),
                fields.adjustment.map(|id| id.0),
            ],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::SheetSaved {
        id,
        row_version: row_version + 1,
    })
}

/// Refuses a name another adjustment has, ignoring case.
fn adjustment_name_free(
    connection: &Connection,
    name: &str,
    except: Option<AdjustmentId>,
) -> Checked<()> {
    let taken: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM printer_adjustments WHERE name = ?1 AND id IS NOT ?2)",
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

fn add_adjustment(
    connection: &Connection,
    fields: &AdjustmentFields,
) -> Checked<PrintSettingsOutput> {
    let fields = fields.checked().map_err(refused)?;
    adjustment_name_free(connection, &fields.name, None)?;
    connection
        .execute(
            "INSERT INTO printer_adjustments (name, tray, unit, offset_across, offset_down,
                 creep_across, creep_down)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                fields.name,
                fields.tray,
                fields.unit.code(),
                fields.offset_across.micrometres(),
                fields.offset_down.micrometres(),
                fields.creep_across.micrometres(),
                fields.creep_down.micrometres(),
            ],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::AdjustmentSaved {
        id: AdjustmentId(connection.last_insert_rowid()),
        row_version: 1,
    })
}

fn edit_adjustment(
    connection: &Connection,
    id: AdjustmentId,
    row_version: i64,
    fields: &AdjustmentFields,
) -> Checked<PrintSettingsOutput> {
    current(connection, Table::Adjustments, id.0, row_version)?;
    let fields = fields.checked().map_err(refused)?;
    adjustment_name_free(connection, &fields.name, Some(id))?;
    connection
        .execute(
            "UPDATE printer_adjustments SET name = ?2, tray = ?3, unit = ?4, offset_across = ?5,
                 offset_down = ?6, creep_across = ?7, creep_down = ?8,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                fields.name,
                fields.tray,
                fields.unit.code(),
                fields.offset_across.micrometres(),
                fields.offset_down.micrometres(),
                fields.creep_across.micrometres(),
                fields.creep_down.micrometres(),
            ],
        )
        .map_err(storage)?;
    Ok(PrintSettingsOutput::AdjustmentSaved {
        id,
        row_version: row_version + 1,
    })
}

fn delete_adjustment(
    connection: &Connection,
    id: AdjustmentId,
    row_version: i64,
) -> Checked<PrintSettingsOutput> {
    current(connection, Table::Adjustments, id.0, row_version)?;
    let sheets: i64 = connection
        .query_row(
            "SELECT count(*) FROM print_sheets WHERE adjustment_id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if sheets > 0 {
        return Err(refused(PrintSettingsRefusal::AdjustmentInUse {
            sheets: usize::try_from(sheets).unwrap_or(usize::MAX),
        }));
    }
    connection
        .execute("DELETE FROM printer_adjustments WHERE id = ?1", [id.0])
        .map_err(storage)?;
    crate::koha_print_settings::forget(
        connection,
        crate::koha_print_settings::ADJUSTMENT_KEY,
        id.0,
    )
    .map_err(storage)?;
    Ok(PrintSettingsOutput::AdjustmentDeleted(id))
}

const SHEET_COLUMNS: &str = "id, row_version, kind, factory, state, name, description, unit,
    page_width, page_height, label_width, label_height, top_margin, left_margin, top_padding,
    left_padding, columns, rows, column_gap, row_gap, adjustment_id,
    (SELECT count(*) FROM label_designs WHERE sheet_id = print_sheets.id)
        + (SELECT count(*) FROM card_designs WHERE sheet_id = print_sheets.id)
        + (SELECT count(*) FROM label_print_defaults WHERE sheet_id = print_sheets.id)
        + (SELECT count(*) FROM card_print_defaults WHERE sheet_id = print_sheets.id)";

/// A stored code the schema's checks allow but this build does not know.
fn unknown_code(column: usize, code: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Text,
        format!("unknown code {code:?}").into(),
    )
}

fn unit_at(row: &Row<'_>, column: usize) -> Result<LengthUnit, rusqlite::Error> {
    let code: String = row.get(column)?;
    LengthUnit::from_code(&code).ok_or_else(|| unknown_code(column, &code))
}

fn state_at(row: &Row<'_>, column: usize) -> Result<RowState, rusqlite::Error> {
    let code: String = row.get(column)?;
    RowState::from_code(&code).ok_or_else(|| unknown_code(column, &code))
}

fn length_at(row: &Row<'_>, column: usize) -> Result<Length, rusqlite::Error> {
    row.get(column).map(Length::from_micrometres)
}

fn sheet_row(row: &Row<'_>) -> Result<StoredSheet, rusqlite::Error> {
    let kind: String = row.get(2)?;
    let factory: Option<String> = row.get(3)?;
    Ok(StoredSheet {
        id: SheetId(row.get(0)?),
        row_version: row.get(1)?,
        kind: kind_of(&kind).ok_or_else(|| unknown_code(2, &kind))?,
        factory: factory
            .map(|code| FactorySheet::from_code(&code).ok_or_else(|| unknown_code(3, &code)))
            .transpose()?,
        state: state_at(row, 4)?,
        fields: SheetFields {
            name: row.get(5)?,
            description: row.get(6)?,
            unit: unit_at(row, 7)?,
            geometry: SheetDraft {
                page_width: length_at(row, 8)?,
                page_height: length_at(row, 9)?,
                label_width: length_at(row, 10)?,
                label_height: length_at(row, 11)?,
                top_margin: length_at(row, 12)?,
                left_margin: length_at(row, 13)?,
                top_padding: length_at(row, 14)?,
                left_padding: length_at(row, 15)?,
                columns: row.get(16)?,
                rows: row.get(17)?,
                column_gap: length_at(row, 18)?,
                row_gap: length_at(row, 19)?,
            },
            adjustment: row.get::<_, Option<i64>>(20)?.map(AdjustmentId),
        },
        uses: row.get(21)?,
    })
}

fn read_sheets(connection: &Connection) -> Result<Vec<StoredSheet>, rusqlite::Error> {
    let mut statement = connection.prepare(&format!(
        "SELECT {SHEET_COLUMNS} FROM print_sheets
         ORDER BY kind = 'cards', coalesce(name, factory) COLLATE NOCASE, id"
    ))?;
    statement.query_map([], sheet_row)?.collect()
}

fn read_sheet(
    connection: &Connection,
    id: SheetId,
) -> Result<Option<StoredSheet>, rusqlite::Error> {
    connection
        .query_row(
            &format!("SELECT {SHEET_COLUMNS} FROM print_sheets WHERE id = ?1"),
            [id.0],
            sheet_row,
        )
        .optional()
}

const ADJUSTMENT_COLUMNS: &str = "a.id, a.row_version, a.state, a.name, a.tray, a.unit,
    a.offset_across, a.offset_down, a.creep_across, a.creep_down,
    (SELECT count(*) FROM print_sheets s WHERE s.adjustment_id = a.id)";

fn adjustment_row(row: &Row<'_>) -> Result<StoredAdjustment, rusqlite::Error> {
    Ok(StoredAdjustment {
        id: AdjustmentId(row.get(0)?),
        row_version: row.get(1)?,
        state: state_at(row, 2)?,
        fields: AdjustmentFields {
            name: row.get(3)?,
            tray: row.get(4)?,
            unit: unit_at(row, 5)?,
            offset_across: length_at(row, 6)?,
            offset_down: length_at(row, 7)?,
            creep_across: length_at(row, 8)?,
            creep_down: length_at(row, 9)?,
        },
        sheets: row.get(10)?,
    })
}

fn read_adjustments(connection: &Connection) -> Result<Vec<StoredAdjustment>, rusqlite::Error> {
    let mut statement = connection.prepare(&format!(
        "SELECT {ADJUSTMENT_COLUMNS} FROM printer_adjustments a ORDER BY a.name, a.id"
    ))?;
    statement.query_map([], adjustment_row)?.collect()
}

fn read_adjustment(
    connection: &Connection,
    id: AdjustmentId,
) -> Result<Option<StoredAdjustment>, rusqlite::Error> {
    connection
        .query_row(
            &format!("SELECT {ADJUSTMENT_COLUMNS} FROM printer_adjustments a WHERE a.id = ?1"),
            [id.0],
            adjustment_row,
        )
        .optional()
}

fn unavailable(error: &impl std::fmt::Display) -> PrintSettingsError {
    PrintSettingsError::Unavailable(error.to_string())
}

impl PrintSettings for ElzevirStore {
    fn sheets(&self) -> Result<Vec<StoredSheet>, PrintSettingsError> {
        self.readers()
            .read(read_sheets)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn sheet(&self, id: SheetId) -> Result<Option<StoredSheet>, PrintSettingsError> {
        self.readers()
            .read(|connection| read_sheet(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn adjustments(&self) -> Result<Vec<StoredAdjustment>, PrintSettingsError> {
        self.readers()
            .read(read_adjustments)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn designs(&self) -> Result<Vec<StoredDesign>, PrintSettingsError> {
        self.readers()
            .read(crate::label_designs::read_all)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn design(&self, id: DesignId) -> Result<Option<StoredDesign>, PrintSettingsError> {
        self.readers()
            .read(|connection| crate::label_designs::read_one(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn adjustment(&self, id: AdjustmentId) -> Result<Option<StoredAdjustment>, PrintSettingsError> {
        self.readers()
            .read(|connection| read_adjustment(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn card_designs(&self) -> Result<Vec<StoredCardDesign>, PrintSettingsError> {
        self.readers()
            .read(crate::card_designs::read_all)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn card_design(
        &self,
        id: CardDesignId,
    ) -> Result<Option<StoredCardDesign>, PrintSettingsError> {
        self.readers()
            .read(|connection| crate::card_designs::read_one(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn images(&self) -> Result<Vec<StoredImage>, PrintSettingsError> {
        self.readers()
            .read(crate::print_images::read_all)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn image(&self, id: LibraryImageId) -> Result<Option<StoredImage>, PrintSettingsError> {
        self.readers()
            .read(|connection| crate::print_images::read_one(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn image_file(&self, id: LibraryImageId) -> Result<Option<ServedImage>, PrintSettingsError> {
        self.readers()
            .read(|connection| crate::print_images::read_file(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change(
        &self,
        actor: StaffId,
        command: PrintSettingsCommand,
    ) -> Result<PrintSettingsOutput, PrintSettingsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::PrintSettings(command))
            .map_err(|error| match error {
                SubmitError::Busy => PrintSettingsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::PrintSettings(output)) => Ok(output),
            Ok(_) => Err(PrintSettingsError::Unavailable(
                "the writer answered another command".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::PrintSettings(refusal))) => {
                Err(PrintSettingsError::Refused(refusal))
            }
            Err(error) => Err(unavailable(&error)),
        }
    }
}
