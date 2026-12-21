// SPDX-License-Identifier: GPL-3.0-or-later
//! Canonical section content. Only its fingerprint travels with the preview.

use super::{AuthorTable, Check, MAX_BYTES, MAX_TABLE_LINES};
use serde::Serialize;
use sha2::{Digest, Sha256};

const FORMAT: u8 = 1;

/// A verified section, with provenance and activation kept separate.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Version {
    format: u8,
    sha256: String,
    #[serde(skip)]
    content: String,
}

/// Why a proposed or stored section cannot be used as a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// No usable entries.
    #[error("empty section")]
    Empty,
    /// Some input was skipped.
    #[error("invalid entries")]
    Invalid,
    /// A normalized key has multiple numbers.
    #[error("conflicting numbers")]
    Conflict,
    /// Spreadsheet formatting may have changed the number.
    #[error("review numeric cells as text")]
    Numeric,
    /// The canonical representation exceeds the installed table limits.
    #[error("expanded section exceeds limits")]
    Limit,
    /// The production reader cannot reproduce this section exactly.
    #[error("noncanonical content")]
    Content,
    /// Numbers decrease within one initial group.
    #[error("review decimal order")]
    Order,
    /// An unknown encoding version.
    #[error("unsupported author table format")]
    Format,
    /// The recorded digest disagrees with the content.
    #[error("author table digest mismatch")]
    Digest,
}

impl Check {
    pub(super) fn version(&self) -> Result<Version, Refusal> {
        if self.report.conflicts > 0 {
            return Err(Refusal::Conflict);
        }
        if self.report.rejected > 0 {
            return Err(Refusal::Invalid);
        }
        if self.report.numeric > 0 {
            return Err(Refusal::Numeric);
        }
        if self.seen.is_empty() {
            return Err(Refusal::Empty);
        }
        if self.seen.len() > MAX_TABLE_LINES {
            return Err(Refusal::Limit);
        }
        Version::from_rows(
            self.seen
                .iter()
                .map(|(key, row)| (key.as_str(), row.number.as_str(), row.heading.as_str())),
        )
    }
}

impl Version {
    pub(super) fn capture(table: &AuthorTable) -> Result<Self, Refusal> {
        let report = table.report();
        if !report.not_understood.is_empty()
            || !report.repeated.is_empty()
            || !report.out_of_order.is_empty()
        {
            return Err(Refusal::Invalid);
        }
        Self::from_rows(
            table
                .rows(0)
                .map(|row| (row.key.as_str(), row.number.as_str(), row.text.as_str())),
        )
    }

    fn from_rows<'a>(
        rows: impl Iterator<Item = (&'a str, &'a str, &'a str)>,
    ) -> Result<Self, Refusal> {
        let mut content = String::new();
        let mut keys = Vec::new();
        for (key, number, heading) in rows {
            if content.len() + number.len() + heading.len() + 2 > MAX_BYTES {
                return Err(Refusal::Limit);
            }
            keys.push(key);
            content.push_str(number);
            content.push('\t');
            content.push_str(heading);
            content.push('\n');
        }
        let table = decode(&content)?;
        if !table.rows(0).map(|row| row.key.as_str()).eq(keys) {
            return Err(Refusal::Content);
        }
        Ok(Version {
            format: FORMAT,
            sha256: digest(&content),
            content,
        })
    }
}

impl std::fmt::Debug for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Version")
            .field("format", &self.format)
            .field("sha256", &self.sha256)
            .finish_non_exhaustive()
    }
}

impl Version {
    /// Canonical bytes, separate from the serialized preview report.
    #[must_use]
    pub fn content(&self) -> &str {
        &self.content
    }

    /// Encoding revision to persist with the bytes.
    #[must_use]
    pub fn format(&self) -> u8 {
        self.format
    }

