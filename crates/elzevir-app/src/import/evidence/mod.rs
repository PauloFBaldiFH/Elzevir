// SPDX-License-Identifier: GPL-3.0-or-later
//! Versioned, read-only field evidence for a stream of decoded rows.
//! See docs/specs/catalog/structural-inventory.md for thresholds and vetoes.
pub mod keys;
mod records;
pub use records::{Classification, Embedded, Location, Outcome, Records, RowCounts};

use super::{
    sheet::suggested_target,
    table::{MAX_TABLE_COLUMNS, MAX_TABLE_ROWS},
};
use elzevir_domain::capture::capture_isbn;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub(crate) const VERSION: u8 = 2;
const ISBN: &str = "Instance.catalog.isbn";
const DISTINCT_LIMIT: usize = 256;
const MIN_ISBNS: usize = 3;

/// Strength of a field proposal. No assessment permits a write.
#[derive(Clone, Copy, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Assessment {
    /// No supported signal.
    #[default]
    Unmapped,
    /// Conflicting, incomplete or competing evidence.
    Ambiguous,
    /// A named field fails validation throughout the column.
    Incompatible,
    /// Sufficient support for a suggestion that still needs approval.
    Likely,
}

/// Aggregate evidence in original column order, without source labels or examples.
#[derive(Serialize)]
pub struct Inventory {
    /// Rules used for this inspection.
    pub version: u8,
    /// Logical rows after the header.
    pub rows: u64,
    /// One report per position, including empty columns.
    pub columns: Vec<Column>,
    /// Class evidence from complete records, separate from scalar suggestions.
    pub records: Records,
}

/// Evidence for one possible source field.
#[derive(Default, Serialize)]
pub struct Column {
    /// One-based position.
    pub position: usize,
    /// Cells containing non-whitespace text.
    pub filled: u64,
    /// Distinct nonblank spellings, unknown after exceeding the bounded set.
    pub distinct: Option<usize>,
    /// Shortest original nonblank cell in UTF-8 bytes.
    pub min_bytes: Option<usize>,
    /// Longest original nonblank cell in UTF-8 bytes.
    pub max_bytes: Option<usize>,
    /// Multi-digit strings that would lose information as numbers.
    pub leading_zeroes: u64,
    /// Checksum-valid complete values.
    pub valid_isbns: u64,
    /// How many were supplied in the 13-digit form.
    pub isbn13: u64,
    /// Independent ISBNs after normalization, saturated at three.
    pub canonical_isbns_up_to_three: usize,
    /// Recognized native destination from the label alone.
    pub header_target: Option<String>,
    /// All proposed destinations, without selecting one.
    pub candidates: Vec<String>,
    /// Another position claims at least one of these destinations.
    pub competing: bool,
    /// Decision after combining column and table evidence.
    pub assessment: Assessment,
    /// Probed record cells at this position, omitted when no cell was probed.
    #[serde(skip_serializing_if = "Embedded::is_empty")]
    pub embedded: Embedded,
}

#[derive(Default)]
struct Accumulator {
    column: Column,
    spellings: BTreeSet<[u8; 32]>,
    canonical: BTreeSet<String>,
}

impl Accumulator {
    fn observe(&mut self, raw: &str) {
        let text = raw.trim();
        if text.is_empty() {
            return;
        }
        let c = &mut self.column;
        c.filled += 1;
        c.min_bytes = Some(c.min_bytes.unwrap_or(raw.len()).min(raw.len()));
        c.max_bytes = Some(c.max_bytes.unwrap_or(raw.len()).max(raw.len()));
        if c.distinct.is_some() {
            let hash = Sha256::digest(raw.as_bytes()).into();
            if self.spellings.len() == DISTINCT_LIMIT && !self.spellings.contains(&hash) {
                c.distinct = None;
                self.spellings.clear();
            } else {
                self.spellings.insert(hash);
                c.distinct = Some(self.spellings.len());
            }
        }
        if text.len() > 1 && text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit()) {
            c.leading_zeroes += 1;
        }
        if text.len() >= 10
            && let Some(isbn) = capture_isbn(text)
        {
            c.valid_isbns += 1;
            if text.bytes().filter(u8::is_ascii_digit).count() == 13 {
                c.isbn13 += 1;
            }
            if self.canonical.len() < MIN_ISBNS {
                self.canonical.insert(isbn);
                c.canonical_isbns_up_to_three = self.canonical.len();
            }
        }
    }
}

