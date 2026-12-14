// SPDX-License-Identifier: GPL-3.0-or-later
//! Sheets and printer adjustments, as commands and a read port
//! (docs/specs/catalog/labels.md, items 10 to 20).
//!
//! The geometry rules are pure, in [`elzevir_domain::print_sheet`]; names and lengths of
//! text are checked here, and the writer checks what needs the store: names already taken,
//! the version read, and rows in use.

use elzevir_domain::card_design::CardRefusal;
use elzevir_domain::label_design::DesignRefusal;
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{
    Adjustment, AdjustmentRefusal, Sheet, SheetDraft, SheetKind, SheetRefusal,
};
use serde::{Deserialize, Serialize};

/// The longest name of a sheet or adjustment (items 10 and 15).
pub const MAX_NAME: usize = 100;

/// The longest description of a sheet (item 10).
pub const MAX_DESCRIPTION: usize = 500;

/// The longest tray note of an adjustment (item 15).
pub const MAX_TRAY: usize = 40;

/// Internal identifier of a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SheetId(pub i64);

/// Internal identifier of a printer adjustment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AdjustmentId(pub i64);

/// The sheets every new database has (item 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FactorySheet {
    /// A4, 65 spine labels of 38.1 × 21.2 mm.
    A4Labels65,
    /// A4, 10 ID-1 cards.
    A4Cards10,
}

impl FactorySheet {
    /// Every factory sheet.
    pub const ALL: [Self; 2] = [Self::A4Labels65, Self::A4Cards10];

    /// The code kept in the store.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::A4Labels65 => "a4_labels_65",
            Self::A4Cards10 => "a4_cards_10",
        }
    }

    /// The factory sheet a stored code names.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sheet| sheet.code() == code)
    }

    /// The Fluent key of its name, shown while the library keeps the factory name.
    #[must_use]
    pub const fn name_key(self) -> &'static str {
        match self {
            Self::A4Labels65 => "print-sheet-factory-a4_labels_65",
            Self::A4Cards10 => "print-sheet-factory-a4_cards_10",
        }
    }
}

/// Whether a row is offered for new choices (item 18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RowState {
    /// Offered.
    InUse,
    /// Kept working where chosen, not offered.
    Retired,
}

impl RowState {
    /// The code kept in the store.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InUse => "in_use",
            Self::Retired => "retired",
        }
    }

    /// The state a stored code names.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "in_use" => Some(Self::InUse),
            "retired" => Some(Self::Retired),
            _ => None,
        }
    }
}

/// What a form sends for a sheet (item 10). The kind is chosen when the sheet is added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetFields {
    /// The library's name; `None` keeps a factory sheet's name, and is refused otherwise.
    pub name: Option<String>,
    /// An optional description.
    pub description: Option<String>,
    /// The unit forms show lengths in.
    pub unit: LengthUnit,
    /// The geometry.
    pub geometry: SheetDraft,
    /// The printer adjustment applied by default.
    pub adjustment: Option<AdjustmentId>,
}

/// What a form sends for a printer adjustment (item 15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdjustmentFields {
    /// Its name.
    pub name: String,
    /// An optional note of the tray to use.
    pub tray: Option<String>,
    /// The unit forms show lengths in.
    pub unit: LengthUnit,
    /// Moves the grid right.
    pub offset_across: Length,
    /// Moves the grid down.
    pub offset_down: Length,
    /// Widens each label.
    pub creep_across: Length,
    /// Heightens each label.
    pub creep_down: Length,
}

impl AdjustmentFields {
    /// The adjustment its lengths describe.
    ///
    /// # Errors
    ///
    /// Each length beyond ±50 mm.
    pub fn adjustment(&self) -> Result<Adjustment, Vec<AdjustmentRefusal>> {
        Adjustment::new(
            self.offset_across,
            self.offset_down,
            self.creep_across,
            self.creep_down,
        )
    }
}