    /// Lowercase SHA-256 of the canonical bytes.
    #[must_use]
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    /// Verify stored content before lookup or recovery.
    ///
    /// # Errors
    /// Refuses unknown formats, altered bytes and noncanonical sections.
    pub fn restore(format: u8, sha256: &str, content: &str) -> Result<AuthorTable, Refusal> {
        if format != FORMAT {
            return Err(Refusal::Format);
        }
        if content.len() > MAX_BYTES {
            return Err(Refusal::Limit);
        }
        if digest(content) != sha256 {
            return Err(Refusal::Digest);
        }
        decode(content)
    }
}

fn digest(content: &str) -> String {
    format!("{:x}", Sha256::digest(content.as_bytes()))
}

fn decode(content: &str) -> Result<AuthorTable, Refusal> {
    let (table, report) = AuthorTable::parse(content).map_err(|_| Refusal::Content)?;
    if !report.out_of_order.is_empty() {
        return Err(Refusal::Order);
    }
    // Exact reconstruction also excludes headers, comments, duplicate keys,
    // alternate separators and punctuation stripped by the printed-row reader.
    let mut remaining = content;
    for row in table.rows(0) {
        if row.text.chars().any(char::is_control) {
            return Err(Refusal::Content);
        }
        remaining = remaining
            .strip_prefix(&row.number)
            .and_then(|s| s.strip_prefix('\t'))
            .and_then(|s| s.strip_prefix(&row.text))
            .and_then(|s| s.strip_prefix('\n'))
            .ok_or(Refusal::Content)?;
    }
    if !remaining.is_empty() {
        return Err(Refusal::Content);
    }
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call_number::preview::{Mapping, check};
    use elzevir_domain::call_number::MainEntry;

    fn csv() -> Mapping {
        serde_json::from_str(r#"{"encoding":"utf8","delimiter":"comma"}"#).unwrap()
    }

    #[test]
    fn independent_formats_restore_the_same_lookup_and_do_not_mutate_the_baseline() {
        let map = serde_json::from_str(r#"{"encoding":"utf8","section":""}"#).unwrap();
        let baseline = AuthorTable::parse("Ab 001\nZ 9").unwrap().0;
        let report = check(b"Ab 007 Cab\nAz 029", &map, Some(&baseline)).unwrap();
        assert_eq!((report.added, report.removed, report.changed), (2, 1, 1));
        let version = report.candidate().unwrap();
        let other_report = check(b"Cab,007\nAz,029\nAb,007", &csv(), None).unwrap();
        let other = other_report.candidate().unwrap();
        assert_eq!(version.sha256(), other.sha256());
        assert_eq!(version.content(), "007\tAb\n029\tAz\n007\tCab\n");
        let table =
            Version::restore(version.format(), version.sha256(), version.content()).unwrap();
        let lookup = |table: &AuthorTable| {
            table
                .lookup(MainEntry::Filing("Ad"), "", "")
                .unwrap()
                .number
        };
        assert_eq!(lookup(&table), "007");
        assert_eq!(lookup(&baseline), "001");
        assert_eq!(
            Version::restore(1, version.sha256(), "008\tAb\n"),
            Err(Refusal::Digest)
        );
        assert_eq!(
            Version::restore(2, version.sha256(), version.content()),
            Err(Refusal::Format)
        );
    }

    #[test]
    fn preview_diagnostics_remain_available_for_ineligible_sections() {
        for (input, reason) in [
            ("", Refusal::Empty),
            ("A,1\nB,X", Refusal::Invalid),
            ("Ab,1\nÁb,2", Refusal::Conflict),
            ("Ab,21\nAc,11", Refusal::Order),
            ("Ab-,12", Refusal::Content),
        ] {
            let report = check(input.as_bytes(), &csv(), None).unwrap();
            assert_eq!(report.candidate().err(), Some(reason), "{input}");
        }
    }

    #[test]
    fn matching_digest_alone_cannot_admit_noncanonical_bytes() {
        for content in [
            "007\tAb",
            "007\tAb\r\n",
            "007\tAb\n007\tAb\n",
            "9\tZ\n1\tA\n",
            "1\tA\n@table other\n2\tB\n",
        ] {
            assert_eq!(
                Version::restore(1, &digest(content), content),
                Err(Refusal::Content)
            );
        }
    }
}
