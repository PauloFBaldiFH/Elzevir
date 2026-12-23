// SPDX-License-Identifier: GPL-3.0-or-later
//! The values a new record starts with, one set for each content type
//! (docs/specs/catalog/record-creation.md, items 37 to 46).

use elzevir_data::vocabulary;
use elzevir_domain::statement::{Statement, Value};
use serde::{Deserialize, Serialize};

use crate::catalog::{InstanceChange, NewRecord, WorkChange};
use crate::creating::new_record;
use crate::editing::FieldError;
use crate::staff::StaffId;

/// The content type a new family starts with (item 14).
pub const TEXT: &str = "txt";

/// The vocabulary of the content types.
const CONTENT_TYPES: &str = "contentTypes";

/// The property that says the content type of a Work.
const CONTENT: &str = "content";

/// The statements that name one record (item 39).
const OF_ONE_RECORD: [&str; 4] = ["title", "identifiedBy", "adminMetadata", "relation"];

/// The classes of a record described in place, such as the series of a linking entry.
const RECORDS: [&str; 4] = ["Hub", "Work", "Instance", "Item"];

/// The set of one content type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordDefaults {
    /// The content type: a code of the official list, such as `txt`.
    pub content: String,
    /// The values, as a record without a title.
    pub record: NewRecord,
    /// The version, for a change.
    pub row_version: i64,
}

/// The one content type `record` names; `None` when it names none, or several.
#[must_use]
pub fn content_of(record: &NewRecord) -> Option<&str> {
    let mut found = None;
    for statement in &record.work_description.statements {
        let Some(code) = content_code(statement) else {
            continue;
        };
        if found.is_some_and(|other| other != code) {
            return None;
        }
        found = Some(code);
    }
    found
}

fn content_code(statement: &Statement) -> Option<&str> {
    match &statement.value {
        Value::Concept { scheme, code }
            if statement.property == CONTENT && scheme == CONTENT_TYPES =>
        {
            Some(code)
        }
        _ => None,
    }
}

/// The set the form's changes describe, with the content type it is for: everything but
/// what names one record (items 38 and 39).
///
/// # Errors
///
/// Every field that cannot be stored as written, and a form that does not name one
/// content type.
pub fn from_form(
    mut work: Vec<WorkChange>,
    mut instance: Vec<InstanceChange>,
) -> Result<(String, NewRecord), Vec<FieldError>> {
    work.retain_mut(|change| match change {
        WorkChange::Title(_) | WorkChange::Relations(_) => false,
        WorkChange::Statements {
            property,
            statements,
        } => of_a_kind(property, statements),
        _ => true,
    });
    instance.retain_mut(|change| match change {
        InstanceChange::Title(_) | InstanceChange::Identifiers(_) | InstanceChange::Hosts(_) => {
            false
        }
        InstanceChange::Statements {
            property,
            statements,
        } => of_a_kind(property, statements),
        _ => true,
    });
    // A record needs a title to be checked as one, and the set has none.
    work.push(WorkChange::Title(CONTENT.to_owned()));
    let mut record = new_record(work, instance)?;
    record.work_title.clear();
    record.instance.title.clear();
    let content = content_of(&record)
        .filter(|code| {
            vocabulary::scheme(CONTENT_TYPES).is_some_and(|list| list.concept(code).is_some())
        })
        .map(str::to_owned);
    match content {
        Some(content) => Ok((content, record)),
        None => Err(vec![FieldError {
            field: CONTENT,
            message_key: "defaults-error-content",
        }]),
    }
}

/// Whether the statements of `property` may repeat from record to record: none of them
/// names a record, stored or described in place. Drops the ones that do.
fn of_a_kind(property: &str, statements: &mut Vec<Statement>) -> bool {
    statements.retain(|statement| match &statement.value {
        Value::Entity(_) => false,
        Value::Resource(resource) => !RECORDS.contains(&resource.class.as_str()),
        _ => true,
    });
    !OF_ONE_RECORD.contains(&property) && !statements.is_empty()
}