/// A change to the sheets or printer adjustments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrintSettingsCommand {
    /// Adds a sheet of `kind`.
    AddSheet {
        /// Labels or cards, fixed from now on.
        kind: SheetKind,
        /// Its fields.
        fields: SheetFields,
    },
    /// Saves a sheet.
    EditSheet {
        /// The sheet.
        id: SheetId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        fields: SheetFields,
    },
    /// Retires a sheet or brings it back (item 18).
    SetSheetState {
        /// The sheet.
        id: SheetId,
        /// The version the person read.
        row_version: i64,
        /// Its state from now on.
        state: RowState,
    },
    /// Deletes a sheet nothing names (item 19).
    DeleteSheet {
        /// The sheet.
        id: SheetId,
        /// The version the person read.
        row_version: i64,
    },
    /// Adds a printer adjustment.
    AddAdjustment(AdjustmentFields),
    /// Saves a printer adjustment.
    EditAdjustment {
        /// The adjustment.
        id: AdjustmentId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        fields: AdjustmentFields,
    },
    /// Retires an adjustment or brings it back (item 18).
    SetAdjustmentState {
        /// The adjustment.
        id: AdjustmentId,
        /// The version the person read.
        row_version: i64,
        /// Its state from now on.
        state: RowState,
    },
    /// Deletes an adjustment no sheet names (item 19).
    DeleteAdjustment {
        /// The adjustment.
        id: AdjustmentId,
        /// The version the person read.
        row_version: i64,
    },
    /// Brings Koha's printer profiles, templates and label layouts, in one transaction
    /// (items 27 to 30 and 50).
    MigrateKoha(Box<crate::koha_migration::KohaPrintBatch>),
    /// Adds a label design (item 32).
    AddDesign(Box<DesignFields>),
    /// Saves a label design.
    EditDesign {
        /// The design.
        id: DesignId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        fields: Box<DesignFields>,
    },
    /// Retires a label design or brings it back (item 38).
    SetDesignState {
        /// The design.
        id: DesignId,
        /// The version the person read.
        row_version: i64,
        /// Its state from now on.
        state: RowState,
    },
    /// Deletes a label design (item 38).
    DeleteDesign {
        /// The design.
        id: DesignId,
        /// The version the person read.
        row_version: i64,
    },
    /// Names the library's printing defaults (item 65).
    SetPrintDefaults {
        /// The default label design.
        design: DesignId,
        /// The default labels sheet.
        sheet: SheetId,
    },
    /// Names the library's card printing defaults (patron-cards.md, item 45).
    SetCardPrintDefaults {
        /// The default card design.
        design: CardDesignId,
        /// The default cards sheet.
        sheet: SheetId,
    },
    /// Adds, changes or deletes a library image (patron-cards.md, items 7 to 9).
    Image(ImageCommand),
    /// Adds, changes or deletes a card design (patron-cards.md, items 11 to 22).
    CardDesign(CardDesignCommand),
}

impl PrintSettingsCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::AddSheet { .. } => "labels.add_sheet",
            Self::EditSheet { .. } => "labels.edit_sheet",
            Self::SetSheetState { .. } => "labels.set_sheet_state",
            Self::DeleteSheet { .. } => "labels.delete_sheet",
            Self::AddAdjustment(_) => "labels.add_adjustment",
            Self::EditAdjustment { .. } => "labels.edit_adjustment",
            Self::SetAdjustmentState { .. } => "labels.set_adjustment_state",
            Self::DeleteAdjustment { .. } => "labels.delete_adjustment",
            Self::MigrateKoha(_) => "labels.migrate_koha",
            Self::AddDesign(_) => "labels.add_design",
            Self::EditDesign { .. } => "labels.edit_design",
            Self::SetDesignState { .. } => "labels.set_design_state",
            Self::DeleteDesign { .. } => "labels.delete_design",
            Self::SetPrintDefaults { .. } => "labels.set_print_defaults",
            Self::SetCardPrintDefaults { .. } => "cards.set_print_defaults",
            Self::Image(command) => command.kind(),
            Self::CardDesign(command) => command.kind(),
        }
    }
}

/// What the switch did with one table's rows (item 30).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SwitchCounts {
    /// Rows brought for the first time, or again after the library deleted them.
    pub added: usize,
    /// Rows an earlier switch brought that Koha changed since, updated in place.
    pub updated: usize,
    /// Rows an earlier switch brought already as Koha has them, left untouched.
    pub unchanged: usize,
}

/// The kind of row the switch brings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchedRow {
    /// An adjustment, from a Koha printer profile.
    Adjustment,
    /// A sheet, from a Koha template.
    Sheet,
    /// A label design, from a Koha label layout (item 50).
    Design,
    /// A library image, from a Koha image (patron-cards.md, item 28).
    Image,
    /// A card design, from a Koha card layout (patron-cards.md, item 29).
    CardDesign,
}

