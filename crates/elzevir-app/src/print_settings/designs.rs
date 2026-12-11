// SPDX-License-Identifier: GPL-3.0-or-later
//! Label designs as stored records (docs/specs/catalog/labels.md, items 32 to 38): a name,
//! a description, an optional preferred sheet and the design itself.

use elzevir_domain::label_design::{Design, DesignRefusal};
use serde::{Deserialize, Serialize};

use super::{
    FieldProblem, MAX_DESCRIPTION, PrintSettingsRefusal, RowState, SheetId, text_problems, trimmed,
};

/// A label design's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DesignId(pub i64);

/// The designs every new database has (item 36).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FactoryDesign {
    /// "Spine label", today's spine PDF.
    Spine,
}

impl FactoryDesign {
    /// Every factory design.
    pub const ALL: [Self; 1] = [Self::Spine];

    /// The code kept in the store.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Spine => "spine",
        }
    }

    /// The factory design a stored code names.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|design| design.code() == code)
    }

    /// The Fluent key of its name, shown while the library keeps the factory name.
    #[must_use]
    pub const fn name_key(self) -> &'static str {
        match self {
            Self::Spine => "label-design-factory-spine",
        }
    }

    /// Its settings as the migration stores them.
    #[must_use]
    pub fn design(self) -> Design {
        match self {
            Self::Spine => Design::factory_spine(),
        }
    }
}

/// What a design form sends (item 32).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignFields {
    /// The name; `None` on a factory row keeps the factory name.
    pub name: Option<String>,
    /// The description.
    pub description: Option<String>,
    /// The labels sheet the preview and printing offer first.
    pub sheet: Option<SheetId>,
    /// The design itself.
    pub design: Design,
}

impl DesignFields {
    /// The fields with texts trimmed and empty text dropped. `factory` says whether the row
    /// keeps a factory name when it has none.
    ///
    /// # Errors
    ///
    /// [`PrintSettingsRefusal::Invalid`] with every problem of the form (item 35).
    pub fn checked(&self, factory: bool) -> Result<Self, PrintSettingsRefusal> {
        let mut problems = text_problems(
            self.name.as_deref(),
            factory,
            &[(
                self.description.as_deref(),
                MAX_DESCRIPTION,
                FieldProblem::DescriptionTooLong,
            )],
        );
        problems.extend(self.design.refusals().into_iter().map(FieldProblem::Design));
        if problems.is_empty() {
            Ok(Self {
                name: trimmed(self.name.as_deref()),
                description: trimmed(self.description.as_deref()),
                ..self.clone()
            })
        } else {
            Err(PrintSettingsRefusal::Invalid(problems))
        }
    }
}

/// A label design as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredDesign {
    /// The design.
    pub id: DesignId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// The factory design it started as, if any.
    pub factory: Option<FactoryDesign>,
    /// Whether it is offered.
    pub state: RowState,
    /// Its fields; a `None` name means the factory name.
    pub fields: DesignFields,
    /// How many records name it: none until printing defaults (part c).
    pub uses: u32,
}

/// The Fluent key that explains a design refusal (item 35).
#[must_use]
pub(super) const fn refusal_key(refusal: DesignRefusal) -> &'static str {
    match refusal {
        DesignRefusal::OutOfRange { .. } => "label-design-error-range",
        DesignRefusal::NoElements => "label-design-error-no-elements",
        DesignRefusal::TooManyElements => "label-design-error-too-many-elements",
        DesignRefusal::NoParts { .. } => "label-design-error-no-parts",
        DesignRefusal::TooManyParts { .. } => "label-design-error-too-many-parts",
        DesignRefusal::MostLines { .. } => "label-design-error-most-lines",
        DesignRefusal::FixedText { .. } => "label-design-error-fixed-text",
        DesignRefusal::SplitNotCallNumber { .. } => "label-design-error-split",
    }
}
