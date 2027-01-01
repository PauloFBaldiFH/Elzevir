// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff operations. Filesystem handles and SQLite transactions stay behind this port.
use super::{
    Deposit, DepositId, DigitalCollectionId, Download, Embargo, EmbargoWords, FileDescription,
    FileId, InstanceId, Licence, Operator, Playing, Result, TermsMark, TextOf, Upload,
    UploadReceipt, VersionRef,
};
use std::io::Read;

/// Catalogue title and deposit linked to an existing instance, independent of publication.
pub struct DeskInstance {
    /// Display title for checking the target before editing.
    pub title: String,
    /// Deposit in any state.
    pub deposit: Option<DepositId>,
}

/// Staff view of one deposit, including current heads and last sequence numbers.
pub struct DeskView {
    /// Metadata for the authorized operator.
    pub deposit: Deposit,
    /// Display title of the linked catalogue instance.
    pub title: String,
    /// Current visibility of the instance in the public catalogue.
    pub opac_visible: bool,
    /// Whether the Instance is described as `bf:Print`, so its files are a digital copy of a
    /// printed edition (stage 5, item 18).
    pub print: bool,
    /// Linked collections and matching choices for association.
    pub collections: Vec<(DigitalCollectionId, String)>,
    /// Every version of every file, by file and then newest first, withdrawn ones
    /// included, for the deposit screen's history tables (stage 5, item 19).
    pub versions: Vec<DeskVersion>,
}

/// One row of a file's version history on the deposit screen.
pub struct DeskVersion {
    /// The file it belongs to.
    pub file: FileId,
    /// Its sequence number within the file.
    pub seq: u64,
    /// The file name it was uploaded with.
    pub display_name: String,
    /// Its media type.
    pub media_type: String,
    /// Its size in bytes.
    pub bytes: u64,
    /// When it was uploaded, in seconds since the Unix epoch.
    pub at: i64,
    /// Who uploaded it; `StaffId(0)` is the offline command line.
    pub actor: crate::staff::StaffId,
    /// The uploader's login, while the account exists.
    pub login: Option<String>,
    /// Whether it was withdrawn.
    pub withdrawn: bool,
}

/// Editor intent. Publication resolves and verifies the current primary server-side.
pub enum DeskEdit {
    /// New logical file.
    File(FileDescription),
    /// Create a collection independently of its membership.
    Collection(DigitalCollectionId, String),
    /// Associate an existing collection.
    Join(DigitalCollectionId),
    /// Publish the deposit.
    Publish,
    /// Withdraw the whole deposit.
    Withdraw,
    /// Withdraw an exact version, optionally with its deposit.
    Retire(FileId, u64, bool),
    /// Move a file one place among the files of its role.
    Move(FileId, super::Step),
    /// Say that a file is the text of a recording, or no longer is.
    Text(FileId, Option<TextOf>),
    /// Set or change the embargo that was read, on this day of the library.
    SetEmbargo(Embargo, jiff::civil::Date, TermsMark),
    /// Lift the embargo that was read before its day, and why.
    LiftEmbargo(EmbargoWords, TermsMark),
    /// Set the licence in place of the one read, or take it away; the second says that the operator read what it
    /// means for a published deposit.
    Licence(Option<Licence>, bool, TermsMark),
}

/// Operations available to authenticated cataloguers.
pub trait RepositoryDesk: Send + Sync {
    /// # Errors
    /// Unknown instance or failed read.
    fn find(&self, actor: Operator, instance: InstanceId) -> Result<DeskInstance>;
    /// # Errors
    /// Duplicate draft, unknown instance or writer failure.
    fn draft(&self, actor: Operator, id: DepositId, instance: InstanceId) -> Result<()>;
    /// # Errors
    /// Unknown deposit or failed read.
    fn view(&self, actor: Operator, id: DepositId, filter: &str) -> Result<DeskView>;
    /// # Errors
    /// Invalid transition, metadata or storage failure.
    fn change(&self, actor: Operator, id: DepositId, edit: DeskEdit) -> Result<()>;
    /// # Errors
    /// Interrupted input, failed installation, conflict or writer failure.
    fn upload(
        &self,
        actor: Operator,
        upload: Upload,
        bytes: &mut dyn Read,
    ) -> Result<UploadReceipt>;
    /// # Errors
    /// Missing version, damaged bytes or failed audit.
    fn download(&self, actor: Operator, version: VersionRef) -> Result<Download>;
    /// Open a recording to be sent in pieces; only the request that `starts` it is audited.
    ///
    /// # Errors
    /// Missing version, a file no browser plays, damaged bytes or failed audit.
    fn play(&self, actor: Operator, version: VersionRef, starts: bool) -> Result<Playing>;
}
