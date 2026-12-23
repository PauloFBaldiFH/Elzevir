// SPDX-License-Identifier: GPL-3.0-or-later
//! A minimal record written at the desk for a book nobody has cataloged
//! (docs/specs/circulation/desk-record.md).
//!
//! Koha: `cataloguing/addbiblio.pl` and `cataloguing/additem.pl` in a framework with
//! `is_fast_add`.

use std::collections::BTreeSet;

use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId, WorkId};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::catalog::{NativeItem, NewRecord, RecordItems};
use crate::editing::FieldError;
use crate::items::ItemFields;
use crate::listing::{MAX_CODE_CHARS, scanned_isbn};
use crate::order_record::ShortRecord;
use elzevir_domain::quality::QualityRule;
use elzevir_domain::statement::Description;

/// Minimal records on one page of the cataloger's list (item 14).
pub const DESK_RECORDS_PER_PAGE: usize = 50;

/// What the desk typed (item 1), with the branch and the day of the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskRecord {
    /// The title.
    pub title: String,
    /// The author, as written; empty when not at hand.
    #[serde(default)]
    pub author: String,
    /// The ISBN; empty when not at hand.
    #[serde(default)]
    pub isbn: String,
    /// The barcode of the label on the book.
    pub barcode: String,
    /// The circulation policy.
    pub policy: PolicyId,
    /// The branch of the desk, the Item's home and holding branch.
    pub branch: BranchId,
    /// Today, in the library's time zone: the Item's accession date.
    pub on: Date,
    /// The findings the person read and went past (item 7).
    #[serde(default)]
    pub confirmed: BTreeSet<DeskDoubtKind>,
}

/// A finding that stops the creation until the person confirms it (item 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeskDoubtKind {
    /// The barcode is the ISBN on the back cover.
    IsbnAsBarcode,
    /// An Item has the barcode written another way.
    AlikeBarcode,
    /// A stored record has the ISBN.
    SameIsbn,
}

/// The stored record a refusal names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRecord {
    /// The Instance.
    pub instance: InstanceId,
    /// Its Work.
    pub work: WorkId,
    /// The Instance's title.
    pub title: String,
}

/// What was found, for the person to decide (item 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeskDoubt {
    /// The barcode is the ISBN on the back cover, as 13 digits.
    IsbnAsBarcode(String),
    /// An Item has the barcode written another way.
    AlikeBarcode {
        /// How that Item has it.
        barcode: String,
        /// Its record.
        record: StoredRecord,
    },
    /// A stored record has the ISBN.
    SameIsbn(StoredRecord),
}

impl DeskDoubt {
    /// What the person confirms.
    #[must_use]
    pub const fn kind(&self) -> DeskDoubtKind {
        match self {
            Self::IsbnAsBarcode(_) => DeskDoubtKind::IsbnAsBarcode,
            Self::AlikeBarcode { .. } => DeskDoubtKind::AlikeBarcode,
            Self::SameIsbn(_) => DeskDoubtKind::SameIsbn,
        }
    }
}

impl DeskDoubtKind {
    /// Every kind.
    pub const ALL: [Self; 3] = [Self::IsbnAsBarcode, Self::AlikeBarcode, Self::SameIsbn];

    /// Stable name, as the form sends it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IsbnAsBarcode => "isbn_as_barcode",
            Self::AlikeBarcode => "alike_barcode",
            Self::SameIsbn => "same_isbn",
        }
    }

    /// Reads the name the form sent.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

/// Why no minimal record was created or reviewed. Nothing was written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeskRecordRefusal {
    /// Fields that cannot be stored as typed (item 5).
    #[error("{} fields of the minimal record are wrong", .0.len())]
    Fields(Vec<FieldError>),
    /// An Item has this barcode (item 6).
    #[error("the barcode is on Instance {}", .0.instance.0)]
    BarcodeTaken(StoredRecord),
    /// Everything found, of which the person has not confirmed something yet (item 7).
    #[error("{} findings wait for a confirmation", .0.len())]
    Doubts(Vec<DeskDoubt>),
    /// The same form was sent before, and this is what it created (item 8).
    #[error("the minimal record is already Instance {}", .instance.0)]
    Repeated {
        /// The Instance created the first time.
        instance: InstanceId,
        /// Its Item.
        item: ItemId,
    },
    /// The record does not wait for a review (item 16).
    #[error("Instance {} does not wait for a review", .0.0)]
    NotWaiting(InstanceId),
}

/// A cataloger's answer about a minimal record (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskRecordReview {
    /// The record.
    pub instance: InstanceId,
    /// Whether the public sees it from now on.
    pub show: bool,
}

/// One minimal record that waits for the cataloger (item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingDeskRecord {
    /// The record.
    pub record: StoredRecord,
    /// The barcodes of its Items, in order.
    pub barcodes: Vec<String>,
    /// The day it was created.
    pub since: Date,
    /// The login of who created it; none when the account is gone.
    pub created_by: Option<String>,
    /// What it misses of what the library expects, in a stable order.
    pub missing: Vec<QualityRule>,
}

/// One page of the list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WaitingDeskRecords {
    /// The page's records, the one that waits longest first.
    pub records: Vec<WaitingDeskRecord>,
    /// The records of every page.
    pub total: u64,
    /// The page shown, from 1: the last one when the page asked for is past the end.
    pub page: usize,
}

