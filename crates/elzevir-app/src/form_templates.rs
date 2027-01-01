// SPDX-License-Identifier: GPL-3.0-or-later
//! The record templates of the library (docs/specs/catalog/record-templates.md, items 13 to
//! 15): how they are kept, ordered, turned on and off, and what one would find.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::form_template::{FormTemplate, RecordKinds, TemplateProblem, ValueSource};
use elzevir_domain::value_list::{ListProblem, ValueList, ValueListId};
use serde::{Deserialize, Serialize};

use crate::staff::{Permission, StaffId};

/// The most templates a library keeps.
pub const MAX_TEMPLATES: usize = 100;
/// The most lists of values a library keeps.
pub const MAX_LISTS: usize = 100;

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

impl KeptTemplate {
    /// Whether one of its fields takes its values from `list`.
    #[must_use]
    pub fn uses_list(&self, list: ValueListId) -> bool {
        self.template
            .fields()
            .any(|field| field.source == Some(ValueSource::List(list)))
    }
}

/// A list of values as it is kept (item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptList {
    /// Its id.
    pub id: ValueListId,
    /// What the library wrote.
    pub list: ValueList,
    /// The version, for a change.
    pub row_version: i64,
}

/// What somebody chose for the form of a record, in place of what its kind says
/// (item 1c).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FormChoice {
    /// Every field.
    Complete,
    /// This template.
    Template(FormTemplateId),
}

/// What the form of a record is drawn by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormLens<'a> {
    /// Every field: chosen, or no template is for the record.
    Complete,
    /// This template.
    Template(&'a KeptTemplate),
    /// Every field, because these are for the record equally.
    Tied(Vec<&'a KeptTemplate>),
}

/// The template of `templates` for a record of `kinds`, by its kinds alone (item 1a).
#[must_use]
pub fn lens_by_kind<'a>(templates: &'a [KeptTemplate], kinds: &RecordKinds) -> FormLens<'a> {
    let fits: Vec<_> = templates
        .iter()
        .filter(|kept| kept.on)
        .map(|kept| (kept.template.fits(kinds), kept))
        .filter(|(fit, _)| *fit > 0)
        .collect();
    let most = fits.iter().map(|(fit, _)| *fit).max();
    let best: Vec<_> = fits
        .into_iter()
        .filter(|(fit, _)| Some(*fit) == most)
        .map(|(_, kept)| kept)
        .collect();
    match best[..] {
        [] => FormLens::Complete,
        [one] => FormLens::Template(one),
        _ => FormLens::Tied(best),
    }
}

/// What `choice` draws a record of `kinds` by: a template that is off or gone leaves the
/// record to its kind (item 1c).
#[must_use]
pub fn lens<'a>(
    templates: &'a [KeptTemplate],
    choice: Option<FormChoice>,
    kinds: &RecordKinds,
) -> FormLens<'a> {
    let chosen = match choice {
        Some(FormChoice::Complete) => return FormLens::Complete,
        Some(FormChoice::Template(id)) => templates.iter().find(|kept| kept.on && kept.id == id),
        None => None,
    };
    chosen.map_or_else(|| lens_by_kind(templates, kinds), FormLens::Template)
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
    /// Adds a list of values.
    AddList(ValueList),
    /// Writes a list over the version the person read. No record changes.
    SaveList {
        /// Which one.
        id: ValueListId,
        /// What it says from now on.
        list: ValueList,
        /// The version the person read.
        row_version: i64,
    },
    /// Deletes a list that no template uses; no record changes.
    DeleteList {
        /// Which one.
        id: ValueListId,
        /// Its name.
        name: String,
        /// The version the person read.
        row_version: i64,
    },
    /// Remembers what the form of a record is drawn by, or forgets it. The record does not
    /// change (item 1c).
    Choose {
        /// Of which record.
        instance: InstanceId,
        /// What was chosen; none to go by the kind of record.
        choice: Option<FormChoice>,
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
            Self::AddList(_) => "form_template.add_list",
            Self::SaveList { .. } => "form_template.save_list",
            Self::DeleteList { .. } => "form_template.delete_list",
            Self::Choose { .. } => "form_template.choose",
        }
    }

    /// The name of the template or the list it changes; none for the choice of a record's
    /// form.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Add(template) | Self::Save { template, .. } => Some(&template.name),
            Self::AddList(list) | Self::SaveList { list, .. } => Some(&list.name),
            Self::Move { name, .. }
            | Self::Switch { name, .. }
            | Self::Delete { name, .. }
            | Self::DeleteList { name, .. } => Some(name),
            Self::Choose { .. } => None,
        }
    }

    /// The permission it needs: whoever catalogs chooses the form of a record.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Choose { .. } => Permission::Cataloguing,
            _ => Permission::CatalogPolicy,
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
    /// The record is not in the catalog any more.
    #[error("the record is gone")]
    NoRecord,
    /// The library has as many templates as it may.
    #[error("a library keeps at most {MAX_TEMPLATES} templates")]
    Full,
    /// Someone changed or deleted the list since it was read, or since the template's page
    /// offered it.
    #[error("the list changed meanwhile")]
    StaleList,
    /// Another list has the name.
    #[error("another list is called {0}")]
    ListNameTaken(String),
    /// The library has as many lists as it may.
    #[error("a library keeps at most {MAX_LISTS} lists")]
    ListsFull,
    /// These templates use the list.
    #[error("the list is used by {0:?}")]
    ListInUse(Vec<String>),
    /// The list cannot be kept as written.
    #[error(transparent)]
    List(#[from] ListProblem),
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
    /// The person may not do it.
    #[error("a permission is missing")]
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

    /// Every list of values, by name.
    ///
    /// # Errors
    ///
    /// [`FormTemplateError::Unavailable`] when storage fails.
    fn value_lists(&self) -> Result<Vec<KeptList>, FormTemplateError>;

    /// What was chosen for the form of `instance`; none when it goes by its kind.
    ///
    /// # Errors
    ///
    /// [`FormTemplateError::Unavailable`] when storage fails.
    fn form_choice(&self, instance: InstanceId) -> Result<Option<FormChoice>, FormTemplateError>;

    /// What `template` would find in the catalog now; nothing is written.
    ///
    /// # Errors
    ///
    /// [`FormTemplateError::Unavailable`] when storage fails.
    fn template_effect(&self, template: &FormTemplate)
    -> Result<TemplateEffect, FormTemplateError>;

    /// Applies `command` as `actor` and says which template it changed or chose; none for
    /// the choice of no template, and for a list.
    ///
    /// # Errors
    ///
    /// [`FormTemplateError`] when it is refused or storage fails; nothing was written.
    fn change_form_templates(
        &self,
        actor: StaffId,
        command: FormTemplateCommand,
    ) -> Result<Option<FormTemplateId>, FormTemplateError>;
}

#[cfg(test)]
#[path = "form_templates_tests.rs"]
mod tests;