/// A row the switch brought under another name, since another row had Koha's (item 29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchRenamed {
    /// Which kind of row.
    pub row: SwitchedRow,
    /// Koha's number.
    pub koha_id: u64,
    /// The name it has now.
    pub name: String,
}

/// What one switch of Koha's templates, profiles and label layouts did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrintSwitched {
    /// Profiles, as adjustments.
    pub adjustments: SwitchCounts,
    /// Templates, as sheets.
    pub sheets: SwitchCounts,
    /// Label layouts, as designs.
    pub designs: SwitchCounts,
    /// Koha images, as library images (patron-cards.md, item 28).
    pub images: SwitchCounts,
    /// Card layouts, as card designs (patron-cards.md, item 29).
    pub card_designs: SwitchCounts,
    /// Rows renamed, adjustments first, then sheets, designs, images and card designs, by
    /// Koha number.
    pub renamed: Vec<SwitchRenamed>,
    /// Koha images not brought because the library would keep more than
    /// [`MAX_LIBRARY_IMAGES`], by Koha number.
    pub images_past_limit: Vec<u64>,
    /// Image elements left out because their image did not come: the card layout's and the
    /// image's Koha numbers.
    pub images_not_placed: Vec<(u64, u64)>,
    /// Card layouts not brought because no element was left once those images were left
    /// out, by Koha number.
    pub card_designs_emptied: Vec<u64>,
}

/// What a sheet or adjustment write did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintSettingsOutput {
    /// The sheet is saved, at this version.
    SheetSaved {
        /// The sheet.
        id: SheetId,
        /// Its version now.
        row_version: i64,
    },
    /// The sheet is gone.
    SheetDeleted(SheetId),
    /// The adjustment is saved, at this version.
    AdjustmentSaved {
        /// The adjustment.
        id: AdjustmentId,
        /// Its version now.
        row_version: i64,
    },
    /// The adjustment is gone.
    AdjustmentDeleted(AdjustmentId),
    /// Koha's templates and profiles are here.
    Switched(PrintSwitched),
    /// The label design is saved, at this version.
    DesignSaved {
        /// The design.
        id: DesignId,
        /// Its version now.
        row_version: i64,
    },
    /// The label design is gone.
    DesignDeleted(DesignId),
    /// The printing defaults are saved.
    DefaultsSaved,
    /// The library image is saved, at this version.
    ImageSaved {
        /// The image.
        id: LibraryImageId,
        /// Its version now.
        row_version: i64,
    },
    /// The library image is gone.
    ImageDeleted(LibraryImageId),
    /// The card design is saved, at this version.
    CardDesignSaved {
        /// The design.
        id: CardDesignId,
        /// Its version now.
        row_version: i64,
    },
    /// The card design is gone.
    CardDesignDeleted(CardDesignId),
}

/// A problem with one field of a sheet or adjustment form (items 10, 12 and 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FieldProblem {
    /// A library row needs a name.
    #[error("the name is missing")]
    NameMissing,
    /// The name is longer than [`MAX_NAME`].
    #[error("the name is too long")]
    NameTooLong,
    /// The description is longer than [`MAX_DESCRIPTION`].
    #[error("the description is too long")]
    DescriptionTooLong,
    /// The tray note is longer than [`MAX_TRAY`].
    #[error("the tray note is too long")]
    TrayTooLong,
    /// The sheet's geometry breaks a rule of item 12.
    #[error(transparent)]
    Geometry(#[from] SheetRefusal),
    /// An offset or creep is beyond ±50 mm.
    #[error(transparent)]
    Adjustment(#[from] AdjustmentRefusal),
    /// A label design breaks a rule of item 35.
    #[error("the design breaks a rule: {0:?}")]
    Design(DesignRefusal),
    /// A card design breaks a rule of patron-cards.md, item 18.
    #[error("the card design breaks a rule: {0:?}")]
    Card(CardRefusal),
}

impl FieldProblem {
    /// The Fluent key that explains it; geometry keys take `axis` and `overflow` arguments.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NameMissing => "print-settings-error-name-missing",
            Self::NameTooLong => "print-settings-error-name-too-long",
            Self::DescriptionTooLong => "print-settings-error-description-too-long",
            Self::TrayTooLong => "print-settings-error-tray-too-long",
            Self::Geometry(SheetRefusal::Zero(_)) => "print-sheet-error-zero",
            Self::Geometry(SheetRefusal::TooLong(_)) => "print-sheet-error-too-long",
            Self::Geometry(SheetRefusal::Negative(_)) => "print-sheet-error-negative",
            Self::Geometry(SheetRefusal::BadCount(_)) => "print-sheet-error-count",
            Self::Geometry(SheetRefusal::StartsOffPage { .. }) => "print-sheet-error-off-page",
            Self::Geometry(SheetRefusal::PaddingTooLarge(_)) => "print-sheet-error-padding",
            Self::Adjustment(AdjustmentRefusal(_)) => "print-adjustment-error-range",
            Self::Design(refusal) => designs::refusal_key(refusal),
            Self::Card(refusal) => cards::refusal_key(refusal),
        }
    }
}

