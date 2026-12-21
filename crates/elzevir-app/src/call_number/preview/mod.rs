// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only comparison of a proposed section with an installed author table.

use crate::import::table::{Delimiter, Encoding, ErrorKind, TableReader};
use elzevir_domain::call_number::{AuthorTable, MAX_TABLE_LINES, name_key, split_row};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Instant};

mod review;
mod version;
pub use review::{Baseline, Review, Submission};
pub use version::{Refusal, Version};

/// Same byte ceiling as the installed file.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

/// One-based columns. Without a sheet, a missing delimiter means printed rows.
#[derive(Deserialize, Serialize)]
pub struct Mapping {
    sheet: Option<usize>,
    delimiter: Option<Delimiter>,
    encoding: Encoding,
    header: Option<bool>,
    heading: Option<usize>,
    number: Option<usize>,
    paired: Option<usize>,
    /// Absent for a standalone check, empty for the default section.
    pub section: Option<String>,
}

/// Counts cover the whole input. Examples and line references are bounded.
#[derive(Default, Serialize)]
pub struct Report {
    /// Absent when no saved section was compared.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub impact: Option<super::versions::Impact>,
    sheet: Option<String>,
    sheets: usize,
    #[serde(flatten)]
    outcome: Outcome,
    numeric: usize,
    accepted: usize,
    rejected: usize,
    repeated: usize,
    conflicts: usize,
    added: usize,
    changed: usize,
    removed: usize,
    sample: Vec<(usize, String, String)>,
    issues: Vec<(usize, &'static str, usize)>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Candidate(Version),
    Withheld(Refusal),
}

impl Default for Outcome {
    fn default() -> Self {
        Self::Withheld(Refusal::Empty)
    }
}

impl Report {
    /// Borrow the validated section without serializing the institutional data.
    ///
    /// # Errors
    /// Returns the reason the proposal needs correction or review.
    pub fn candidate(&self) -> Result<&Version, Refusal> {
        match &self.outcome {
            Outcome::Candidate(version) => Ok(version),
            Outcome::Withheld(reason) => Err(*reason),
        }
    }
}

#[derive(Default)]
struct Check {
    report: Report,
    seen: BTreeMap<String, Seen>,
}

struct Seen {
    first: usize,
    heading: String,
    number: String,
}

impl Check {
    fn finish(&mut self, baseline: Option<&AuthorTable>) {
        self.report.outcome = match self.version() {
            Ok(version) => Outcome::Candidate(version),
            Err(reason) => Outcome::Withheld(reason),
        };
        if let Some(table) = baseline {
            for entry in table.rows(0) {
                match self.seen.remove(&entry.key) {
                    None => self.report.removed += 1,
                    Some(row) if row.number != entry.number => self.report.changed += 1,
                    _ => {}
                }
            }
            self.report.added = self.seen.len();
        }
    }

    fn workbook(
        &mut self,
        bytes: &[u8],
        position: usize,
        columns: (usize, usize, usize),
        header: bool,
        start: Instant,
    ) -> Result<(), (&'static str, u64)> {
        use crate::import::containers::{self, Error};
        let (h, n, second) = columns;
        let limit = ("limit", 0);
        let problem = |e| match e {
            Error::Limit(_) => limit,
            Error::Selection => ("sheet", 0),
            Error::Cell { row, .. } => ("workbook", row),
            _ => ("workbook", 0),
        };
        if containers::has_formulas(bytes, start).map_err(problem)? {
            return Err(("formula", 0));
        }
        let sheet = containers::preview_sheet(bytes, position, n, start).map_err(problem)?;
        self.report.sheet = Some(sheet.name);
        self.report.sheets = sheet.count;
        for (i, row) in sheet.rows.into_iter().enumerate() {
            if start.elapsed().as_secs() >= 10 {
                return Err(limit);
            }
            if (i == 0 && header) || row.cells.iter().all(String::is_empty) {
                continue;
            }
            let line = usize::try_from(row.number).map_err(|_| limit)?;
            if sheet.numeric.contains(&row.number) {
                self.report.numeric += 1;
                self.issue(line, "numeric", 0);
            }
            self.mapped(line, &row.cells, h, n, second);
        }
        Ok(())
    }

