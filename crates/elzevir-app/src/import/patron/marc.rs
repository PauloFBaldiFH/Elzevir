// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit institutional fields used for a registration in a MARC envelope.
use super::{Column, MAX_BYTES, MAX_ROWS};
use crate::import::marc_input::{Transport, visit};
use elzevir_marc::Field;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::BufRead,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mapping {
    transport: Transport,
    selectors: Vec<String>,
}
impl Mapping {
    pub(super) fn validate(&self, width: usize) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        let valid = |selector: &str| match selector.as_bytes() {
            [b'0', b'0', digit] => digit.is_ascii_digit(),
            [a, b, c, b'$', code] => {
                [a, b, c].into_iter().all(u8::is_ascii_digit)
                    && (*a != b'0' || *b != b'0')
                    && code.is_ascii_alphanumeric()
            }
            _ => false,
        };
        if self.selectors.len() != width
            || !self.selectors.iter().all(|s| valid(s) && seen.insert(s))
        {
            return Err("invalid or repeated MARC registration selector".into());
        }
        Ok(())
    }
    pub(super) fn read(
        &self,
        input: impl BufRead,
        columns: &[Column],
        mut accept: impl FnMut(Vec<String>, u64) -> Result<(), String>,
    ) -> Result<(), String> {
        let positions: BTreeMap<_, _> =
            self.selectors.iter().map(String::as_str).zip(0..).collect();
        let mut number = 0;
        visit(
            input,
            self.transport,
            MAX_BYTES,
            MAX_ROWS,
            true,
            |record, _, _, _| {
                number += 1;
                let mut cells = vec![None; columns.len()];
                let mut assign = |key: &str, value: &[u8]| {
                    let pos = *positions
                        .get(key)
                        .ok_or_else(|| format!("row {number}: unmapped MARC field"))?;
                    if columns.get(pos) == Some(&Column::Omit) {
                        return Ok(());
                    }
                    let slot = cells.get_mut(pos).ok_or("invalid MARC mapping")?;
                    let text =
                        std::str::from_utf8(value).map_err(|_| "invalid registration encoding")?;
                    if slot.replace(text.to_owned()).is_some() {
                        return Err(format!("row {number}: repeated scalar MARC field"));
                    }
                    Ok(())
                };
                for field in record.fields {
                    let tag = field.tag();
                    match field {
                        Field::Control { value, .. } => assign(&tag.to_string(), &value)?,
                        Field::Data { subfields, .. } => {
                            if subfields.is_empty() {
                                return Err(format!("row {number}: empty MARC field"));
                            }
                            for sf in subfields {
                                assign(&format!("{tag}${}", char::from(sf.code)), &sf.value)?;
                            }
                        }
                    }
                }
                accept(
                    cells.into_iter().map(Option::unwrap_or_default).collect(),
                    number,
                )
            },
        )
    }
}