/// Why a sheet or adjustment write was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrintSettingsRefusal {
    /// Fields break the rules; every problem is listed.
    #[error("the form has {} problems", .0.len())]
    Invalid(Vec<FieldProblem>),
    /// Another sheet of the kind, or another adjustment, has the name, ignoring case.
    #[error("the name is taken")]
    NameTaken,
    /// No sheet has this number.
    #[error("there is no sheet {}", .0.0)]
    UnknownSheet(SheetId),
    /// No adjustment has this number.
    #[error("there is no printer adjustment {}", .0.0)]
    UnknownAdjustment(AdjustmentId),
    /// The adjustment is retired and was not the sheet's already (item 18).
    #[error("the printer adjustment {} is retired", .0.0)]
    RetiredAdjustment(AdjustmentId),
    /// Someone changed the row since it was read.
    #[error("the row changed since it was read")]
    Stale,
    /// Sheets name the adjustment as their default, so it cannot be deleted (item 19).
    #[error("{sheets} sheets name the printer adjustment")]
    AdjustmentInUse {
        /// How many sheets name it.
        sheets: usize,
    },
    /// No label design has this number.
    #[error("there is no label design {}", .0.0)]
    UnknownDesign(DesignId),
    /// The design is retired and was not the default already (items 18 and 65).
    #[error("the label design {} is retired", .0.0)]
    RetiredDesign(DesignId),
    /// A design's preferred sheet must be a labels sheet (item 35).
    #[error("the sheet {} is not a labels sheet", .0.0)]
    NotLabelsSheet(SheetId),
    /// The sheet is retired and was not the design's already (item 18).
    #[error("the sheet {} is retired", .0.0)]
    RetiredSheet(SheetId),
    /// Label or card designs name the sheet, so it cannot be deleted (items 19 and 38;
    /// patron-cards.md, item 22).
    #[error("{designs} designs name the sheet")]
    SheetInUse {
        /// How many designs name it.
        designs: usize,
    },
    /// The row is the library's default design or sheet for printing, so it cannot be
    /// retired or deleted (item 65).
    #[error("the row is a printing default")]
    PrintDefault,
    /// The row is the library's default card design or cards sheet, so it cannot be
    /// retired or deleted (patron-cards.md, item 45).
    #[error("the row is a card printing default")]
    CardPrintDefault,
    /// No library image has this number.
    #[error("there is no library image {}", .0.0)]
    UnknownImage(LibraryImageId),
    /// The library keeps [`MAX_LIBRARY_IMAGES`] images already (patron-cards.md, item 8).
    #[error("the library keeps {MAX_LIBRARY_IMAGES} images already")]
    TooManyImages,
    /// Card designs place the image, so it cannot be deleted (patron-cards.md, item 9).
    #[error("{designs} card designs place the image")]
    ImageInUse {
        /// How many designs place it.
        designs: usize,
    },
    /// The image is retired and the design did not place it already (patron-cards.md,
    /// item 9).
    #[error("the library image {} is retired", .0.0)]
    RetiredImage(LibraryImageId),
    /// No card design has this number.
    #[error("there is no card design {}", .0.0)]
    UnknownCardDesign(CardDesignId),
    /// The card design is retired and is not the default already (patron-cards.md,
    /// item 45).
    #[error("the card design {} is retired", .0.0)]
    RetiredCardDesign(CardDesignId),
    /// A card design's preferred sheet must be a cards sheet (patron-cards.md, item 18).
    #[error("the sheet {} is not a cards sheet", .0.0)]
    NotCardsSheet(SheetId),
    /// A part names an additional patron field that is not printed on cards or no longer
    /// exists (patron-cards.md, items 15 and 18).
    #[error("the additional patron field {0} is not printed on cards")]
    FieldNotPrinted(i64),
}