    fn mapped(&mut self, line: usize, cells: &[String], h: usize, n: usize, second: usize) {
        let cell = |col: usize| cells.get(col - 1).map_or("", |s| s.trim());
        let left = cell(h);
        let right = if second == 0 { "" } else { cell(second) };
        if cells.len() < h.max(n).max(second) || (left.is_empty() && right.is_empty()) {
            self.reject(line);
            return;
        }
        for heading in [left, right].into_iter().filter(|s| !s.is_empty()) {
            self.entry(line, heading, cell(n));
        }
    }

    fn issue(&mut self, line: usize, kind: &'static str, first: usize) {
        if self.report.issues.len() < 1000 {
            self.report.issues.push((line, kind, first));
        }
    }

    fn reject(&mut self, line: usize) {
        self.report.rejected += 1;
        self.issue(line, "invalid", 0);
    }

    fn entry(&mut self, line: usize, heading: &str, number: &str) {
        let heading = heading.trim();
        let number = number.trim();
        let key = name_key(heading);
        if heading.len() + number.len() >= 512
            || heading.chars().any(char::is_control)
            || !key.starts_with(|c: char| c.is_ascii_lowercase())
            || number.is_empty()
            || !number.bytes().all(|c| c.is_ascii_digit())
        {
            self.reject(line);
            return;
        }
        if let Some(row) = self.seen.get(&key) {
            let first = row.first;
            if row.number == number {
                self.report.repeated += 1;
                self.issue(line, "repeat", first);
            } else {
                self.report.conflicts += 1;
                self.issue(line, "conflict", first);
            }
            return;
        }
        self.seen.insert(
            key,
            Seen {
                first: line,
                heading: heading.to_owned(),
                number: number.to_owned(),
            },
        );
        self.report.accepted += 1;
        if self.report.sample.len() < 10 {
            self.report
                .sample
                .push((line, heading.to_owned(), number.to_owned()));
        }
    }
}

fn syntax(error: &crate::import::table::TableError) -> (&'static str, u64) {
    let kind = match error.kind {
        ErrorKind::InvalidUtf8 => "encoding",
        ErrorKind::InvalidQuote | ErrorKind::UnclosedQuote => "quotes",
        _ => "limit",
    };
    (kind, error.row)
}

fn breaks(bytes: &[u8]) -> usize {
    let mut cr = false;
    let mut count = 0;
    for &b in bytes {
        if b == b'\r' || (b == b'\n' && !cr) {
            count += 1;
        }
        cr = b == b'\r';
    }
    count
}

fn invalid_text(bytes: &[u8]) -> bool {
    let last_line = !bytes.is_empty() && !bytes.ends_with(b"\n") && !bytes.ends_with(b"\r");
    bytes.contains(&0) || breaks(bytes) + usize::from(last_line) > MAX_TABLE_LINES
}

/// Preview without mutation. Fatal errors never yield a partial comparison.
///
/// # Errors
/// Returns a diagnostic code and logical record (zero for a file-level problem).
pub fn check(
    bytes: &[u8],
    map: &Mapping,
    installed: Option<&AuthorTable>,
) -> Result<Report, (&'static str, u64)> {
    let baseline = map
        .section
        .as_deref()
        .map(|id| installed.and_then(|t| t.select(id)).ok_or(("missing", 0)))
        .transpose()?;
    check_selected(bytes, map, baseline)
}

/// As [`check`], comparing with the section generation reads now (CN-04c).
///
/// # Errors
/// As [`check`], and `unverified` when the managed selection failed verification.
pub fn check_view(
    bytes: &[u8],
    map: &Mapping,
    tables: &super::Tables,
) -> Result<Report, (&'static str, u64)> {
    let baseline = match map.section.as_deref() {
        Some(id) => Some(
            tables
                .section(id)
                .map_err(|_| ("unverified", 0))?
                .ok_or(("missing", 0))?,
        ),
        None => None,
    };
    check_selected(bytes, map, baseline)
}

fn check_selected(
    bytes: &[u8],
    map: &Mapping,
    baseline: Option<&AuthorTable>,
) -> Result<Report, (&'static str, u64)> {
    let start = Instant::now();
    let limit = ("limit", 0);
    if bytes.len() > MAX_BYTES || (map.sheet.is_none() && invalid_text(bytes)) {
        return Err(limit);
    }
    let mut check = Check::default();
    if map.delimiter.is_some() || map.sheet.is_some() {
        let h = map.heading.unwrap_or(1);
        let n = map.number.unwrap_or(2);
        let second = map.paired.unwrap_or(0);
        if h == 0 || n == 0 || h == n || second == h || second == n || h.max(n).max(second) > 64 {
            return Err(("mapping", 0));
        }
        if let Some(delimiter) = map.delimiter {
            if map.sheet.is_some() {
                return Err(("mapping", 0));
            }
            let reader =
                TableReader::new(bytes, delimiter, map.encoding).map_err(|e| syntax(&e))?;
            let mut line = 1;
            let mut last = 0;
            for row in reader {
                let row = row.map_err(|e| syntax(&e))?;
                let offset = usize::try_from(row.offset).map_err(|_| limit)?;
                line += breaks(bytes.get(last..offset).ok_or(limit)?);
                last = offset;
                if row.number > MAX_TABLE_LINES as u64
                    || row.cells.len() > 64
                    || start.elapsed().as_secs() >= 10
                {
                    return Err(limit);
                }
                if row.number == 1 && map.header == Some(true) {
                    continue;
                }
                check.mapped(line, &row.cells, h, n, second);
            }
        } else if let Some(position) = map.sheet {
            check.workbook(
                bytes,
                position,
                (h, n, second),
                map.header == Some(true),
                start,
            )?;
        }
    } else {
        let latin: String;
        let text = match map.encoding {
            Encoding::Utf8 => std::str::from_utf8(bytes).map_err(|_| ("encoding", 0))?,
            Encoding::Latin1 => {
                latin = bytes.iter().copied().map(char::from).collect();
                &latin
            }
        };
        for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            if i >= MAX_TABLE_LINES || start.elapsed().as_secs() >= 10 {
                return Err(limit);
            }
            let row = raw.trim();
            if row.is_empty() || row.starts_with('#') {
                continue;
            }
            if row.starts_with('@') {
                return Err(("section", 0));
            }
            if raw.len() <= 512
                && let Some((left, digits, right)) = split_row(row)
            {
                for heading in [left, right].into_iter().filter(|s| !s.is_empty()) {
                    check.entry(i + 1, heading, digits);
                }
            } else {
                check.reject(i + 1);
            }
        }
    }
    check.finish(baseline);
    if start.elapsed().as_secs() >= 10 {
        return Err(limit);
    }
    Ok(check.report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printed_and_delimited_pairs_keep_lines_and_leading_zeroes() -> Result<(), (&'static str, u64)>
    {
        let mut map = Mapping {
            sheet: None,
            delimiter: None,
            encoding: Encoding::Utf8,
            header: None,
            heading: None,
            number: None,
            paired: None,
            section: None,
        };
        let r = check(b"# test\nAb 007 Cb\nAb 008", &map, None)?;
        assert_eq!((r.accepted, r.conflicts), (2, 1));
        assert_eq!(r.issues, [(3, "conflict", 2)]);
        map.delimiter = Some(Delimiter::Tab);
        map.paired = Some(3);
        map.encoding = Encoding::Latin1;
        let r = check(b"\r\n\xc9b\t007\tCb\rCb\t007\t", &map, None)?;
        assert_eq!(
            r.sample,
            [
                (2, "Éb".into(), "007".into()),
                (2, "Cb".into(), "007".into())
            ]
        );
        assert_eq!(r.issues, [(3, "repeat", 2)]);
        map.number = Some(3);
        assert_eq!(check(b"", &map, None).err(), Some(("mapping", 0)));
        Ok(())
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    #[test]
    fn preview_identifies_exact_version_without_returning_payload() {
        let mapping: Mapping =
            serde_json::from_str(r#"{"encoding":"utf8","delimiter":"comma"}"#).unwrap();
        let report = check(b"B29,029\r\nAbe,007\nAbe,007", &mapping, None).unwrap();
        let json = serde_json::to_value(report).unwrap();
        assert_eq!(
            json["candidate"],
            serde_json::json!({
                "format":1,
                "sha256":"e75108ffdd0272c693a80a32ae70634cf2038064996fca1884347326b6c1aeff"
            })
        );
    }
}
