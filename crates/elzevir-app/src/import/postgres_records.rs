// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded extraction of record payloads from a named text COPY column.
use super::scan;
use serde::{Deserialize, Serialize};
use std::io::BufRead;

const MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;

/// Named column in one table of the staged dump.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordColumn {
    table: String,
    column: String,
}

impl RecordColumn {
    /// Read a bounded operator mapping.
    /// # Errors
    /// Refuses malformed, empty, or oversized bindings.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 4096 {
            return Err("COPY column mapping too large".into());
        }
        let binding: Self =
            serde_json::from_slice(bytes).map_err(|_| "invalid COPY column mapping")?;
        binding.validate()?;
        Ok(binding)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.table.is_empty()
            || self.table.len() > 127
            || self.column.is_empty()
            || self.column.len() > 63
        {
            return Err("invalid COPY column mapping".into());
        }
        Ok(())
    }

    /// Read the complete bounded dump and return the selected cells in source order.
    /// # Errors
    /// Rejects missing bindings, NULLs, empty cells, unsupported escapes and incomplete dumps.
    pub fn read(&self, input: impl BufRead, max_rows: usize) -> Result<Vec<Vec<u8>>, String> {
        self.validate()?;
        let position = |columns: &[String]| {
            columns
                .iter()
                .position(|c| c == &self.column)
                .ok_or("missing mapped record column")
        };
        let mut cells = Vec::new();
        let inventory = scan(input, MAX_SOURCE_BYTES, |name, columns, row| {
            if name == self.table {
                if cells.len() >= max_rows {
                    return Err("COPY record count limit exceeded");
                }
                let i = position(columns)?;
                let value = row
                    .split(|&b| b == b'\t')
                    .nth(i)
                    .ok_or("missing COPY record")?;
                if value.is_empty() || value == br"\N" {
                    return Err("empty or NULL COPY record");
                }
                cells.push(decode(value)?);
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
        position(
            &inventory
                .get(&self.table)
                .ok_or("missing mapped record table")?
                .columns,
        )?;
        Ok(cells)
    }
}

fn decode(value: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut bytes = value.iter().copied();
    let mut decoded = Vec::with_capacity(value.len());
    while let Some(b) = bytes.next() {
        decoded.push(if b == b'\\' {
            match bytes.next() {
                Some(b'\\') => b'\\',
                Some(b'n') => b'\n',
                Some(b'r') => b'\r',
                Some(b't') => b'\t',
                _ => return Err("unsupported escape in COPY record"),
            }
        } else {
            b
        });
    }
    Ok(decoded)
}
