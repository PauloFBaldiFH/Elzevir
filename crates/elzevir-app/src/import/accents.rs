// SPDX-License-Identifier: GPL-3.0-or-later
//! The character set of an ISO 2709 file: the operator's choice, what was found out, and the
//! words that say it was found out wrong (docs/specs/catalog/import.md, items 2b to 2d).

use elzevir_marc::{
    DetectedEncoding, Field, Limits, NoteBlock, Record, RecordRef, SourceCharset, unusual_word,
};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization as _;

use super::{RecordFailure, decode_evidence, marc21_declaration, unimarc};
use crate::catalog::OriginalRecord;

/// The character set chosen for a file. Without a choice, each record says its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileCharset {
    /// UTF-8.
    Utf8,
    /// MARC-8.
    Marc8,
    /// Latin-1, as Windows writes it.
    Latin1,
}

impl FileCharset {
    const fn source(self) -> SourceCharset {
        match self {
            Self::Utf8 => SourceCharset::Utf8,
            Self::Marc8 => SourceCharset::Marc8,
            Self::Latin1 => SourceCharset::Latin1,
        }
    }
}

/// How the records of a file were read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccentReport {
    /// Records read as UTF-8, plain ASCII among them.
    pub utf8: u64,
    /// Records converted from MARC-8.
    pub marc8: u64,
    /// Records converted from Latin-1.
    pub latin1: u64,
    /// Records read as MARC-8 with a letter and accents that no Portuguese word has: the file
    /// may be in Latin-1.
    pub unusual: u64,
    /// The first of those words, and the one-based record it is in.
    pub sample: Option<(u64, String)>,
}

/// A record in UTF-8, and the evidence of what it was.
pub(super) struct Converted {
    pub(super) bytes: Vec<u8>,
    pub(super) original: OriginalRecord,
}

impl AccentReport {
    /// Counts how the record at `position` is read, and converts it when the operator chose
    /// the character set. `None` when the record goes on as it came.
    pub(super) fn read(
        &mut self,
        bytes: &[u8],
        chosen: Option<FileCharset>,
        limits: Limits,
        position: u64,
    ) -> Result<Option<Converted>, RecordFailure> {
        let parsed = RecordRef::parse(bytes, &limits).map_err(RecordFailure::Unreadable)?;
        let mut record = Record::from_ref(&parsed);
        let Some(chosen) = chosen else {
            // What cannot be decoded is refused by the preparation, with its reason.
            if let Ok((_, decoded, family)) = decode_evidence(&mut record)
                && family == "MARC21"
            {
                self.count(&decoded, &record, position);
            }
            return Ok(None);
        };
        let family = if unimarc::recognizes(&record) {
            "UNIMARC"
        } else {
            "MARC21"
        };
        let declared = record.leader;
        let detected = record
            .to_utf8_from(chosen.source())
            .ok_or(RecordFailure::NotInCharset)?;
        if family == "UNIMARC" {
            record.leader = declared;
            unimarc::declare_utf8(&mut record);
        }
        self.count(&format!("{detected:?}"), &record, position);
        if detected == DetectedEncoding::Utf8 {
            return Ok(None);
        }
        record.split_long_notes(if family == "UNIMARC" {
            NoteBlock::Unimarc
        } else {
            NoteBlock::Marc21
        });
        let mut converted = Vec::with_capacity(bytes.len());
        record
            .write_iso2709(&mut converted)
            .map_err(RecordFailure::Source)?;
        Ok(Some(Converted {
            bytes: converted,
            original: OriginalRecord {
                serialization: "ISO 2709".into(),
                bytes: bytes.to_vec(),
                declared: marc21_declaration(declared[9]).into(),
                decoded: format!("{detected:?}"),
                family: family.into(),
            },
        }))
    }

    fn count(&mut self, decoded: &str, record: &Record, position: u64) {
        match decoded {
            "Marc8" => self.marc8 += 1,
            "Latin1" => self.latin1 += 1,
            _ => self.utf8 += 1,
        }
        if decoded != "Marc8" {
            return;
        }
        if let Some(word) = first_unusual(record) {
            self.unusual += 1;
            self.sample.get_or_insert((position, word));
        }
    }
}

fn first_unusual(record: &Record) -> Option<String> {
    record.fields.iter().find_map(|field| match field {
        Field::Control { .. } => None,
        Field::Data { subfields, .. } => subfields.iter().find_map(|subfield| {
            let text = std::str::from_utf8(&subfield.value).ok()?;
            unusual_word(text).map(|word| word.nfc().collect())
        }),
    })
}
