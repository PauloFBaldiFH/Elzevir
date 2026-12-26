// SPDX-License-Identifier: GPL-3.0-or-later
//! Institutional call number profiles, the automatic barcode format
//! (docs/specs/catalog/automatic-barcodes.md, items 16 to 20) and the catalog's policy
//! choices (docs/specs/operations/policy-choices.md, items 27 to 29).

use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::barcode_format::{AutomaticRefusal, BarcodePrefix};
use elzevir_domain::bin_period::BinPeriod;
use serde::{Deserialize, Serialize};

use crate::missed_searches::KeptDays;
use crate::next_shelf::NextShelf;
use crate::record_reports::WhoReports;
use crate::staff::StaffId;

pub use elzevir_data::policy_choice::CatalogChoiceKey;

/// A policy choice of the catalog with the value it has or gets; `None` is an empty column,
/// where Koha's default applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CatalogChoice {
    /// How long the bin keeps what was deleted before it is listed for review
    /// (docs/specs/catalog/record-bin.md, item 47).
    BinDays(Option<BinPeriod>),
    /// Whether what is past that period is deleted for good by itself (item 55).
    BinAutoPurge(bool),
    /// Whether the OPAC says how many copies of a title are on the way
    /// (docs/specs/acquisitions/orders.md, item 24a).
    ///
    /// Koha: `OPACAcquisitionDetails`.
    OpacOnOrder(bool),
    /// How many days the searches of the public without a result are kept
    /// (docs/specs/opac/searches-without-result.md, item 19).
    MissedSearchDays(Option<KeptDays>),
    /// Whether the Items go out with the records that others harvest
    /// (docs/specs/opac/oai-pmh.md, item 15a).
    ///
    /// Koha: `include_items` of the file named by `OAI-PMH:ConfFile`.
    HarvestItems(bool),
    /// Who may report a mistake in a record (docs/specs/opac/record-reports.md, item 1).
    ///
    /// Koha: `OpacCatalogConcerns`.
    RecordReports(WhoReports),
    /// Who may report a problem in a page of the OPAC (docs/specs/opac/page-problems.md,
    /// item 1).
    PageProblems(WhoReports),
    /// Whether the OPAC has the page of the most borrowed and most held titles
    /// (docs/specs/opac/showcases-of-use.md, item 5).
    ///
    /// Koha: `OpacTopissue`.
    PopularTitles(bool),
    /// Whether the OPAC offers the next shelf, and how far a shelf goes
    /// (docs/specs/opac/next-shelf.md, item 1).
    ///
    /// Koha: `OPACShelfBrowser` and the three `ShelfBrowserUses…`.
    NextShelf(NextShelf),
    /// Whether the OPAC lists for a visitor what they searched for in the visit
    /// (docs/specs/opac/own-searches.md, item 1).
    ///
    /// Koha: `EnableOpacSearchHistory`.
    OwnSearches(bool),
}

impl CatalogChoice {
    /// The registry's entry of the choice.
    #[must_use]
    pub const fn key(self) -> CatalogChoiceKey {
        match self {
            Self::BinDays(_) => CatalogChoiceKey::BinDays,
            Self::BinAutoPurge(_) => CatalogChoiceKey::BinAutoPurge,
            Self::OpacOnOrder(_) => CatalogChoiceKey::OpacOnOrder,
            Self::MissedSearchDays(_) => CatalogChoiceKey::MissedSearchDays,
            Self::HarvestItems(_) => CatalogChoiceKey::HarvestItems,
            Self::RecordReports(_) => CatalogChoiceKey::RecordReports,
            Self::PageProblems(_) => CatalogChoiceKey::PageProblems,
            Self::PopularTitles(_) => CatalogChoiceKey::PopularTitles,
            Self::NextShelf(_) => CatalogChoiceKey::NextShelf,
            Self::OwnSearches(_) => CatalogChoiceKey::OwnSearches,
        }
    }

    /// The choice with nothing saved.
    #[must_use]
    pub const fn unsaved(key: CatalogChoiceKey) -> Self {
        match key {
            CatalogChoiceKey::BinDays => Self::BinDays(None),
            CatalogChoiceKey::BinAutoPurge => Self::BinAutoPurge(false),
            CatalogChoiceKey::OpacOnOrder => Self::OpacOnOrder(false),
            CatalogChoiceKey::MissedSearchDays => Self::MissedSearchDays(None),
            CatalogChoiceKey::HarvestItems => Self::HarvestItems(false),
            CatalogChoiceKey::RecordReports => Self::RecordReports(WhoReports::Nobody),
            CatalogChoiceKey::PageProblems => Self::PageProblems(WhoReports::Nobody),
            CatalogChoiceKey::PopularTitles => Self::PopularTitles(false),
            CatalogChoiceKey::NextShelf => Self::NextShelf(NextShelf::ALL),
            CatalogChoiceKey::OwnSearches => Self::OwnSearches(true),
        }
    }
}

/// One logged change of a policy choice of the catalog, oldest first in a History.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedCatalogChoice {
    /// When, `YYYY-MM-DDTHH:MM:SSZ` in UTC, if kept.
    pub at: Option<String>,
    /// The staff login, if any.
    pub actor: Option<String>,
    /// The choice, with the value it got.
    pub choice: CatalogChoice,
}

/// The last change of a choice, with what it replaced, for the screen to undo it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastCatalogChoice {
    /// The change.
    pub change: LoggedCatalogChoice,
    /// The choice before it.
    pub before: CatalogChoice,
}

