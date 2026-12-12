// SPDX-License-Identifier: GPL-3.0-or-later
//! Convert a complete named selection to the same private native rows as the other readers.
use super::{Column, MAX_BYTES, Plan};
use crate::import::{inspection::MariaDbColumns, koha_sql::DumpProblem};
use std::io::BufRead;

pub(super) fn read(
    input: impl BufRead,
    mapping: &MariaDbColumns,
    plan: &Plan,
    mut accept: impl FnMut(Vec<String>, u64) -> Result<(), String>,
) -> Result<(), String> {
    let keep: Vec<_> = plan
        .columns
        .iter()
        .map(|column| *column != Column::Omit)
        .collect();
    let mut number = 0;
    let mut remaining = MAX_BYTES;
    let mut refusal = None;
    let result = mapping.read(input, &plan.source_sha256, &keep, |row| {
        number += 1;
        let mut selected = row.iter_mut();
        let mut cells = Vec::with_capacity(keep.len());
        for &mapped in &keep {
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
                .ok_or(DumpProblem::Limit("decoded registration bytes"))?;
            cells.push(
                String::from_utf8(bytes)
                    .map_err(|_| DumpProblem::Syntax("invalid registration text encoding"))?,
            );
        }
        accept(cells, number).map_err(|error| {
            refusal = Some(error);
            DumpProblem::Syntax("invalid native registration")
        })
    });
    result.map_err(|error| refusal.unwrap_or(error))
}
