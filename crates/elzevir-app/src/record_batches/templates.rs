// SPDX-License-Identifier: GPL-3.0-or-later
//! Changes of many records kept under a name (docs/specs/catalog/record-batches.md, items 42
//! to 46). Koha: `C4::MarcModificationTemplates`, on the properties of the ontology.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{ChangeRefusal, RecordChange};

/// Longest name of a template, in characters (item 42).
pub const MAX_TEMPLATE_NAME: usize = 100;

/// A template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TemplateId(pub i64);

/// A template as the screens show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeTemplate {
    /// The template.
    pub id: TemplateId,
    /// Its name.
    pub name: String,
    /// What it does.
    pub change: RecordChange,
    /// The login of who saved it last; empty when the account is gone.
    pub author: String,
    /// When it was saved last.
    pub saved: Timestamp,
    /// Its version, which a write names.
    pub row_version: i64,
}

/// A template as it was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenTemplate {
    /// The template.
    pub id: TemplateId,
    /// Its version when it was read.
    pub row_version: i64,
}

/// A write of a template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateEdit {
    /// A new one.
    Create {
        /// Its name.
        name: String,
        /// What it does.
        change: RecordChange,
        /// When.
        at: Timestamp,
    },
    /// Another change under the name it has.
    Replace {
        /// The template.
        template: SeenTemplate,
        /// What it does from now on.
        change: RecordChange,
        /// When.
        at: Timestamp,
    },
    /// Another name; what it does stays.
    Rename {
        /// The template.
        template: SeenTemplate,
        /// Its new name.
        name: String,
    },
    /// The template gone.
    Delete {
        /// The template.
        template: SeenTemplate,
    },
}

impl TemplateEdit {
    /// The template written; none for a new one.
    #[must_use]
    pub const fn template(&self) -> Option<SeenTemplate> {
        match self {
            Self::Create { .. } => None,
            Self::Replace { template, .. }
            | Self::Rename { template, .. }
            | Self::Delete { template } => Some(*template),
        }
    }

    /// The write with its name trimmed and its change checked.
    ///
    /// # Errors
    ///
    /// [`TemplateRefusal::BadName`] and [`TemplateRefusal::Change`].
    pub fn checked(self) -> Result<Self, TemplateRefusal> {
        Ok(match self {
            Self::Create { name, change, at } => Self::Create {
                name: named(&name)?,
                change: change.checked()?,
                at,
            },
            Self::Replace {
                template,
                change,
                at,
            } => Self::Replace {
                template,
                change: change.checked()?,
                at,
            },
            Self::Rename { template, name } => Self::Rename {
                template,
                name: named(&name)?,
            },
            delete @ Self::Delete { .. } => delete,
        })
    }
}

fn named(name: &str) -> Result<String, TemplateRefusal> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_TEMPLATE_NAME
        || name.chars().any(char::is_control)
    {
        return Err(TemplateRefusal::BadName);
    }
    Ok(name.to_owned())
}

/// Why a write of a template was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateRefusal {
    /// The name is empty or too long.
    #[error("a name has between 1 and {MAX_TEMPLATE_NAME} characters")]
    BadName,
    /// Another template has this name, case aside.
    #[error("template {} has this name", .0.0)]
    NameTaken(TemplateId),
    /// The change cannot be made in any record.
    #[error(transparent)]
    Change(#[from] ChangeRefusal),
    /// No template has this number.
    #[error("there is no template {}", .0.0)]
    Unknown(TemplateId),
    /// Someone wrote it since it was read.
    #[error("template {} changed since it was read", .0.0)]
    Moved(TemplateId),
}
