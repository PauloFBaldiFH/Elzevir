// SPDX-License-Identifier: GPL-3.0-or-later
//! Locate the escaped documents and external copy blocks in the immutable member.
use crate::import::preview::MAX_IMPORT_FILE_BYTES;
use elzevir_marc::{Field, MarcXmlReader, Record, XmlLimits};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, Read},
};

#[derive(Default, Serialize)]
pub struct Inventory {
    /// Complete descriptions read.
    pub records: u64,
    /// Unique external proposals with agreeing bibliographic evidence.
    pub proposals: u64,
    /// Internal MARC holdings encountered.
    pub internal_952: u64,
    decisions: BTreeMap<Decision, u64>,
    page: Vec<Row>,
}

#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Proposed,
    IdentityConflict,
    ReviewBlock,
    DuplicateBarcode,
    EmbeddedItems,
}

#[derive(Serialize)]
struct Row {
    line: u64,
    start: u64,
    xml_start: u64,
    suffix_start: u64,
    end: u64,
    decision: Decision,
}

pub(super) fn read(mut input: impl BufRead) -> Result<Inventory, String> {
    let mut report = Inventory::default();
    let mut bytes = Vec::new();
    let mut offset = 0;
    // First occurrence and outcome let later claims retract earlier proposals, even off page.
    let mut barcodes = BTreeMap::<String, (u64, Decision)>::new();
    loop {
        bytes.clear();
        let size = (&mut input)
            .take(4 * 1024 * 1024 + 1)
            .read_until(b'\n', &mut bytes)
            .map_err(|_| "report input interrupted")?;
        if size == 0 {
            break;
        }
        if size > 4 * 1024 * 1024
            || offset + size as u64 > MAX_IMPORT_FILE_BYTES as u64
            || report.records >= 100_000
        {
            return Err("report source limit exceeded".into());
        }
        let line = report.records + 1;
        let (mut row, n952, barcode) = parse(&bytes, offset, line)
            .map_err(|why| format!("report line {line}, byte {offset}: {why}"))?;
        offset = row.end;
        if let Some(barcode) = barcode {
            use std::collections::btree_map::Entry;
            match barcodes.entry(barcode.to_owned()) {
                Entry::Vacant(v) => {
                    v.insert((line, row.decision));
                }
                Entry::Occupied(mut v) => {
                    let (first, decision) = v.get_mut();
                    if *decision != Decision::DuplicateBarcode {
                        if let Some(count) = report.decisions.get_mut(decision) {
                            *count -= 1;
                        }
                        *report
                            .decisions
                            .entry(Decision::DuplicateBarcode)
                            .or_default() += 1;
                        if let Some(old) = report.page.iter_mut().find(|r| r.line == *first) {
                            old.decision = Decision::DuplicateBarcode;
                        }
                        *decision = Decision::DuplicateBarcode;
                    }
                    row.decision = Decision::DuplicateBarcode;
                }
            }
        }
        report.records += 1;
        report.internal_952 += n952;
        *report.decisions.entry(row.decision).or_default() += 1;
        if report.page.len() < 50 {
            report.page.push(row);
        }
    }
    if report.records == 0 {
        return Err("empty MARCXML report".into());
    }
    report.proposals = report
        .decisions
        .get(&Decision::Proposed)
        .copied()
        .unwrap_or_default();
    Ok(report)
}

fn parse(bytes: &[u8], offset: u64, line: u64) -> Result<(Row, u64, Option<&str>), &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "expected UTF-8 report")?;
    let (prefix, tail) = text.split_once("<?xml").ok_or("missing XML declaration")?;
    let (_, suffix) = tail
        .rsplit_once("</record>")
        .ok_or("incomplete XML record")?;
    let id = prefix
        .split_whitespace()
        .next()
        .ok_or("missing report identifier")?;
    let encoded = text
        .get(prefix.len()..text.len() - suffix.len())
        .ok_or("invalid XML range")?;
    let xml = decode(encoded)?;
    let mut reader = MarcXmlReader::new(xml.as_slice(), XmlLimits::default());
    let record = reader
        .next()
        .ok_or("missing MARCXML record")?
        .map_err(|_| "invalid bibliographic MARCXML")?;
    if reader.next().is_some() {
        return Err("expected one complete MARCXML record");
    }
    let xml_start = offset + prefix.len() as u64;
    let end = offset + bytes.len() as u64;
    let suffix_start = end - suffix.len() as u64;
    let block = suffix
        .trim()
        .strip_prefix("\\n")
        .unwrap_or(suffix.trim())
        .trim();
    let fields = block
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or("incomplete external holding block")?;
    let (barcode, known) = holding(fields)?;
    let internal = record
        .fields
        .iter()
        .filter(|f| f.tag().as_bytes() == b"952")
        .count() as u64;
    let decision = if !agrees(&record, id.as_bytes()) {
        Decision::IdentityConflict
    } else if internal != 0 {
        Decision::EmbeddedItems
    } else if !known || barcode.is_none() {
        Decision::ReviewBlock
    } else {
        Decision::Proposed
    };
    Ok((
        Row {
            line,
            start: offset,
            xml_start,
            suffix_start,
            end,
            decision,
        },
        internal,
        barcode,
    ))
}
fn agrees(record: &Record, id: &[u8]) -> bool {
    let mut control = record.fields.iter().filter_map(|f| match f {
        Field::Control { tag, value } if tag.as_bytes() == b"001" => Some(value.as_slice()),
        _ => None,
    });
    let mut local = record
        .fields
        .iter()
        .filter_map(|f| match f {
            Field::Data { tag, subfields, .. } if tag.as_bytes() == b"999" => Some(subfields),
            _ => None,
        })
        .flatten()
        .filter(|sf| sf.code == b'c');
    control.next() == Some(id)
        && control.next().is_none()
        && local.next().is_none_or(|v| v.value == id)
        && local.next().is_none()
}
fn holding(fields: &str) -> Result<(Option<&str>, bool), &'static str> {
    let mut seen = BTreeSet::new();
    let mut barcode = None;
    let mut known = true;
    let separator = if fields.contains(" | ") { " | " } else { "|" };
    for part in fields.split(separator) {
        if part.contains('|') {
            return Err("inconsistent external field separators");
        }
        let (k, v) = part.split_once(':').ok_or("malformed external field")?;
        if seen.len() >= 64 || k.is_empty() || k.len() > 128 {
            return Err("invalid external field count or name");
        }
        if !seen.insert(k) {
            return Err("duplicate external field");
        }
        if k == "barcode" && !v.trim().is_empty() {
            if v.len() > 128 {
                return Err("external identifier too long");
            }
            known &= v == v.trim();
            barcode = Some(v.trim());
        }
        known &= matches!(
            k,
            "barcode"
                | "callnumber"
                | "homebranch"
                | "holdingbranch"
                | "itype"
                | "location"
                | "ccode"
                | "dateaccessioned"
        );
    }
    Ok((barcode, known))
}

fn decode(encoded: &str) -> Result<Vec<u8>, &'static str> {
    let mut bytes = encoded.bytes();
    let mut xml = Vec::with_capacity(encoded.len());
    while let Some(b) = bytes.next() {
        xml.push(if b == b'\\' {
            match bytes.next() {
                Some(b'n') => b'\n',
                Some(b'r') => b'\r',
                Some(b't') => b'\t',
                Some(b'\\') => b'\\',
                _ => return Err("unrecognized XML report escape"),
            }
        } else {
            b
        });
    }
    Ok(xml)
}