/// The last change of `key` in `logged`, oldest first.
#[must_use]
pub fn last_choice(
    logged: &[LoggedCatalogChoice],
    key: CatalogChoiceKey,
) -> Option<LastCatalogChoice> {
    let mut of_key = logged
        .iter()
        .filter(|entry| entry.choice.key() == key)
        .rev();
    let change = of_key.next()?.clone();
    let before = of_key
        .next()
        .map_or(CatalogChoice::unsaved(key), |entry| entry.choice);
    Some(LastCatalogChoice { change, before })
}

/// The stored catalog settings (item 16).
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a choice of the library, saved apart from the others"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogSettings {
    /// The barcode format saved on the screen; `None` until the screen or the switch saves
    /// one, when `elzevir.toml` gives it.
    pub auto_barcode: Option<AutoBarcode>,
    /// How long the bin keeps what was deleted; `None` until the library chooses.
    pub bin_period: Option<BinPeriod>,
    /// Whether what is past the period is deleted for good by itself.
    pub bin_auto_purge: bool,
    /// Whether the OPAC says how many copies of a title are on the way.
    pub opac_on_order: bool,
    /// How many days the searches without a result are kept; `None` until the library
    /// chooses.
    pub missed_search_days: Option<KeptDays>,
    /// Whether the Items go out with the records that others harvest.
    pub harvest_items: bool,
    /// Who may report a mistake in a record.
    pub record_reports: WhoReports,
    /// Who may report a problem in a page of the OPAC.
    pub page_problems: WhoReports,
    /// Whether the OPAC has the page of the most borrowed and most held titles.
    pub popular_titles: bool,
    /// Whether the OPAC offers the next shelf, and how far a shelf goes.
    pub next_shelf: NextShelf,
    /// Whether the OPAC lists for a visitor what they searched for in the visit.
    pub own_searches: bool,
    /// Its version, for an edit.
    pub row_version: i64,
}

impl Default for CatalogSettings {
    /// The settings of a library that saved none.
    fn default() -> Self {
        Self {
            auto_barcode: None,
            bin_period: None,
            bin_auto_purge: false,
            opac_on_order: false,
            harvest_items: false,
            missed_search_days: None,
            record_reports: WhoReports::default(),
            page_problems: WhoReports::default(),
            popular_titles: false,
            next_shelf: NextShelf::default(),
            own_searches: true,
            row_version: 0,
        }
    }
}

impl CatalogSettings {
    /// The format in force: the saved one, else `file`, the one of `elzevir.toml`
    /// (item 16).
    #[must_use]
    pub fn auto_barcode_or(&self, file: AutoBarcode) -> AutoBarcode {
        self.auto_barcode.unwrap_or(file)
    }

    /// The period of the bin in force: the saved one, else for ever, as in Koha.
    #[must_use]
    pub fn bin_period_in_force(&self) -> BinPeriod {
        self.bin_period.unwrap_or_default()
    }

    /// How many days the searches without a result are kept: the saved number, else half a
    /// year.
    #[must_use]
    pub fn missed_days_in_force(&self) -> KeptDays {
        self.missed_search_days.unwrap_or_default()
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
    /// Saves one policy choice, or empties it, over the version the person read.
    Choose {
        /// The choice and its value; `None` in it empties the column.
        choice: CatalogChoice,
        /// The version the person edited.
        row_version: i64,
    },
    /// The switch: Koha's `autoBarcode` (item 20).
    MigrateKoha {
        /// The format Koha had.
        auto_barcode: AutoBarcode,
    },
    /// The switch: a choice from its Koha preference, whatever the row's version, since it
    /// runs before anyone saves one here.
    MigrateKohaChoice(CatalogChoice),
}

impl CatalogSettingsCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Profile { .. } => "catalog_settings.profile",
            Self::Save { .. } => "catalog_settings.save",
            Self::Choose { .. } => "catalog_settings.choose",
            Self::MigrateKoha { .. } => "catalog_settings.migrate_koha",
            Self::MigrateKohaChoice(_) => "catalog_settings.migrate_koha_choice",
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

    /// Every logged change of the catalog's policy choices, oldest first.
    ///
    /// # Errors
    /// [`CatalogSettingsError::Unavailable`] when storage fails.
    fn choice_changes(&self) -> Result<Vec<LoggedCatalogChoice>, CatalogSettingsError>;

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
            ..CatalogSettings::default()
        };
        assert_eq!(
            saved.auto_barcode_or(AutoBarcode::Incremental),
            AutoBarcode::Off
        );
    }

    /// The value in force with nothing saved is the one the registry gives as Koha's.
    #[test]
    fn the_bin_keeps_for_ever_until_the_library_chooses() {
        let elzevir_data::policy_choice::ChoiceType::WholeNumber { koha_default } =
            CatalogChoiceKey::BinDays.info().value
        else {
            panic!("a number of days");
        };
        let in_force = CatalogSettings::default().bin_period_in_force();
        assert_eq!(u32::from(in_force), koha_default);
        assert_eq!(in_force, BinPeriod::ForEver);
    }

    #[test]
    fn the_last_change_of_a_choice_says_what_it_replaced() {
        let logged = |days: Option<u32>| LoggedCatalogChoice {
            at: None,
            actor: None,
            choice: CatalogChoice::BinDays(days.and_then(BinPeriod::from_days)),
        };
        let last = |changes: &[LoggedCatalogChoice]| {
            last_choice(changes, CatalogChoiceKey::BinDays).map(|last| (last.before, last.change))
        };
        assert_eq!(last(&[]), None);
        assert_eq!(
            last(&[logged(Some(90))]),
            Some((CatalogChoice::BinDays(None), logged(Some(90))))
        );
        assert_eq!(
            last(&[logged(Some(90)), logged(Some(30)), logged(None)]),
            Some((logged(Some(30)).choice, logged(None)))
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
