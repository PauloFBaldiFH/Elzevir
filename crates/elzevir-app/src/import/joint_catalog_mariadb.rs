// SPDX-License-Identifier: GPL-3.0-or-later
//! Bind opaque source keys at the transport boundary and project one native family at a time.
use super::{MAX_RECORDS, SourceKeys};
use crate::import::{
    RawPlace, RawRecord, encode_source, inspection, koha_sql::DumpProblem, unimarc, xml_records,
};
use elzevir_marc::{Field, Limits, Subfield, Tag};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Named columns for a complete external-holdings selection.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    descriptions: Descriptions,
    items: Items,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptions {
    table: String,
    key: String,
    xml: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Items {
    table: String,
    key: String,
    parent: String,
    barcode: String,
    home: String,
    holding: String,
    policy: String,
}

fn required(cell: &mut Option<Vec<u8>>) -> Result<String, DumpProblem> {
    let value = String::from_utf8(cell.take().unwrap_or_default())
        .map_err(|_| DumpProblem::Syntax("invalid catalog cell encoding"))?;
    if value.is_empty()
        || value.len() > 256
        || value.trim() != value
        || value.chars().any(char::is_control)
    {
        return Err(DumpProblem::Syntax("invalid selected catalog key or code"));
    }
    Ok(value)
}

impl Mapping {
    pub(super) fn visit(
        &self,
        input: &[u8],
        mut visit: impl FnMut(RawRecord, SourceKeys) -> Result<(), String>,
    ) -> Result<(), String> {
        let d = &self.descriptions;
        let h = &self.items;
        let mut descriptions = BTreeMap::new();
        let mut holdings = BTreeMap::<String, BTreeMap<String, Field>>::new();
        let mut item_keys = BTreeSet::new();
        inspection::mariadb_rows(
            input,
            &[
                (&d.table, &[&d.key, &d.xml]),
                (
                    &h.table,
                    &[
                        &h.key, &h.parent, &h.barcode, &h.home, &h.holding, &h.policy,
                    ],
                ),
            ],
            |_, cells| {
                match cells {
                    [id, xml] => {
                        if descriptions.len() >= MAX_RECORDS {
                            return Err(DumpProblem::Limit("joint catalog records"));
                        }
                        let xml = xml
                            .take()
                            .filter(|x| !x.is_empty())
                            .ok_or(DumpProblem::Syntax("empty MARCXML cell"))?;
                        if descriptions.insert(required(id)?, xml).is_some() {
                            return Err(DumpProblem::Duplicate("description key"));
                        }
                    }
                    [id, parent, barcode, home, holding, policy] => {
                        if item_keys.len() >= 32_768 {
                            return Err(DumpProblem::Limit("joint catalog items"));
                        }
                        let id = required(id)?;
                        if !item_keys.insert(id.clone()) {
                            return Err(DumpProblem::Duplicate("item key"));
                        }
                        let mut subfields = Vec::new();
                        for (code, value) in [
                            (b'a', home),
                            (b'b', holding),
                            (b'p', barcode),
                            (b'y', policy),
                        ] {
                            subfields.push(Subfield {
                                code,
                                value: required(value)?.into_bytes(),
                            });
                        }
                        holdings.entry(required(parent)?).or_default().insert(
                            id,
                            Field::Data {
                                tag: Tag::new(*b"952"),
                                indicators: *b"  ",
                                subfields,
                            },
                        );
                    }
                    _ => return Err(DumpProblem::Syntax("invalid catalog binding")),
                }
                Ok(())
            },
        )?;
        for (index, (description, xml)) in (0..).zip(descriptions) {
            let items = holdings.remove(&description).unwrap_or_default();
            let (raw, keys) = project_description(index, xml, items)?;
            visit(
                raw,
                SourceKeys {
                    description,
                    items: keys,
                },
            )?;
        }
        if !holdings.is_empty() {
            return Err("unresolved external item parent".into());
        }
        Ok(())
    }
}

fn project_description(
    index: u64,
    xml: Vec<u8>,
    items: BTreeMap<String, Field>,
) -> Result<(RawRecord, Vec<String>), String> {
    let (mut record, offset, mut text) = {
        let mut reader = xml_records(xml.as_slice());
        let row = reader
            .next()
            .transpose()
            .map_err(|_| "invalid catalog XML cell")?
            .ok_or("empty catalog XML cell")?;
        if reader.next().is_some() {
            return Err("invalid or multiple records in catalog XML cell".into());
        }
        row
    };
    if unimarc::recognizes(&record) || record.fields.iter().any(|f| f.tag().as_bytes() == b"952") {
        return Err("external holdings require MARC21 with separately described items".into());
    }
    if record.fields.len() + items.len() > Limits::default().max_fields {
        return Err("joint catalog field limit exceeded".into());
    }
    let mut keys = Vec::with_capacity(items.len());
    for (key, field) in items {
        keys.push(key);
        record.fields.push(field);
    }
    text.bytes = xml;
    let raw = encode_source(&record, RawPlace { index, offset }, text)
        .map_err(|_| "catalog record exceeds MARC limits")?;
    Ok((raw, keys))
}