impl PrintSettingsRefusal {
    /// The Fluent key that explains it; for [`Self::Invalid`], each problem has its own.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::Invalid(_) => "print-settings-error-invalid",
            Self::NameTaken => "print-settings-error-name-taken",
            Self::UnknownSheet(_) => "print-sheet-error-unknown",
            Self::UnknownAdjustment(_) => "print-adjustment-error-unknown",
            Self::RetiredAdjustment(_) => "print-adjustment-error-retired",
            Self::Stale => "print-settings-error-stale",
            Self::AdjustmentInUse { .. } => "print-adjustment-error-in-use",
            Self::UnknownDesign(_) => "label-design-error-unknown",
            Self::RetiredDesign(_) => "label-print-defaults-error-design-retired",
            Self::NotLabelsSheet(_) => "label-design-error-sheet-kind",
            Self::RetiredSheet(_) => "label-design-error-sheet-retired",
            Self::SheetInUse { .. } => "print-sheet-error-in-use",
            Self::PrintDefault => "print-settings-error-default",
            Self::CardPrintDefault => "print-settings-error-card-default",
            Self::UnknownImage(_) => "library-image-error-unknown",
            Self::TooManyImages => "library-image-error-too-many",
            Self::ImageInUse { .. } => "library-image-error-in-use",
            Self::RetiredImage(_) => "card-design-error-image-retired",
            Self::UnknownCardDesign(_) => "card-design-error-unknown",
            Self::RetiredCardDesign(_) => "card-print-defaults-error-design-retired",
            Self::NotCardsSheet(_) => "card-design-error-sheet-kind",
            Self::FieldNotPrinted(_) => "card-design-error-field",
        }
    }
}

/// The problems of a row's name and other texts: a library row needs a name, and each
/// text has its longest.
fn text_problems(
    name: Option<&str>,
    factory: bool,
    longer: &[(Option<&str>, usize, FieldProblem)],
) -> Vec<FieldProblem> {
    let mut problems = Vec::new();
    match name.map(str::trim) {
        None | Some("") if !factory => problems.push(FieldProblem::NameMissing),
        Some(name) if name.chars().count() > MAX_NAME => problems.push(FieldProblem::NameTooLong),
        _ => {}
    }
    for (text, max, problem) in longer {
        if text.is_some_and(|text| text.trim().chars().count() > *max) {
            problems.push(*problem);
        }
    }
    problems
}

/// Trims a text, and empty text is none.
fn trimmed(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

impl SheetFields {
    /// The fields with names trimmed and empty text dropped, and the sheet their geometry
    /// describes. `factory` says whether the row keeps a factory name when it has none.
    ///
    /// # Errors
    ///
    /// [`PrintSettingsRefusal::Invalid`] with every problem of the form.
    pub fn checked(&self, factory: bool) -> Result<(Self, Sheet), PrintSettingsRefusal> {
        let mut problems = text_problems(
            self.name.as_deref(),
            factory,
            &[(
                self.description.as_deref(),
                MAX_DESCRIPTION,
                FieldProblem::DescriptionTooLong,
            )],
        );
        let sheet = Sheet::new(self.geometry).map_err(|refusals| {
            problems.extend(refusals.into_iter().map(FieldProblem::Geometry));
        });
        match sheet {
            Ok(sheet) if problems.is_empty() => Ok((
                Self {
                    name: trimmed(self.name.as_deref()),
                    description: trimmed(self.description.as_deref()),
                    ..self.clone()
                },
                sheet,
            )),
            _ => Err(PrintSettingsRefusal::Invalid(problems)),
        }
    }
}

impl AdjustmentFields {
    /// The fields with texts trimmed and an empty tray dropped.
    ///
    /// # Errors
    ///
    /// [`PrintSettingsRefusal::Invalid`] with every problem of the form.
    pub fn checked(&self) -> Result<Self, PrintSettingsRefusal> {
        let mut problems = text_problems(
            Some(&self.name),
            false,
            &[(self.tray.as_deref(), MAX_TRAY, FieldProblem::TrayTooLong)],
        );
        if let Err(refusals) = self.adjustment() {
            problems.extend(refusals.into_iter().map(FieldProblem::Adjustment));
        }
        if problems.is_empty() {
            Ok(Self {
                name: self.name.trim().to_owned(),
                tray: trimmed(self.tray.as_deref()),
                ..self.clone()
            })
        } else {
            Err(PrintSettingsRefusal::Invalid(problems))
        }
    }
}

/// A storage failure, or a refusal, while reading or changing sheets and adjustments.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrintSettingsError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] PrintSettingsRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("sheets and printer adjustments unavailable: {0}")]
    Unavailable(String),
}

