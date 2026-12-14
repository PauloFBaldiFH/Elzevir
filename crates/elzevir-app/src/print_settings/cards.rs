// SPDX-License-Identifier: GPL-3.0-or-later
//! Card designs as stored records (docs/specs/circulation/patron-cards.md, items 11 to 22):
//! a name, a description, an optional preferred cards sheet and the design itself.

use elzevir_domain::card_design::{CardDesign, CardRefusal};
use serde::{Deserialize, Serialize};

use super::{
    FieldProblem, LibraryImageId, MAX_DESCRIPTION, PrintSettingsRefusal, RowState, SheetId,
    text_problems, trimmed,
};

/// A card design's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CardDesignId(pub i64);

/// The card designs every new database has (item 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FactoryCardDesign {
    /// "Patron card", today's card as elements.
    PatronCard,
}

impl FactoryCardDesign {
    /// Every factory card design.
    pub const ALL: [Self; 1] = [Self::PatronCard];

    /// The code kept in the store.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::PatronCard => "patron_card",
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
            Self::PatronCard => "card-design-factory-patron_card",
        }
    }

    /// Its settings as the migration stores them.
    #[must_use]
    pub fn design(self) -> CardDesign {
        match self {
            Self::PatronCard => CardDesign::factory_card(),
        }
    }
}

/// What a card design form sends (item 11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardDesignFields {
    /// The name; `None` on a factory row keeps the factory name.
    pub name: Option<String>,
    /// The description.
    pub description: Option<String>,
    /// The cards sheet the preview and printing offer first.
    pub sheet: Option<SheetId>,
    /// The design itself.
    pub design: CardDesign,
}

impl CardDesignFields {
    /// The fields with texts trimmed and empty text dropped. `factory` says whether the row
    /// keeps a factory name when it has none.
    ///
    /// # Errors
    ///
    /// [`PrintSettingsRefusal::Invalid`] with every problem of the form (item 18); the
    /// sheet, images and additional fields are checked by the writer.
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
        problems.extend(self.design.refusals().into_iter().map(FieldProblem::Card));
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

    /// The library images the design places, each once, in order.
    #[must_use]
    pub fn images(&self) -> Vec<LibraryImageId> {
        self.design
            .images()
            .into_iter()
            .map(LibraryImageId)
            .collect()
    }
}

/// The Fluent key that explains a card design refusal (item 18).
pub(super) const fn refusal_key(refusal: CardRefusal) -> &'static str {
    match refusal {
        CardRefusal::NoElements => "card-design-error-no-elements",
        CardRefusal::TooManyElements => "card-design-error-too-many-elements",
        CardRefusal::TooManyOfKind { .. } => "card-design-error-too-many-of-kind",
        CardRefusal::OutOfRange { .. } => "card-design-error-range",
        CardRefusal::Length { .. } => "card-design-error-length",
        CardRefusal::NoParts { .. } => "card-design-error-no-parts",
        CardRefusal::TooManyParts { .. } => "card-design-error-too-many-parts",
        CardRefusal::FixedText { .. } => "card-design-error-fixed-text",
        CardRefusal::QrPart { .. } => "card-design-error-qr-part",
        CardRefusal::QrSize { .. } => "card-design-error-qr-size",
    }
}

/// A change to the card designs (items 11 and 22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardDesignCommand {
    /// Adds a card design.
    Add(Box<CardDesignFields>),
    /// Saves a card design.
    Edit {
        /// The design.
        id: CardDesignId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        fields: Box<CardDesignFields>,
    },
    /// Retires a card design or brings it back.
    SetState {
        /// The design.
        id: CardDesignId,
        /// The version the person read.
        row_version: i64,
        /// Its state from now on.
        state: RowState,
    },
    /// Deletes a card design.
    Delete {
        /// The design.
        id: CardDesignId,
        /// The version the person read.
        row_version: i64,
    },
}

impl CardDesignCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "labels.add_card_design",
            Self::Edit { .. } => "labels.edit_card_design",
            Self::SetState { .. } => "labels.set_card_design_state",
            Self::Delete { .. } => "labels.delete_card_design",
        }
    }
}

/// A card design as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCardDesign {
    /// The design.
    pub id: CardDesignId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// The factory design it started as, if any.
    pub factory: Option<FactoryCardDesign>,
    /// Whether it is offered.
    pub state: RowState,
    /// Its fields; a `None` name means the factory name.
    pub fields: CardDesignFields,
    /// How many records name it: the card printing defaults (item 45).
    pub uses: u32,
}
