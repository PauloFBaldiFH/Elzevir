// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library subscribes to and does not keep: agreements, platforms, and packages
//! (docs/specs/acquisitions/electronic-resources.md, ADR 0044).

pub mod access;
pub mod agreements;
pub mod costs;
pub mod packages;
pub mod platforms;
pub mod title_search;
pub mod titles;
pub mod usage;

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::agreement::AgreementWarning;
use elzevir_domain::catalog::InstanceId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::staff::{Permission, StaffId};
use access::HeldTitle;
use agreements::{
    Agreement, AgreementCommand, AgreementId, AgreementPage, AgreementQuery, AgreementRefusal,
    RelatedAgreement,
};
use costs::{CostCommand, CostRefusal, PackageCost};
use packages::{Package, PackageCommand, PackageId, PackagePage, PackageQuery, PackageRefusal};
use platforms::{Platform, PlatformCommand, PlatformId, PlatformPage, PlatformRefusal};
use titles::{
    ListSample, LoadedList, PackageTitle, TitleCommand, TitleCounts, TitleId, TitlePage,
    TitleQuery, TitlesDone, TitlesRefusal,
};

use usage::{
    UsageCommand, UsageCommandRefusal, UsageDone, UsageLoad, UsagePage, UsageQuery, UsageYear,
    UsedTitleId, UsedTitleSheet,
};

/// Lines on one page of a list.
pub const PAGE_SIZE: usize = 50;

/// Most characters of a name, as Koha's columns.
pub const MAX_NAME_CHARS: usize = 255;
/// Most characters of a description or of a note about the whole.
pub const MAX_TEXT_CHARS: usize = 4_000;
/// Most characters of a note about one line.
pub const MAX_NOTE_CHARS: usize = 1_000;
/// Most characters of an address on the web.
pub const MAX_ADDRESS_CHARS: usize = 2_000;

/// A change of the online collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnlineCommand {
    /// Of an agreement (section 3).
    Agreement(AgreementCommand),
    /// Of a platform (section 4).
    Platform(PlatformCommand),
    /// Of a package (section 5).
    Package(PackageCommand),
    /// Of the list of titles of a package (section 7).
    Titles(TitleCommand),
    /// Of the usage of a platform (section 9).
    Usage(UsageCommand),
    /// Of what pays for a package (section 10).
    Cost(CostCommand),
    /// Tells the search of these records, which can be read on the day and could not, or the
    /// other way about (item 41).
    Refresh {
        /// The day at the library.
        today: Date,
        /// Up to [`titles::SLICE`] records.
        instances: Vec<InstanceId>,
    },
}

impl OnlineCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Agreement(command) => command.kind(),
            Self::Platform(command) => command.kind(),
            Self::Package(command) => command.kind(),
            Self::Titles(command) => command.kind(),
            Self::Usage(command) => command.kind(),
            Self::Cost(command) => command.kind(),
            Self::Refresh { .. } => "online.refresh",
        }
    }

    /// The permission it needs (item 3).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Agreement(_) => Permission::OnlineAgreements,
            Self::Platform(_)
            | Self::Package(_)
            | Self::Titles(_)
            | Self::Usage(_)
            | Self::Cost(_)
            | Self::Refresh { .. } => Permission::OnlinePackages,
        }
    }
}

/// What a command changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnlineOutput {
    /// An agreement.
    Agreement(AgreementId),
    /// A platform.
    Platform(PlatformId),
    /// A package.
    Package(PackageId),
    /// The list of titles of a package.
    Titles(TitlesDone),
    /// The usage of a platform.
    Usage(UsageDone),
    /// What pays for this package.
    Cost(PackageId),
    /// How many records the search hears of.
    Refreshed(usize),
}