/// A change to the sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordDefaultsCommand {
    /// Keeps the set of one content type.
    Save {
        /// The content type.
        content: String,
        /// The values.
        record: Box<NewRecord>,
        /// The version of the set it replaces, when the person was told of one (item 40).
        replaces: Option<i64>,
    },
    /// Removes the set of one content type.
    Remove {
        /// The content type.
        content: String,
        /// The version the person read.
        row_version: i64,
    },
}

impl RecordDefaultsCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Save { .. } => "record_defaults.save",
            Self::Remove { .. } => "record_defaults.remove",
        }
    }
}

/// Why a change to the sets was refused. Nothing was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RecordDefaultsRefusal {
    /// The content type has a set the person was not told of.
    #[error("the content type already has default values")]
    Kept {
        /// Its version.
        row_version: i64,
    },
    /// Someone changed or removed the set since it was read.
    #[error("the default values changed meanwhile")]
    Stale,
}

/// The sets could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecordDefaultsError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] RecordDefaultsRefusal),
    /// The person may not change them.
    #[error("the catalog policy permission is needed")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("the default values are unavailable: {0}")]
    Unavailable(String),
}

/// Reads and changes the sets.
pub trait RecordDefaultsStore: Send + Sync {
    /// Every set, by content type, each linked heading as its authority has it now
    /// (item 44).
    ///
    /// # Errors
    ///
    /// [`RecordDefaultsError::Unavailable`] when storage fails.
    fn record_defaults(&self) -> Result<Vec<RecordDefaults>, RecordDefaultsError>;

    /// Applies `command` as `actor`.
    ///
    /// # Errors
    ///
    /// [`RecordDefaultsError`] when it is refused or storage fails; nothing was written.
    fn change_record_defaults(
        &self,
        actor: StaffId,
        command: RecordDefaultsCommand,
    ) -> Result<(), RecordDefaultsError>;
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::IdentifierKind;

    use super::*;
    use crate::catalog::NewIdentifier;
    use crate::description::concept;

    fn content(codes: &[&str]) -> WorkChange {
        WorkChange::Statements {
            property: "content".to_owned(),
            statements: codes
                .iter()
                .map(|code| concept("content", "contentTypes", code))
                .collect(),
        }
    }

    #[test]
    fn what_names_one_record_is_not_kept() {
        let (code, record) = from_form(
            vec![
                WorkChange::Title("O farol de vidro".to_owned()),
                content(&["txt"]),
                WorkChange::Languages(vec!["por".to_owned()]),
            ],
            vec![
                InstanceChange::Title("O farol de vidro".to_owned()),
                InstanceChange::Place(Some("Recife".to_owned())),
                InstanceChange::Identifiers(vec![NewIdentifier {
                    kind: IdentifierKind::Isbn,
                    value: "9788535914849".to_owned(),
                    qualifier: None,
                }]),
            ],
        )
        .unwrap();
        assert_eq!(code, "txt");
        assert_eq!(record.languages, ["por"]);
        assert_eq!(record.instance.place.as_deref(), Some("Recife"));
        assert_eq!(record.work_title, "");
        assert_eq!(record.instance.title, "");
        assert!(record.instance.identifiers.is_empty());
    }

    #[test]
    fn a_set_is_of_one_content_type() {
        for codes in [&[][..], &["txt", "prm"], &["none-such"]] {
            let refused = from_form(vec![content(codes)], Vec::new()).unwrap_err();
            assert!(!refused.is_empty(), "{codes:?}");
            assert_eq!(refused.first().unwrap().field, "content", "{codes:?}");
        }
        // The same one twice is one.
        let (code, _) = from_form(vec![content(&["prm", "prm"])], Vec::new()).unwrap();
        assert_eq!(code, "prm");
    }
}