/// A sheet as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSheet {
    /// The sheet.
    pub id: SheetId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// Labels or cards.
    pub kind: SheetKind,
    /// The factory sheet it started as, if any.
    pub factory: Option<FactorySheet>,
    /// Whether it is offered.
    pub state: RowState,
    /// Its fields; a `None` name means the factory name.
    pub fields: SheetFields,
    /// How many label and card designs name it as their preferred sheet.
    pub uses: u32,
}

/// A printer adjustment as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAdjustment {
    /// The adjustment.
    pub id: AdjustmentId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// Whether it is offered.
    pub state: RowState,
    /// Its fields.
    pub fields: AdjustmentFields,
    /// How many sheets name it as their default.
    pub sheets: u32,
}

/// The sheets and printer adjustments, read and changed.
pub trait PrintSettings: Send + Sync {
    /// Every sheet, labels first, then by name without regard to case (a factory name sorts
    /// by its code), then by number.
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn sheets(&self) -> Result<Vec<StoredSheet>, PrintSettingsError>;

    /// One sheet, or `None` when there is no such sheet.
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn sheet(&self, id: SheetId) -> Result<Option<StoredSheet>, PrintSettingsError>;

    /// Every printer adjustment, by name without regard to case, then by number.
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn adjustments(&self) -> Result<Vec<StoredAdjustment>, PrintSettingsError>;

    /// One printer adjustment, or `None` when there is no such adjustment.
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn adjustment(&self, id: AdjustmentId) -> Result<Option<StoredAdjustment>, PrintSettingsError>;

    /// Every label design, by name without regard to case (a factory name sorts by its
    /// code), then by number.
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn designs(&self) -> Result<Vec<StoredDesign>, PrintSettingsError>;

    /// One label design, or `None` when there is no such design.
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn design(&self, id: DesignId) -> Result<Option<StoredDesign>, PrintSettingsError>;

    /// Every card design, by name without regard to case (a factory name sorts by its
    /// code), then by number (patron-cards.md, item 25).
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn card_designs(&self) -> Result<Vec<StoredCardDesign>, PrintSettingsError>;

    /// One card design, or `None` when there is no such design.
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn card_design(&self, id: CardDesignId)
    -> Result<Option<StoredCardDesign>, PrintSettingsError>;

    /// Every library image, without its bytes, by name without regard to case, then by
    /// number (patron-cards.md, item 10).
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn images(&self) -> Result<Vec<StoredImage>, PrintSettingsError>;

    /// One library image without its bytes, or `None` when there is no such image.
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn image(&self, id: LibraryImageId) -> Result<Option<StoredImage>, PrintSettingsError>;

    /// A library image's file, or `None` when there is no such image (item 10).
    ///
    /// # Errors
    /// [`PrintSettingsError::Unavailable`] when storage fails.
    fn image_file(&self, id: LibraryImageId) -> Result<Option<ServedImage>, PrintSettingsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`PrintSettingsError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: crate::staff::StaffId,
        command: PrintSettingsCommand,
    ) -> Result<PrintSettingsOutput, PrintSettingsError>;
}

mod cards;
mod designs;
mod images;

pub use cards::{
    CardDesignCommand, CardDesignFields, CardDesignId, FactoryCardDesign, StoredCardDesign,
};
pub use designs::{DesignFields, DesignId, FactoryDesign, StoredDesign};
pub use images::{
    AuditedFile, ImageCommand, ImageFile, ImageFileProblem, LibraryImageId, LibraryImageType,
    MAX_IMAGE_BYTES, MAX_IMAGE_SIDE, MAX_LIBRARY_IMAGES, ServedImage, StoredImage,
    checked_image_name,
};

#[cfg(test)]
mod tests;
