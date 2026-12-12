// SPDX-License-Identifier: GPL-3.0-or-later
//! Bind opaque source keys at the transport boundary and project one native family at a time.
use super::{MAX_RECORDS, SourceKeys};
use crate::import::{
    RawPlace, RawRecord, encode_source, inspection, koha_sql::DumpProblem, postgres,
    preview::MAX_IMPORT_FILE_BYTES, unimarc, xml_records,
};
use elzevir_marc::{Field, Limits, Subfield, Tag};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Named columns for a complete external-holdings selection.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    /// Maximum whole descriptions in one resumable confirmation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_size: Option<usize>,
    descriptions: Descriptions,
    items: Items,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptions {
    table: String,
    key: String,
    xml: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    allow_shared_control_numbers: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Items {
    table: String,
    key: String,
    parent: String,
    barcode: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    preserve_null_barcodes: bool,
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

impl Items {
    fn barcode(&self, cell: &mut Option<Vec<u8>>) -> Result<Option<String>, DumpProblem> {
        match cell {
            None if self.preserve_null_barcodes => Ok(None),
            None => Err(DumpProblem::Syntax("missing mapped item barcode")),
            Some(_) => required(cell).map(Some),
        }
    }
}

/// Transport and reviewed description and item columns for one SQL member.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelationalMapping {
    /// Named VALUES tuples.
    MariaDb(Mapping),
    /// Named text COPY blocks.
    Copy(Mapping),
}

impl RelationalMapping {
    fn columns(&self) -> &Mapping {
        match self {
            Self::MariaDb(mapping) | Self::Copy(mapping) => mapping,
        }
    }

    /// Whether this selection requests a durable catalog cursor.
    #[must_use]
    pub fn paged(&self) -> bool {
        self.columns().page_size.is_some()
    }

    fn rows(
        &self,
        input: impl std::io::BufRead,
        bindings: &[(&str, &[&str])],
        mut visit: impl FnMut(&mut [Option<Vec<u8>>]) -> Result<(), DumpProblem>,
    ) -> Result<(), String> {
        match self {
            Self::MariaDb(_) => {
                inspection::mariadb_rows(input, bindings, |_, cells| visit(cells)).map(|_| ())
            }
            Self::Copy(_) => postgres::read_rows(input, MAX_IMPORT_FILE_BYTES, bindings, |cells| {
                visit(cells).map_err(|e| e.to_string())
            }),
        }
    }

    pub(super) fn visit(
        &self,
        input: &[u8],
        visit: impl FnMut(RawRecord, SourceKeys) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.paged() {
            return Err("paged catalog requires a resumable selection".into());
        }
        self.read(input, None)?.visit(visit)
    }

    fn read(
        &self,
        input: impl std::io::BufRead,
        selected: Option<&BTreeSet<String>>,
    ) -> Result<PageRows, String> {
        let d = &self.columns().descriptions;
        let h = &self.columns().items;
        let mut bytes = 0usize;
        let mut descriptions = BTreeMap::new();
        let mut holdings = BTreeMap::<String, BTreeMap<String, Field>>::new();
        let mut item_keys = BTreeSet::new();
        self.rows(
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
            |cells| {
                let row_bytes = cells.iter().flatten().map(Vec::len).sum::<usize>();
                match cells {
                    [id, xml] => {
                        let id = required(id)?;
                        if selected.is_some_and(|s| !s.contains(&id)) {
                            return Ok(());
                        }
                        if descriptions.len() >= MAX_RECORDS {
                            return Err(DumpProblem::Limit("joint catalog records"));
                        }
                        let xml = xml
                            .take()
                            .filter(|x| !x.is_empty())
                            .ok_or(DumpProblem::Syntax("empty MARCXML cell"))?;
                        if descriptions.insert(id, xml).is_some() {
                            return Err(DumpProblem::Duplicate("description key"));
                        }
                    }
                    [id, parent, barcode, home, holding, policy] => {
                        let parent = required(parent)?;
                        if selected.is_some_and(|s| !s.contains(&parent)) {
                            return Ok(());
                        }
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
                            let value = if code == b'p' {
                                let Some(value) = h.barcode(value)? else {
                                    continue;
                                };
                                value
                            } else {
                                required(value)?
                            };
                            subfields.push(Subfield {
                                code,
                                value: value.into_bytes(),
                            });
                        }
                        holdings.entry(parent).or_default().insert(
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
                bytes += row_bytes;
                if bytes > super::MAX_BYTES {
                    return Err(DumpProblem::Limit("catalog page bytes"));
                }
                Ok(())
            },
        )?;
        Ok(PageRows {
            allow_shared_control_numbers: d.allow_shared_control_numbers,
            preserve_null_barcodes: h.preserve_null_barcodes,
            descriptions,
            holdings,
        })
    }
}

/// Bounded description cells and external holdings for one transaction.
pub struct PageRows {
    allow_shared_control_numbers: bool,
    preserve_null_barcodes: bool,
    descriptions: BTreeMap<String, Vec<u8>>,
    holdings: BTreeMap<String, BTreeMap<String, Field>>,
}

impl PageRows {
    pub(super) fn is_empty(&self) -> bool {
        self.descriptions.is_empty()
    }
    pub(super) fn visit(
        self,
        mut visit: impl FnMut(RawRecord, SourceKeys) -> Result<(), String>,
    ) -> Result<(), String> {
        let Self {
            allow_shared_control_numbers,
            preserve_null_barcodes,
            descriptions,
            mut holdings,
        } = self;
        for (index, (description, xml)) in (0..).zip(descriptions) {
            let items = holdings.remove(&description).unwrap_or_default();
            let (raw, keys) = project_description(index, xml, items)?;
            visit(
                raw,
                SourceKeys {
                    allow_shared_control_numbers,
                    preserve_null_barcodes,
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

impl RelationalMapping {
    /// Bind the selected table and column semantics independently of the page size.
    /// # Errors
    /// Returns a serialization error if the typed mapping cannot be fingerprinted.
    pub fn bindings_digest(&self) -> Result<String, serde_json::Error> {
        use crate::import::independent::fingerprint;
        let mapping = self.columns();
        // Preserve the pre-COPY fingerprint of existing VALUES cursors.
        match self {
            Self::MariaDb(_) => fingerprint(&(&mapping.descriptions, &mapping.items)),
            Self::Copy(_) => fingerprint(&("copy", &mapping.descriptions, &mapping.items)),
        }
    }

    /// Read the complete key inventory, then extract only the families in the next window.
    /// The caller supplies a fresh, digest-verifying reader for each pass.
    /// # Errors
    /// Rejects invalid layouts, ambiguous keys, orphaned copies and exhausted budgets.
    pub fn read_page<R: std::io::BufRead>(
        &self,
        mut open: impl FnMut() -> Result<R, String>,
        committed: usize,
    ) -> Result<(super::Page, PageRows), String> {
        let size = self
            .columns()
            .page_size
            .filter(|n| (1..=MAX_RECORDS).contains(n))
            .ok_or("invalid catalog page size")?;
        let d = &self.columns().descriptions;
        let h = &self.columns().items;
        let mut descriptions = BTreeSet::new();
        let mut items = BTreeSet::new();
        let mut barcodes = BTreeSet::new();
        let mut parents = BTreeSet::new();
        let mut bytes = 0usize;
        self.rows(
            open()?,
            &[
                (&d.table, &[&d.key]),
                (&h.table, &[&h.key, &h.parent, &h.barcode]),
            ],
            |cells| {
                bytes += cells.iter().flatten().map(Vec::len).sum::<usize>();
                if descriptions.len() + items.len() >= 500_000 || bytes > 48 * 1024 * 1024 {
                    return Err(DumpProblem::Limit("catalog key inventory"));
                }
                match cells {
                    [id] => {
                        if !descriptions.insert(required(id)?) {
                            return Err(DumpProblem::Duplicate("description key"));
                        }
                    }
                    [id, parent, barcode] => {
                        if !items.insert(required(id)?) {
                            return Err(DumpProblem::Duplicate("item key"));
                        }
                        if let Some(code) = h.barcode(barcode)?
                            && !barcodes.insert(code)
                        {
                            return Err(DumpProblem::Duplicate("item barcode"));
                        }
                        parents.insert(required(parent)?);
                    }
                    _ => return Err(DumpProblem::Syntax("invalid catalog key layout")),
                }
                Ok(())
            },
        )?;
        if !parents.is_subset(&descriptions) {
            return Err("unresolved external item parent".into());
        }
        let total = descriptions.len();
        if total == 0 || committed > total {
            return Err("invalid or empty catalog page range".into());
        }
        let selected: BTreeSet<_> = descriptions
            .into_iter()
            .skip(committed)
            .take(size)
            .collect();
        let page = super::Page {
            committed,
            end: committed + selected.len(),
            total,
            source_without_barcode: h
                .preserve_null_barcodes
                .then_some(items.len() - barcodes.len()),
        };
        let rows = self.read(open()?, Some(&selected))?;
        if rows.descriptions.keys().ne(selected.iter()) {
            return Err("catalog page source changed".into());
        }
        Ok((page, rows))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_span_the_atomic_record_limit_and_validate_keys_outside_the_window() {
        use std::fmt::Write;
        let mapping: Mapping = serde_json::from_str(r#"{"page_size":1024,"descriptions":{"table":"editions","key":"id","xml":"xml"},"items":{"table":"stock","key":"id","parent":"parent","barcode":"barcode","home":"a","holding":"b","policy":"p"}}"#).unwrap();
        let mapping = RelationalMapping::MariaDb(mapping);
        let mut sql = String::from(
            "CREATE TABLE stock (id text,parent text,barcode text,a text,b text,p text);\n",
        );
        for n in (0..=MAX_RECORDS).rev() {
            writeln!(
                sql,
                "INSERT INTO editions (id,xml) VALUES ('{n:05}','test');"
            )
            .unwrap();
        }
        let read = |sql: &str, committed| mapping.read_page(|| Ok(sql.as_bytes()), committed);
        let (_, first) = read(&sql, 0).unwrap();
        assert_eq!(first.descriptions.len(), MAX_RECORDS);
        let (last, rows) = read(&sql, MAX_RECORDS).unwrap();
        assert_eq!((last.committed, last.end, last.total), (1024, 1025, 1025));
        assert_eq!(rows.descriptions.keys().next().unwrap(), "01024");
        for invalid in [
            "INSERT INTO editions (id,xml) VALUES ('01024','other');",
            "INSERT INTO stock VALUES ('i','none','scan','a','b','p');",
            "INSERT INTO stock VALUES ('i','01024',NULL,'a','b','p');",
            "INSERT INTO stock VALUES ('i','01024','scan','a','b','p'),('j','01024','scan','a','b','p');",
        ] {
            assert!(read(&format!("{sql}{invalid}"), 0).is_err());
        }
    }
}
