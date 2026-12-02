// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit registration selection inside a complete `PostgreSQL` COPY source.
use super::{Column, MAX_BYTES};
use crate::import::{postgres, preview::MAX_IMPORT_FILE_BYTES};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::BufRead};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mapping {
    table: String,
    columns: Vec<String>,
}

impl Mapping {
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

    pub(super) fn read(
        &self,
        input: impl BufRead,
        destinations: &[Column],
        mut accept: impl FnMut(Vec<String>, u64) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut number = 0;
        let mut selected_bytes = 0;
        let inventory = postgres::scan(input, MAX_IMPORT_FILE_BYTES, |name, columns, raw| {
            if self.table != name {
                return Ok(());
            }
            if self.columns != columns {
                return Err("changed registration layout");
            }
            selected_bytes += raw.len();
            if selected_bytes > MAX_BYTES {
                return Err("registration input limit exceeded");
            }
            let cells = raw
                .split(|b| *b == b'\t')
                .zip(destinations)
                .map(|(value, dest)| {
                    if *dest == Column::Omit || value == br"\N" {
                        return Ok(String::new());
                    }
                    if value.contains(&b'\\') {
                        return Err("unsupported escape in mapped registration field");
                    }
                    std::str::from_utf8(value)
                        .map(str::to_owned)
                        .map_err(|_| "invalid registration text encoding")
                })
                .collect::<Result<_, _>>()?;
            number += 1;
            accept(cells, number).map_err(|_| "invalid or conflicting native registration")
        })
        .map_err(|e| e.to_string())?;
        if inventory
            .get(&self.table)
            .is_none_or(|table| table.columns != self.columns)
        {
            return Err("missing or changed registration layout".into());
        }
        Ok(())
    }
}