fn header_target(label: &str) -> Option<String> {
    if label.len() > 128 {
        return None;
    }
    let normalized: String = label
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let words = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    // Additional hints apply only to inspection, never to saved sheet mappings.
    let alias = match words.as_str() {
        "titre" => "title",
        "code barres" | "code a barres" => "barcode",
        "edicion" => "edition",
        other => other,
    };
    suggested_target(label)
        .or_else(|| suggested_target(alias))
        .filter(|s| s != "ignore")
}

impl Column {
    fn assess(&self, rows: u64) -> Assessment {
        let labeled = self.header_target.as_deref() == Some(ISBN);
        if self.candidates.is_empty() {
            Assessment::Unmapped
        } else if labeled && self.filled > 0 && self.valid_isbns == 0 {
            Assessment::Incompatible
        } else if self.embedded.is_empty()
            && !self.competing
            && self.candidates.len() == 1
            && self.valid_isbns > 0
            && self.valid_isbns == self.filled
            && self.filled * 2 >= rows
            && (labeled || (self.isbn13 > 0 && self.canonical_isbns_up_to_three == MIN_ISBNS))
        {
            Assessment::Likely
        } else {
            Assessment::Ambiguous
        }
    }
}

/// Value-free refusal while inspecting decoded rows.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Missing header or unsupported width.
    #[error("missing or invalid table header")]
    Header,
    /// Failure from the transport, including decoding or interruption.
    #[error("cannot read row {0}")]
    Read(u64),
    /// More logical rows than the inspection budget allows.
    #[error("table row limit exceeded")]
    RowLimit,
    /// Observed row width differs from the header.
    #[error("unexpected column count at row {0}")]
    Width(u64),
}

/// Inspect decoded rows from any bounded reader, starting with the header.
/// The adapter enforces cell and byte limits. Source errors stay private.
/// # Errors
/// Refuses empty input, excessive row or column counts, ragged rows and interrupted reads.
pub fn analyze<E>(
    input: impl IntoIterator<Item = Result<Vec<String>, E>>,
) -> Result<Inventory, Error> {
    analyze_rows::<String, _>(input)
}

// The relationship search already owns bounded rows. Borrow them for the
// same classification as a streamed single table.
fn analyze_rows<C: AsRef<str>, E>(
    input: impl IntoIterator<Item = Result<impl AsRef<[C]>, E>>,
) -> Result<Inventory, Error> {
    let mut input = input.into_iter();
    let headers = input
        .next()
        .ok_or(Error::Header)?
        .map_err(|_| Error::Read(1))?;
    let headers = headers.as_ref();
    if headers.is_empty() || headers.len() > MAX_TABLE_COLUMNS {
        return Err(Error::Header);
    }
    let mut fields: Vec<_> = headers
        .iter()
        .enumerate()
        .map(|(index, label)| Accumulator {
            column: Column {
                position: index + 1,
                header_target: header_target(label.as_ref()),
                distinct: Some(0),
                ..Column::default()
            },
            ..Accumulator::default()
        })
        .collect();
    let mut rows = 0;
    let mut records = Records::default();
    for row in input {
        rows += 1;
        if rows >= MAX_TABLE_ROWS {
            return Err(Error::RowLimit);
        }
        let cells = row.map_err(|_| Error::Read(rows + 1))?;
        let cells = cells.as_ref();
        if cells.len() != fields.len() {
            return Err(Error::Width(rows + 1));
        }
        let mut evidence = records::Row::default();
        for (field, cell) in fields.iter_mut().zip(cells) {
            field.observe(cell.as_ref());
            records.observe(&mut evidence, rows + 1, &mut field.column, cell.as_ref());
        }
        records.rows.add(&evidence);
    }

    let mut claims = BTreeMap::<String, usize>::new();
    let mut columns = Vec::with_capacity(fields.len());
    for field in fields {
        let mut c = field.column;
        c.candidates.extend(c.header_target.clone());
        if c.valid_isbns > 0 && c.header_target.as_deref() != Some(ISBN) {
            c.candidates.push(ISBN.to_owned());
        }
        for target in &c.candidates {
            *claims.entry(target.clone()).or_default() += 1;
        }
        columns.push(c);
    }
    for c in &mut columns {
        c.competing = c
            .candidates
            .iter()
            .any(|t| claims.get(t).is_some_and(|n| *n > 1));
        c.assessment = c.assess(rows);
    }
    records.classify(&columns, rows);
    Ok(Inventory {
        version: VERSION,
        records,
        rows,
        columns,
    })
}
