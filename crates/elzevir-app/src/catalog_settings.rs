// SPDX-License-Identifier: GPL-3.0-or-later
//! Institutional call number profiles and the automatic
//! barcode format (docs/specs/catalog/automatic-barcodes.md, items 16 to 20).

use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::barcode_format::{AutomaticRefusal, BarcodePrefix};
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;

/// The stored catalog settings (item 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CatalogSettings {
    /// The barcode format saved on the screen; `None` until the screen or the switch saves
    /// one, when `elzevir.toml` gives it.
    pub auto_barcode: Option<AutoBarcode>,
    /// Its version, for an edit.
    pub row_version: i64,
}

impl CatalogSettings {
    /// The format in force: the saved one, else `file`, the one of `elzevir.toml`
    /// (item 16).
    #[must_use]
    pub fn auto_barcode_or(&self, file: AutoBarcode) -> AutoBarcode {
        self.auto_barcode.unwrap_or(file)
    }
}

/// A change to the catalog settings (items 17 and 20).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CatalogSettingsCommand {
    /// The barcode format chosen on the screen, with the version the person read.
    Save {
        /// The format.
        auto_barcode: AutoBarcode,
        /// The version the person edited.
        row_version: i64,
    },
    /// Save or remove a named layout without changing barcode generation.
    Profile {
        /// Library-assigned display name.
        name: String,
        /// None removes the profile.
        profile: Option<Box<crate::call_number::Profile>>,
        /// Catalog settings revision the administrator read.
        row_version: i64,
    },
    /// The switch: Koha's `autoBarcode` (item 20).
    MigrateKoha {
        /// The format Koha had.
        auto_barcode: AutoBarcode,
    },
}

impl CatalogSettingsCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Profile { .. } => "catalog_settings.profile",
            Self::Save { .. } => "catalog_settings.save",
            Self::MigrateKoha { .. } => "catalog_settings.migrate_koha",
        }
    }
}

/// Why a change to the catalog settings was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CatalogSettingsRefusal {
    /// Someone saved the settings since they were read (item 17).
    #[error("the catalog settings changed meanwhile")]
    Stale,
    /// Invalid name, layout or profile limit.
    #[error("invalid call number profile")]
    InvalidProfile,
}

/// The catalog settings failed or were refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CatalogSettingsError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] CatalogSettingsRefusal),
    /// An author table change was refused; nothing was written (ADR 0025).
    #[error(transparent)]
    AuthorTable(#[from] crate::call_number::versions::Refusal),
    /// The account may not change author tables.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("catalog settings unavailable: {0}")]
    Unavailable(String),
}

/// What one format would give a new Item now (item 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextBarcode {
    /// The format.
    pub format: AutoBarcode,
    /// The barcode it gives, `None` for [`AutoBarcode::Off`], or why it gives none.
    pub next: Result<Option<String>, AutomaticRefusal>,
}

/// The catalog settings, read and changed.
pub trait CatalogSettingsStore: Send + Sync {
    /// Named call number layouts in display order.
    ///
    /// # Errors
    /// Returns a storage failure when a layout cannot be read.
    fn profiles(
        &self,
    ) -> Result<std::collections::BTreeMap<String, crate::call_number::Profile>, CatalogSettingsError>;

    /// The author table sections generation reads now: the startup `file` and every
    /// managed selection from one committed snapshot (ADR 0025). A section whose
    /// content fails verification is returned as such, never replaced by the file.
    ///
    /// # Errors
    /// [`CatalogSettingsError::Unavailable`] when storage fails.
    fn author_tables(
        &self,
        file: Option<std::sync::Arc<elzevir_domain::call_number::AuthorTable>>,
    ) -> Result<crate::call_number::Tables, CatalogSettingsError>;

    /// Every managed section's saved versions and latest selection, by section, read in
    /// one snapshot. Content is not loaded.
    ///
    /// # Errors
    /// A storage failure.
    fn author_table_versions(
        &self,
    ) -> Result<
        std::collections::BTreeMap<String, crate::call_number::versions::History>,
        CatalogSettingsError,
    >;

    /// Applies a reviewed author table change as `actor` and returns the new revision.
    /// The writer checks permission, the expected revision and the profile impact again.
    ///
    /// # Errors
    /// [`CatalogSettingsError::AuthorTable`] or [`CatalogSettingsError::Denied`] when
    /// refused, otherwise a storage failure.
    fn author_table(
        &self,
        actor: StaffId,
        command: crate::call_number::versions::Command,
    ) -> Result<i64, CatalogSettingsError>;

    /// The stored settings.
    ///
    /// # Errors
    /// [`CatalogSettingsError::Unavailable`] when storage fails.
    fn catalog_settings(&self) -> Result<CatalogSettings, CatalogSettingsError>;

    /// What each format would give a new Item on `today`, whose home branch has `prefix`,
    /// read from the catalog's barcodes, in the order of [`AutoBarcode::ALL`].
    ///
    /// # Errors
    /// [`CatalogSettingsError::Unavailable`] when storage fails.
    fn next_barcodes(
        &self,
        today: jiff::civil::Date,
        prefix: Option<&BarcodePrefix>,
    ) -> Result<Vec<NextBarcode>, CatalogSettingsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`CatalogSettingsError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: StaffId,
        command: CatalogSettingsCommand,
    ) -> Result<(), CatalogSettingsError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saved_format_wins_over_the_file() {
        let unsaved = CatalogSettings::default();
        assert_eq!(
            unsaved.auto_barcode_or(AutoBarcode::Incremental),
            AutoBarcode::Incremental
        );
        let saved = CatalogSettings {
            auto_barcode: Some(AutoBarcode::Off),
            row_version: 2,
        };
        assert_eq!(
            saved.auto_barcode_or(AutoBarcode::Incremental),
            AutoBarcode::Off
        );
    }

    #[test]
    fn each_command_has_its_audit_kind() {
        let save = CatalogSettingsCommand::Save {
            auto_barcode: AutoBarcode::Annual,
            row_version: 1,
        };
        assert_eq!(save.kind(), "catalog_settings.save");
        let koha = CatalogSettingsCommand::MigrateKoha {
            auto_barcode: AutoBarcode::Ean13,
        };
        assert_eq!(koha.kind(), "catalog_settings.migrate_koha");
    }
}
