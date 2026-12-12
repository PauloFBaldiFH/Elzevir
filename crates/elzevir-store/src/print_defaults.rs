// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's printing defaults on SQLite (docs/specs/catalog/labels.md, item 65): the
//! label design and labels sheet the quick prints use. A row named as a default is in use,
//! so it can be neither retired nor deleted.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::print_settings::PrintSettingsRefusal;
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
