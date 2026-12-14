// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's printing defaults on SQLite: the label design and labels sheet the quick
//! label prints use (docs/specs/catalog/labels.md, item 65), and the card design and cards
//! sheet the quick card prints use (docs/specs/circulation/patron-cards.md, item 45). A row
//! named as a default is in use, so it can be neither retired nor deleted.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::print_settings::{
    CardDesignId, DesignId, PrintSettingsOutput, PrintSettingsRefusal, RowState, SheetId,
};
use elzevir_domain::print_sheet::SheetKind;
use rusqlite::{Connection, OptionalExtension};

use crate::{CommandFailed, StoreError};

/// What a printing default names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Default {
    /// The default label design.
    Design,
    /// The default labels sheet or cards sheet.
    Sheet,
    /// The default card design.
    CardDesign,
}

/// Refuses a design or sheet the printing defaults name, saying which defaults.
pub(crate) fn refuse_default(
    connection: &Connection,
    what: Default,
    id: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    const LABELS: PrintSettingsRefusal = PrintSettingsRefusal::PrintDefault;
    const CARDS: PrintSettingsRefusal = PrintSettingsRefusal::CardPrintDefault;
    let checks: &[(&str, PrintSettingsRefusal)] = match what {
        Default::Design => &[(
            "SELECT 1 FROM label_print_defaults WHERE design_id = ?1",
            LABELS,
        )],
        Default::Sheet => &[
            (
                "SELECT 1 FROM label_print_defaults WHERE sheet_id = ?1",
                LABELS,
            ),
            (
                "SELECT 1 FROM card_print_defaults WHERE sheet_id = ?1",
                CARDS,
            ),
        ],
        Default::CardDesign => &[(
            "SELECT 1 FROM card_print_defaults WHERE design_id = ?1",
            CARDS,
        )],
    };
    for (sql, refusal) in checks {
        let named = connection
            .query_row(sql, [id], |_| Ok(()))
            .optional()
            .map_err(StoreError::from)?;
        if named.is_some() {
            return Err(refused(refusal.clone()));
        }
    }
    Ok(())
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

/// A row's state, or `None` when there is no such row; the table name is fixed here.
fn state_of(connection: &Connection, sql: &str, id: i64) -> Result<Option<String>, StoreError> {
    Ok(connection
        .query_row(sql, [id], |row| row.get(0))
        .optional()?)
}

/// Names `design` and `sheet` as the card printing defaults (patron-cards.md, item 45):
/// each must exist and be in use, unless it is the default already; the sheet must be a
/// cards sheet.
pub(crate) fn set_cards(
    connection: &Connection,
    design: CardDesignId,
    sheet: SheetId,
) -> Result<PrintSettingsOutput, CommandFailed<WriteRefusal>> {
    let (current_design, current_sheet): (Option<i64>, Option<i64>) = connection
        .query_row(
            "SELECT design_id, sheet_id FROM card_print_defaults WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?
        .unwrap_or_default();
    let Some(design_state) = state_of(
        connection,
        "SELECT state FROM card_designs WHERE id = ?1",
        design.0,
    )?
    else {
        return Err(refused(PrintSettingsRefusal::UnknownCardDesign(design)));
    };
    if RowState::from_code(&design_state) != Some(RowState::InUse)
        && current_design != Some(design.0)
    {
        return Err(refused(PrintSettingsRefusal::RetiredCardDesign(design)));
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
    if kind != crate::print_settings::kind_code(SheetKind::Cards) {
        return Err(refused(PrintSettingsRefusal::NotCardsSheet(sheet)));
    }
    if RowState::from_code(&state) != Some(RowState::InUse) && current_sheet != Some(sheet.0) {
        return Err(refused(PrintSettingsRefusal::RetiredSheet(sheet)));
    }
    connection
        .execute(
            "INSERT INTO card_print_defaults (id, design_id, sheet_id) VALUES (1, ?1, ?2)
             ON CONFLICT (id) DO UPDATE SET design_id = ?1, sheet_id = ?2",
            [design.0, sheet.0],
        )
        .map_err(StoreError::from)?;
    Ok(PrintSettingsOutput::DefaultsSaved)
}
