// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's printing defaults on SQLite (docs/specs/catalog/labels.md, item 65): the
//! label design and labels sheet the quick prints use. A row named as a default is in use,
//! so it can be neither retired nor deleted.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::print_settings::{
    DesignId, PrintSettingsOutput, PrintSettingsRefusal, RowState, SheetId,
};
use elzevir_domain::print_sheet::SheetKind;
use rusqlite::{Connection, OptionalExtension};

use crate::{CommandFailed, StoreError};

/// What a printing default names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Default {
    /// The default label design.
    Design,
    /// The default labels sheet.
    Sheet,
}

/// Refuses a design or sheet the printing defaults name.
pub(crate) fn refuse_default(
    connection: &Connection,
    what: Default,
    id: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let sql = match what {
        Default::Design => "SELECT 1 FROM label_print_defaults WHERE design_id = ?1",
        Default::Sheet => "SELECT 1 FROM label_print_defaults WHERE sheet_id = ?1",
    };
    let named = connection
        .query_row(sql, [id], |_| Ok(()))
        .optional()
        .map_err(StoreError::from)?;
    match named {
        Some(()) => Err(CommandFailed::Rejected(WriteRefusal::PrintSettings(
            PrintSettingsRefusal::PrintDefault,
        ))),
        None => Ok(()),
    }
}

fn refused(refusal: PrintSettingsRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::PrintSettings(refusal))
}

/// Names `design` and `sheet` as the printing defaults (item 65): each must exist and be
/// in use, unless it is the default already (item 18); the sheet must be a labels sheet.
pub(crate) fn set(
    connection: &Connection,
    design: DesignId,
    sheet: SheetId,
) -> Result<PrintSettingsOutput, CommandFailed<WriteRefusal>> {
    let (current_design, current_sheet): (Option<i64>, Option<i64>) = connection
        .query_row(
            "SELECT design_id, sheet_id FROM label_print_defaults WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?
        .unwrap_or_default();
    let design_state: Option<String> = connection
        .query_row(
            "SELECT state FROM label_designs WHERE id = ?1",
            [design.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some(design_state) = design_state else {
        return Err(refused(PrintSettingsRefusal::UnknownDesign(design)));
    };
    if RowState::from_code(&design_state) != Some(RowState::InUse)
        && current_design != Some(design.0)
    {
        return Err(refused(PrintSettingsRefusal::RetiredDesign(design)));
    }
    let sheet_row: Option<(String, String)> = connection
        .query_row(
            "SELECT kind, state FROM print_sheets WHERE id = ?1",
            [sheet.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some((kind, state)) = sheet_row else {
        return Err(refused(PrintSettingsRefusal::UnknownSheet(sheet)));
    };
    if kind != crate::print_settings::kind_code(SheetKind::Labels) {
        return Err(refused(PrintSettingsRefusal::NotLabelsSheet(sheet)));
    }
    if RowState::from_code(&state) != Some(RowState::InUse) && current_sheet != Some(sheet.0) {
        return Err(refused(PrintSettingsRefusal::RetiredSheet(sheet)));
    }
    connection
        .execute(
            "INSERT INTO label_print_defaults (id, design_id, sheet_id) VALUES (1, ?1, ?2)
             ON CONFLICT (id) DO UPDATE SET design_id = ?1, sheet_id = ?2",
            [design.0, sheet.0],
        )
        .map_err(StoreError::from)?;
    Ok(PrintSettingsOutput::DefaultsSaved)
}
