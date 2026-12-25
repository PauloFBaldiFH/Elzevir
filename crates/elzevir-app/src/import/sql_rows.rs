// SPDX-License-Identifier: GPL-3.0-or-later
//! Project an explicitly selected table into private text cells without interpreting their roles.
use super::{
    independent::HashReader, inspection::MariaDbColumns, koha_sql::DumpProblem, postgres,
    preview::MAX_IMPORT_FILE_BYTES,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io::{BufReader, Read},
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CopyColumns {
    table: String,
    columns: Vec<String>,
}

impl CopyColumns {
    pub(super) fn validate(&self, width: usize) -> Result<(), String> {
        if self.table.is_empty()
            || self.columns.len() != width
            || self.columns.iter().any(String::is_empty)
            || self.columns.iter().collect::<BTreeSet<_>>().len() != width
        {
            return Err("invalid COPY source mapping".into());
        }
        Ok(())
    }

    pub(super) fn read_text(
        &self,
        input: impl Read,
        digest: &str,
        keep: &[bool],
        max_bytes: usize,
        mut accept: impl FnMut(Vec<String>, u64) -> Result<(), String>,
    ) -> Result<(), String> {
        self.validate(keep.len())?;
        let mut source = HashReader::new(input);
        let input = BufReader::new(&mut source);
        let mut refusal = None;
        let mut number = 0;
        let mut selected_bytes = 0;
        let inventory = postgres::scan(input, MAX_IMPORT_FILE_BYTES, |name, columns, raw| {
            if self.table != name {
                return Ok(());
            }
            if self.columns != columns {
                return Err("changed COPY layout");
            }
            selected_bytes += raw.len();
            if selected_bytes > max_bytes {
                return Err("COPY input limit exceeded");
            }
            let cells = raw
                .split(|b| *b == b'\t')
                .zip(keep)
                .map(|(value, &mapped)| {
                    if !mapped || value == br"\N" {
                        return Ok(String::new());
                    }
                    if value.contains(&b'\\') {
                        return Err("unsupported escape in mapped COPY field");
                    }
                    std::str::from_utf8(value)
                        .map(str::to_owned)
                        .map_err(|_| "invalid COPY text encoding")
                })
                .collect::<Result<_, _>>()?;
            number += 1;
            accept(cells, number).map_err(|error| {
                refusal = Some(error);
                "invalid selected row"
            })
        })
        .map_err(|e| refusal.unwrap_or_else(|| e.to_string()))?;
        if inventory
            .tables
            .get(&self.table)
            .is_none_or(|table| table.columns != self.columns)
        {
            return Err("missing or changed COPY layout".into());
        }
        source.verify(digest)
    }
}

impl MariaDbColumns {
    pub(super) fn read_text(
        &self,
        input: impl Read,
        digest: &str,
        keep: &[bool],
        max_bytes: usize,
        mut accept: impl FnMut(Vec<String>, u64) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut number = 0;
        let mut remaining = max_bytes;
        let mut refusal = None;
        let result = self.read(input, digest, keep, |row| {
            number += 1;
            let mut selected = row.iter_mut();
            let mut cells = Vec::with_capacity(keep.len());
            for &mapped in keep {
                if !mapped {
                    cells.push(String::new());
                    continue;
                }
                let bytes = selected
                    .next()
                    .ok_or(DumpProblem::MissingColumns)?
                    .take()
                    .unwrap_or_default();
                remaining = remaining
                    .checked_sub(bytes.len())
                    .ok_or(DumpProblem::Limit("decoded selection bytes"))?;
                cells.push(
                    String::from_utf8(bytes)
                        .map_err(|_| DumpProblem::Syntax("invalid selection text encoding"))?,
                );
            }
            accept(cells, number).map_err(|error| {
                refusal = Some(error);
                DumpProblem::Syntax("invalid selected row")
            })
        });
        result.map_err(|error| refusal.unwrap_or(error))
    }
}