/// What two barcodes that a worn label may confuse have in common: letters and digits
/// only, in capitals, without the zeros at the start (item 7).
#[must_use]
pub fn alike_key(barcode: &str) -> String {
    let kept: String = barcode
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect();
    kept.trim_start_matches('0').to_owned()
}

const fn wrong(field: &'static str, message_key: &'static str) -> FieldError {
    FieldError { field, message_key }
}

impl DeskRecord {
    /// The barcode as it is stored.
    #[must_use]
    pub fn code(&self) -> &str {
        self.barcode.trim()
    }

    /// The ISBN of the back cover, when it was read as the barcode (item 7).
    #[must_use]
    pub fn isbn_as_barcode(&self) -> Option<String> {
        scanned_isbn(self.code())
    }

    /// The record to store (items 2 and 3): hidden from the public, with its one Item.
    ///
    /// # Errors
    ///
    /// Every field that cannot be stored as typed.
    pub fn record(&self) -> Result<NewRecord, Vec<FieldError>> {
        let code = self.code();
        let mut errors = Vec::new();
        if code.is_empty() {
            errors.push(wrong("barcode", "desk-record-error-barcode-empty"));
        } else if code.chars().count() > MAX_CODE_CHARS || code.chars().any(char::is_whitespace) {
            errors.push(wrong("barcode", "desk-record-error-barcode"));
        }
        let short = ShortRecord {
            title: self.title.clone(),
            author: self.author.clone(),
            isbn: self.isbn.clone(),
            ..ShortRecord::default()
        };
        let mut record = match short.record() {
            Ok(record) if errors.is_empty() => record,
            Ok(_) => return Err(errors),
            Err(found) => {
                errors.extend(found);
                return Err(errors);
            }
        };
        record.instance.opac_hidden = true;
        record.items = RecordItems::Native {
            native: vec![NativeItem {
                acquired_on: Some(self.on.to_string()),
                fields: ItemFields {
                    barcode: Some(code.to_owned()),
                    inventory_number: None,
                    home_branch: self.branch,
                    holding_branch: self.branch,
                    policy: self.policy,
                    call_number: None,
                    location: None,
                    collection: None,
                    copy_number: None,
                    price: None,
                },
                description: Description::default(),
            }],
        };
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed() -> DeskRecord {
        DeskRecord {
            title: " Romance Fictício das Marés ".to_owned(),
            author: "Silva, Ana Fictícia".to_owned(),
            isbn: "978-85-359-0277-8".to_owned(),
            barcode: " 0042 ".to_owned(),
            policy: PolicyId(1),
            branch: BranchId(2),
            on: jiff::civil::date(2026, 12, 22),
            confirmed: BTreeSet::new(),
        }
    }

    #[test]
    fn a_minimal_record_is_hidden_and_has_one_item() {
        let record = typed().record().unwrap();
        assert_eq!(record.work_title, "Romance Fictício das Marés");
        assert!(record.instance.opac_hidden);
        assert_eq!(record.instance.identifiers.len(), 1);
        assert_eq!(record.contributions.len(), 1);
        let RecordItems::Native { native } = &record.items else {
            panic!("a native Item: {:?}", record.items)
        };
        let [item] = native.as_slice() else {
            panic!("one Item: {native:?}")
        };
        assert_eq!(item.fields.barcode.as_deref(), Some("0042"));
        assert_eq!(item.fields.home_branch, BranchId(2));
        assert_eq!(item.fields.holding_branch, BranchId(2));
        assert_eq!(item.acquired_on.as_deref(), Some("2026-12-22"));
    }

    #[test]
    fn every_wrong_field_is_named_at_once() {
        let wrong = DeskRecord {
            title: "  ".to_owned(),
            isbn: "978-85-359-0277-0".to_owned(),
            barcode: String::new(),
            ..typed()
        };
        let fields: BTreeSet<_> = wrong
            .record()
            .unwrap_err()
            .into_iter()
            .map(|error| error.field)
            .collect();
        assert_eq!(fields, BTreeSet::from(["barcode", "identifiers", "title"]));
        for barcode in ["12 34".to_owned(), "9".repeat(MAX_CODE_CHARS + 1)] {
            let errors = DeskRecord { barcode, ..typed() }.record().unwrap_err();
            assert_eq!(
                errors,
                [wrong_barcode()],
                "a code no reader would type again"
            );
        }
    }

    const fn wrong_barcode() -> FieldError {
        wrong("barcode", "desk-record-error-barcode")
    }

    #[test]
    fn barcodes_a_worn_label_confuses_are_alike() {
        for other in ["ab-0042", "AB0042", "00ab0042", "Ab.0042"] {
            assert_eq!(alike_key("AB0042"), alike_key(other), "{other}");
        }
        assert_ne!(alike_key("AB0042"), alike_key("AB042"));
        assert_eq!(alike_key("0042"), alike_key("42"));
        assert_eq!(alike_key("--"), "");
    }

    #[test]
    fn the_code_of_the_back_cover_is_told_from_a_label() {
        let read = |barcode: &str| {
            DeskRecord {
                barcode: barcode.to_owned(),
                ..typed()
            }
            .isbn_as_barcode()
        };
        assert_eq!(read("9788535902778").as_deref(), Some("9788535902778"));
        assert_eq!(read("0042"), None);
    }

    #[test]
    fn a_finding_is_read_back_by_its_name() {
        for kind in DeskDoubtKind::ALL {
            assert_eq!(DeskDoubtKind::from_name(kind.as_str()), Some(kind));
        }
        assert_eq!(DeskDoubtKind::from_name("outro"), None);
    }
}
