// SPDX-License-Identifier: GPL-3.0-or-later
//! Whole tables of a VALUES dump: which there are, and the rows of some
//! (ADR 0047).
use std::io::BufRead;

use super::projection::{Refused, project};
use super::read;
use crate::import::dump_tables::DumpTable;
use crate::import::koha_sql::DumpProblem;

/// A table and the columns wanted of it.
pub(crate) struct SelectedTable {
    /// Name as the listing gives it.
    pub(crate) name: String,
    /// Columns, in the order their cells are given.
    pub(crate) columns: Vec<String>,
}

/// Lists every table with rows or a declaration.
pub(crate) fn dump_tables(input: impl BufRead) -> Result<Vec<DumpTable>, String> {
    let tables = read(input)
        .map_err(|error| format!("SQL VALUES at byte {}: {}", error.offset, error.problem))?;
    let listed = tables.into_iter().map(|(name, table)| {
        let mut columns = table.declared_columns.unwrap_or_default();
        for column in table.layouts.iter().flat_map(|layout| &layout.columns) {
            for name in column {
                if !columns.contains(name) {
                    columns.push(name.clone());
                }
            }
        }
        let named = table
            .layouts
            .iter()
            .filter_map(|layout| layout.columns.as_ref());
        let partial = columns
            .iter()
            .filter(|column| named.clone().any(|names| !names.contains(column)))
            .cloned()
            .collect();
        DumpTable {
            name,
            rows: table.rows,
            deleted: 0,
            partial,
            unnamed: columns.is_empty()
                || table.layouts.iter().any(|layout| layout.columns.is_none()),
            columns,
            lists: std::collections::BTreeSet::new(),
            keys: table.keys,
        }
    });
    Ok(listed.collect())
}

/// Gives each row of the selected tables, in dump order, with the table's
/// place in `selected` and its cells.
pub(crate) fn write_tables(
    input: impl BufRead,
    selected: &[SelectedTable],
    mut row: impl FnMut(usize, &mut [Option<Vec<u8>>]) -> Result<(), String>,
) -> Result<(), TableRefused> {
    let columns: Vec<Vec<&str>> = selected
        .iter()
        .map(|table| table.columns.iter().map(String::as_str).collect())
        .collect();
    let bindings: Vec<_> = selected
        .iter()
        .zip(&columns)
        .map(|(table, columns)| (table.name.as_str(), columns.as_slice()))
        .collect();
    let mut refusal = None;
    let read = project(input, &bindings, None, |place, cells| {
        row(place, cells).map_err(|error| {
            refusal = Some(error);
            DumpProblem::Syntax("a value of a chosen table cannot be written")
        })
    });
    match (read, refusal) {
        (Ok(_), _) => Ok(()),
        (Err(_), Some(reason)) => Err(TableRefused { cell: None, reason }),
        (Err(Refused { cell, reason }), None) => Err(TableRefused { cell, reason }),
    }
}

/// Why the rows stopped, and on which selected cell when it was one.
pub(crate) struct TableRefused {
    /// Place of the table in the selection and of its column.
    pub(crate) cell: Option<(usize, usize)>,
    /// Reason, without values.
    pub(crate) reason: String,
}
