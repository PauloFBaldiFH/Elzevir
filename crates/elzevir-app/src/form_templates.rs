// SPDX-License-Identifier: GPL-3.0-or-later
//! The record templates of the library (docs/specs/catalog/record-templates.md, items 13 to
//! 15): how they are kept, ordered, turned on and off, and what one would find.

use elzevir_domain::form_template::{FormTemplate, TemplateProblem};
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;

/// The most templates a library keeps.
pub const MAX_TEMPLATES: usize = 100;

/// The id of a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FormTemplateId(pub i64);

/// A template as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptTemplate {
    /// Its id.
    pub id: FormTemplateId,
    /// What the library wrote.
    pub template: FormTemplate,
    /// Whether it is on.
    pub on: bool,
    /// The version, for a change.
    pub row_version: i64,
}

/// What a template would find in the catalog (item 14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TemplateEffect {
    /// Records of the kinds it is for.
    pub records: u64,
    /// Of those, the ones with a value in a field it does not show.
    pub with_hidden: u64,
    /// Of those, the ones that miss a field it requires.
    pub missing: u64,
}

/// A change to the templates. Each carries the template's name, which its History tells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FormTemplateCommand {
    /// Adds a template at the end of the list, off.
    Add(FormTemplate),
    /// Writes a template over the version the person read.
    Save {
        /// Which one.
        id: FormTemplateId,
        /// What it says from now on.
        template: FormTemplate,
        /// The version the person read.
        row_version: i64,
    },
    /// Trades places with the template above, or below.
    Move {
        /// Which one.
        id: FormTemplateId,
        /// Its name.
        name: String,
        /// Whether it goes up.
        up: bool,
    },
    /// Turns a template on or off.
    Switch {
        /// Which one.
        id: FormTemplateId,
        /// Its name.
        name: String,
        /// Whether it is on from now on.
        on: bool,
        /// The version the person read.
        row_version: i64,
    },
    /// Deletes a template; no record changes.
    Delete {
        /// Which one.
        id: FormTemplateId,
        /// Its name.
        name: String,
        /// The version the person read.
        row_version: i64,
    },
}

impl FormTemplateCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "form_template.add",
            Self::Save { .. } => "form_template.save",
            Self::Move { up: true, .. } => "form_template.move_up",
            Self::Move { up: false, .. } => "form_template.move_down",
            Self::Switch { on: true, .. } => "form_template.turn_on",
            Self::Switch { on: false, .. } => "form_template.turn_off",
            Self::Delete { .. } => "form_template.delete",
        }
    }

    /// The name of the template it changes.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Add(template) | Self::Save { template, .. } => &template.name,
            Self::Move { name, .. } | Self::Switch { name, .. } | Self::Delete { name, .. } => name,
        }
    }
}

/// Why a change to the templates was refused. Nothing was written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormTemplateRefusal {
    /// Someone changed or deleted the template since it was read.
    #[error("the template changed meanwhile")]
    Stale,
    /// Another template has the name.
    #[error("another template is called {0}")]
    NameTaken(String),
    /// The library has as many templates as it may.
    #[error("a library keeps at most {MAX_TEMPLATES} templates")]
    Full,
    /// The template cannot be kept as written.
    #[error(transparent)]
    Written(#[from] TemplateProblem),
}

/// The templates could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormTemplateError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] FormTemplateRefusal),
    /// The person may not change them.
    #[error("the catalog policy permission is needed")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("the record templates are unavailable: {0}")]
    Unavailable(String),
}

/// Port: the templates, read and changed. The store implements it.
pub trait FormTemplates: Send + Sync {
    /// Every template, in the library's order.
    ///
    /// # Errors
    ///
    /// [`FormTemplateError::Unavailable`] when storage fails.
    fn form_templates(&self) -> Result<Vec<KeptTemplate>, FormTemplateError>;

    /// What `template` would find in the catalog now; nothing is written.
    ///
    /// # Errors
    ///
    /// [`FormTemplateError::Unavailable`] when storage fails.
    fn template_effect(&self, template: &FormTemplate)
    -> Result<TemplateEffect, FormTemplateError>;

    /// Applies `command` as `actor` and says which template it changed.
    ///
    /// # Errors
    ///
    /// [`FormTemplateError`] when it is refused or storage fails; nothing was written.
    fn change_form_templates(
        &self,
        actor: StaffId,
        command: FormTemplateCommand,
    ) -> Result<FormTemplateId, FormTemplateError>;
}
