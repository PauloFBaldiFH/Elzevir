// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded extraction of explicitly bound text COPY cells.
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
        let mut records = Vec::new();
        read_rows(
            input,
            MAX_SOURCE_BYTES,
            &[(&self.table, &[&self.column])],
            |cells| {
                if records.len() >= max_rows {
                    return Err("COPY record count limit exceeded".into());
                }
                let value = cells
                    .first_mut()
                    .and_then(Option::take)
                    .filter(|v| !v.is_empty())
                    .ok_or("empty or NULL COPY record")?;
                records.push(value);
                Ok(())
            },
        )?;
        Ok(records)
    }
}

// The scanner enforces one layout per table across all COPY blocks. Resolve it
// once and reuse the slots, even when other tables intervene between blocks.
struct Projection<'a> {
    keys: &'a [&'a str],
    slots: Vec<Option<usize>>,
    cells: Vec<Option<Vec<u8>>>,
}

impl Projection<'_> {
    fn bind(&mut self, columns: &[String]) -> Result<(), &'static str> {
        if !self.slots.is_empty() {
            return Ok(());
        }
        self.slots = columns
            .iter()
            .map(|name| self.keys.iter().position(|k| k == name))
            .collect();
        if self.slots.iter().flatten().count() != self.keys.len() {
            return Err("missing or repeated mapped COPY column");
        }
        Ok(())
    }
}

/// Decode selected cells in recipe order. An empty block still requires its full layout.
pub(in crate::import) fn read_rows(
    input: impl BufRead,
    byte_limit: usize,
    bindings: &[(&str, &[&str])],
    mut visit: impl FnMut(&mut [Option<Vec<u8>>]) -> Result<(), String>,
) -> Result<(), String> {
    let mut selected = std::collections::BTreeMap::new();
    for &(name, keys) in bindings {
        let projection = Projection {
            keys,
            slots: Vec::new(),
            cells: vec![None; keys.len()],
        };
        if selected.insert(name, projection).is_some() {
            return Err("repeated mapped COPY table".into());
        }
    }
    let mut refusal = None;
    let inventory = scan(input, byte_limit, |name, columns, row| {
        let Some(projection) = selected.get_mut(name) else {
            return Ok(());
        };
        projection.bind(columns)?;
        for (slot, value) in projection.slots.iter().zip(row.split(|&b| b == b'\t')) {
            if let Some(i) = slot {
                *projection.cells.get_mut(*i).ok_or("invalid COPY slot")? = if value == br"\N" {
                    None
                } else {
                    Some(decode(value)?)
                };
            }
        }
        visit(&mut projection.cells).map_err(|error| {
            refusal = Some(error);
            "invalid projected COPY row"
        })
    })
    .map_err(|e| match refusal {
        Some(reason) => format!("PostgreSQL inventory: {}: {reason}", e.place),
        None => e.to_string(),
    })?;
    for (name, mut projection) in selected {
        let table = inventory
            .tables
            .get(name)
            .ok_or("missing mapped COPY table")?;
        projection.bind(&table.columns)?;
    }
    Ok(())
}

/// The text of a COPY field, with the escapes `COPY ... TO` writes undone.
pub(in crate::import) fn decode(value: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut bytes = value.iter().copied();
    let mut decoded = Vec::with_capacity(value.len());
    while let Some(b) = bytes.next() {
        decoded.push(if b == b'\\' {
            match bytes.next() {
                Some(b'\\') => b'\\',
                Some(b'n') => b'\n',
                Some(b'r') => b'\r',
                Some(b't') => b'\t',
                Some(b'b') => 0x08,
                Some(b'f') => 0x0C,
                Some(b'v') => 0x0B,
                _ => return Err("unsupported escape in COPY record"),
            }
        } else {
            b
        });
    }
    Ok(decoded)
}