/// Why nothing was changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OnlineRefusal {
    /// Of an agreement.
    #[error(transparent)]
    Agreement(#[from] AgreementRefusal),
    /// Of a platform.
    #[error(transparent)]
    Platform(#[from] PlatformRefusal),
    /// Of a package.
    #[error(transparent)]
    Package(#[from] PackageRefusal),
    /// Of a list of titles.
    #[error(transparent)]
    Titles(#[from] TitlesRefusal),
    /// Of the usage of a platform.
    #[error(transparent)]
    Usage(#[from] UsageCommandRefusal),
    /// Of what pays for a package.
    #[error(transparent)]
    Cost(#[from] CostRefusal),
}

/// The online collection could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OnlineError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] OnlineRefusal),
    /// The account may not do it.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("the online collection is unavailable: {0}")]
    Unavailable(String),
}

/// A text that is not taken: longer than it may be, or with a character that is not text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("the {field:?} is over {most} characters or has a control character")]
pub struct BadText {
    /// Which text.
    pub field: TextField,
    /// The most characters it takes.
    pub most: usize,
}

/// A text of the online collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextField {
    /// The name.
    Name,
    /// The name patrons read.
    PublicName,
    /// The description.
    Description,
    /// The reason an agreement was closed.
    ClosedBecause,
    /// A note.
    Note,
    /// The address on the web.
    Address,
    /// Where the paper is.
    PaperAt,
}

/// `text` trimmed, with its line breaks as `\n`.
///
/// # Errors
/// [`BadText`] when it is over `most` characters, or has a control character other than the
/// line breaks of a description or note.
pub(crate) fn text(field: TextField, most: usize, text: &str) -> Result<String, BadText> {
    let text = text.trim().replace("\r\n", "\n");
    let lines = matches!(field, TextField::Description | TextField::Note);
    let odd = |c: char| c.is_control() && !(lines && c == '\n');
    if text.chars().count() > most || text.chars().any(odd) {
        return Err(BadText { field, most });
    }
    Ok(text)
}

/// Whether `address` is one that a page may link to; the empty text is not.
pub(crate) fn is_address(address: &str) -> bool {
    crate::description::is_link_address(address)
}

/// How much there is of each kind, for the home (item 2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OnlineCounts {
    /// Agreements.
    pub agreements: u64,
    /// Platforms.
    pub platforms: u64,
    /// Packages.
    pub packages: u64,
}

/// An agreement that warns of a date (item 13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarnedAgreement {
    /// Which.
    pub id: AgreementId,
    /// Its name.
    pub name: String,
    /// The name of its vendor.
    pub vendor: Option<String>,
    /// What it warns of.
    pub warning: AgreementWarning,
}

/// Port: the online collection. The store implements it.
pub trait OnlineCollection: Send + Sync {
    /// How much there is.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn counts(&self) -> Result<OnlineCounts, OnlineError>;

    /// What the active agreements warn of on `today`, soonest first, with `notice_days` of
    /// the library's choice (item 13).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn warned(&self, today: Date, notice_days: u16) -> Result<Vec<WarnedAgreement>, OnlineError>;

    /// The agreements that `query` asks for (item 15).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn agreements(&self, query: &AgreementQuery) -> Result<AgreementPage, OnlineError>;

    /// An agreement; `None` when there is none.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn agreement(&self, id: AgreementId) -> Result<Option<Agreement>, OnlineError>;

    /// The agreements that name `id` as related, with what each says (item 11).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn related_to(&self, id: AgreementId) -> Result<Vec<RelatedAgreement>, OnlineError>;

    /// The number and name of every agreement, by name, for a form to choose from.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn agreement_names(&self) -> Result<Vec<(AgreementId, String)>, OnlineError>;

    /// The page at `offset` of the platforms whose name or address has every word of
    /// `asked`: those in use first, then by name.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn platforms(&self, asked: &str, offset: usize) -> Result<PlatformPage, OnlineError>;

    /// A platform; `None` when there is none.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn platform(&self, id: PlatformId) -> Result<Option<Platform>, OnlineError>;

    /// The packages that `query` asks for (item 20).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn packages(&self, query: &PackageQuery) -> Result<PackagePage, OnlineError>;

    /// A package; `None` when there is none.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn package(&self, id: PackageId) -> Result<Option<Package>, OnlineError>;

    /// The titles of the package that `query` asks for (item 32).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn package_titles(
        &self,
        package: PackageId,
        query: &TitleQuery,
    ) -> Result<TitlePage, OnlineError>;

    /// How many titles the package has.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn title_counts(&self, package: PackageId) -> Result<TitleCounts, OnlineError>;

    /// A title of a package; `None` when there is none.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn package_title(&self, id: TitleId) -> Result<Option<PackageTitle>, OnlineError>;

    /// The Instances with the number of the title, to choose from (item 30).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn title_candidates(&self, id: TitleId) -> Result<Vec<(InstanceId, String)>, OnlineError>;

    /// The last file sent for the package.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn last_title_list(&self, package: PackageId) -> Result<Option<LoadedList>, OnlineError>;

    /// The first titles of each kind of a file that waits (item 26).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn title_list_sample(&self, list: &LoadedList) -> Result<ListSample, OnlineError>;

    /// The last report of usage sent for the platform and not discarded (item 47).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn last_usage_load(&self, platform: PlatformId) -> Result<Option<UsageLoad>, OnlineError>;

    /// The years there are of each report in use, the last year first (item 50).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn usage_years(&self, platform: PlatformId) -> Result<Vec<UsageYear>, OnlineError>;

    /// The usage that `query` asks for, the most used first (item 50).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn usage(&self, platform: PlatformId, query: &UsageQuery) -> Result<UsagePage, OnlineError>;

    /// A title of the usage with all of its months; `None` when there is none.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn used_title(&self, id: UsedTitleId) -> Result<Option<UsedTitleSheet>, OnlineError>;

    /// What was paid for the package and how much it was used (section 10); `None` when
    /// there is no such package.
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn package_cost(&self, id: PackageId) -> Result<Option<PackageCost>, OnlineError>;

    /// Every title of a package tied to `instance`, those that left too (section 8).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn held_titles(&self, instance: InstanceId) -> Result<Vec<HeldTitle>, OnlineError>;

    /// Those of `instances` with a title that somebody can read, as the search last heard
    /// (item 41).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn readable_now(&self, instances: &[InstanceId]) -> Result<BTreeSet<InstanceId>, OnlineError>;

    /// Those of `ids`, in that order, that have no record and whose package shows them in the
    /// public search (item 71).
    ///
    /// # Errors
    /// [`OnlineError::Unavailable`] when storage fails.
    fn loose_titles(&self, ids: &[TitleId]) -> Result<Vec<HeldTitle>, OnlineError>;

    /// Tells the search of every record that can be read on `today` and could not when it
    /// last heard of it, or the other way about, and says how many they were (item 41).
    /// Blocking: it goes through every title tied to a record, and writes only what turned.
    ///
    /// # Errors
    /// [`OnlineError::Busy`] or [`OnlineError::Unavailable`], with what was told until then
    /// already told.
    fn follow_access(&self, today: Date) -> Result<u64, OnlineError>;

    /// Applies `command` for the staff account `actor`. Blocking.
    ///
    /// # Errors
    /// Why it was refused, or that it could not be written.
    fn change_online(
        &self,
        actor: StaffId,
        command: OnlineCommand,
    ) -> Result<OnlineOutput, OnlineError>;
}
