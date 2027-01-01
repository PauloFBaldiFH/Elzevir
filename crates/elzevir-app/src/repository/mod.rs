// SPDX-License-Identifier: GPL-3.0-or-later
//! Institutional repository. Metadata commits and immutable object installation have
//! distinct durability boundaries. A failed metadata commit may leave a collectable object.
mod command;
pub use command::{RepositoryAction, RepositoryCommand};
mod deposit;
mod desk;
pub use desk::{DeskEdit, DeskInstance, DeskVersion, DeskView, RepositoryDesk};
mod discovery;
pub use discovery::{DiscoveryReader, PublishedDeposit};
mod embargo;
pub use embargo::{Embargo, EmbargoReason, EmbargoWords, Licence, MAX_WORDS, TermsMark};
mod playing;
pub use playing::{Playing, Seekable, Showing, TextKind, TextOf, plays_by_name, shown_inline};
mod public;
pub use public::PublicRepository;
mod types;

pub use deposit::*;
pub use elzevir_domain::catalog::InstanceId;
use jiff::civil::Date;
use std::collections::BTreeMap;
use std::io::Read;
pub use types::*;

/// Time supplied by the host, in UTC seconds.
pub trait Clock {
    /// Current instant.
    fn now(&self) -> i64;
}

/// Consistent institution-scoped metadata reads.
pub trait RepositoryRead {
    /// Deposit and current OPAC visibility from a single snapshot.
    ///
    /// # Errors
    /// Unknown deposit or read failure.
    fn snapshot(&self, id: DepositId) -> Result<(Deposit, bool)>;
    /// Exact immutable receipt including historical and retired versions.
    ///
    /// # Errors
    /// Unknown address or read failure.
    fn receipt(&self, version: VersionRef) -> Result<UploadReceipt>;
    /// All retained references to an object for a staff integrity report.
    ///
    /// # Errors
    /// Read failure.
    fn references(&self, hash: ObjectHash) -> Result<Vec<VersionRef>>;
    /// Check for a deposit in any state. The eventual deletion must repeat the guard atomically.
    ///
    /// # Errors
    /// `InstanceHasDeposit` for a linked instance; `InstanceNotFound` for an unknown one.
    fn ensure_deletable(&self, instance: InstanceId) -> Result<()>;
}

/// Each call is one audited writer command; effects are committed with metadata.
pub trait RepositoryWrite {
    /// # Errors
    /// Unknown instance or duplicate deposit/identity.
    fn create_draft(
        &self,
        actor: Operator,
        at: i64,
        id: DepositId,
        instance: InstanceId,
    ) -> Result<()>;
    /// Apply the transition to current metadata, with current OPAC visibility.
    ///
    /// # Errors
    /// Invalid membership, version, publication or withdrawal.
    fn edit(&self, actor: Operator, at: i64, id: DepositId, edit: Edit) -> Result<()>;
    /// Record staff retrieval of an exact revision, including the trusted actor.
    ///
    /// # Errors
    /// Audit write failure; a failed audit must prevent delivery.
    fn audit_download(&self, actor: Operator, at: i64, version: VersionRef) -> Result<()>;
    /// Resolve idempotency first; then compare the head, insert the version, move the
    /// head, audit and enqueue reindexing for visible public files. Reply after commit.
    ///
    /// # Errors
    /// Key or revision conflict, commit failure, or lost acknowledgement.
    fn commit_version(
        &self,
        actor: Operator,
        at: i64,
        upload: Upload,
        object: ObjectInfo,
    ) -> Result<UploadReceipt>;
}

/// Installation guard. Holding it prevents maintenance until the metadata commit completes.
pub trait InstalledObject {
    /// Verified content address and size.
    fn info(&self) -> ObjectInfo;
}

/// Streaming byte storage scoped to the current institution.
pub trait ObjectStore {
    /// Installation keeps the upload reservation alive.
    type Installed: InstalledObject;
    /// # Errors
    /// Busy, interrupted, too large, out of space, hash mismatch or damaged existing object.
    fn install(
        &self,
        source: &mut dyn Read,
        expected: Option<ObjectHash>,
        now: i64,
    ) -> Result<Self::Installed>;
    /// Latest known integrity, without buffering the file for a listing.
    fn integrity(&self, object: ObjectInfo) -> Integrity;
    /// # Errors
    /// Missing or damaged bytes; a successful reader pins the object until dropped.
    fn open(&self, object: ObjectInfo) -> Result<Box<dyn Read + Send>>;
    /// Open an object whose pieces are read in any order. Its hash is checked on the first
    /// opening, and again when the stored file changes, not on every piece.
    ///
    /// # Errors
    /// Missing or damaged object.
    fn open_to_play(&self, object: ObjectInfo) -> Result<Box<dyn Seekable>>;
}
/// Public or staff page projection. Internal upload parameters are never rendered.
#[derive(Debug)]
pub struct DepositPage {
    /// Stable identity.
    pub id: DepositId,
    /// Catalog link.
    pub instance: InstanceId,
    /// Editorial state.
    pub state: DepositState,
    /// What the author lets others do with it.
    pub licence: Option<Licence>,
    /// Digital collection links.
    pub collections: Vec<DigitalCollectionId>,
    /// Authorized file descriptions with current version, when present: the primary file
    /// first, then supplements, then the rest, each group by label (stage 5, item 9).
    pub files: Vec<(FileDescription, Option<CurrentVersion>)>,
    /// Which of the files are captions or transcripts, and of which recording.
    pub texts: BTreeMap<FileId, TextOf>,
}
/// What a page shows of a file's current version; never the storage path or uploader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentVersion {
    /// The exact version.
    pub version: VersionRef,
    /// The name it was uploaded with.
    pub name: String,
    /// Its validated media type.
    pub media_type: String,
    /// Its size in bytes.
    pub bytes: u64,
}
/// Authorized stream and presentation metadata, independent of filesystem paths.
pub struct Download {
    /// Version served.
    pub version: VersionRef,
    /// Name for presentation.
    pub name: String,
    /// Media type.
    pub media_type: String,
    /// Size in bytes.
    pub bytes: u64,
    /// Read guard, valid until the transfer ends.
    pub reader: Box<dyn Read + Send>,
}
/// Composition of the institution's metadata, bytes and clock.
pub struct Repository<M, O, C> {
    /// Read/write ports of the same institution.
    pub metadata: M,
    /// Object port.
    pub objects: O,
    /// Injected clock.
    pub clock: C,
}

impl<M: RepositoryRead + RepositoryWrite, O: ObjectStore, C: Clock> Repository<M, O, C> {
    /// # Errors
    /// A draft needs an existing, unbound instance and a fresh public ID.
    pub fn create_draft(&self, actor: Operator, id: DepositId, instance: InstanceId) -> Result<()> {
        self.metadata
            .create_draft(actor, self.clock.now(), id, instance)
    }
    /// # Errors
    /// Collection or deposit missing.
    pub fn associate_collection(
        &self,
        actor: Operator,
        id: DepositId,
        collection: DigitalCollectionId,
    ) -> Result<()> {
        self.metadata
            .edit(actor, self.clock.now(), id, Edit::Join(collection))
    }
    /// Moves a file one place among the files of its role (stage 5, item 19).
    ///
    /// # Errors
    /// Unknown file, or a file already first or last of its role.
    pub fn move_file(
        &self,
        actor: Operator,
        id: DepositId,
        file: FileId,
        step: Step,
    ) -> Result<()> {
        self.metadata
            .edit(actor, self.clock.now(), id, Edit::Move(file, step))
    }
    /// Says that a file is the captions or the transcript of a recording of the deposit, or
    /// no longer is.
    ///
    /// # Errors
    /// Unknown files, a file that cannot be the text of the other, or captions that no
    /// player reads.
    pub fn accompany(
        &self,
        actor: Operator,
        id: DepositId,
        file: FileId,
        text: Option<TextOf>,
    ) -> Result<()> {
        self.metadata
            .edit(actor, self.clock.now(), id, Edit::Accompany(file, text))
    }
    /// # Errors
    /// Duplicate primary or invalid access policy.
    pub fn add_file(&self, actor: Operator, id: DepositId, file: FileDescription) -> Result<()> {
        self.metadata
            .edit(actor, self.clock.now(), id, Edit::AddFile(file))
    }
    /// # Errors
    /// Stream installation or atomic version commit failed. Retry an unknown outcome with the same key.
    pub fn upload(
        &self,
        actor: Operator,
        upload: Upload,
        source: &mut dyn Read,
        expected_hash: Option<ObjectHash>,
    ) -> Result<UploadReceipt> {
        let pending = self
            .objects
            .install(source, expected_hash, self.clock.now())?;
        self.metadata
            .commit_version(actor, self.clock.now(), upload, pending.info())
    }
    /// # Errors
    /// Hidden instance, missing principal, unhealthy object or changed principal revision.
    pub fn publish(&self, actor: Operator, id: DepositId) -> Result<()> {
        let (deposit, visible) = self.metadata.snapshot(id)?;
        if deposit.embargo.is_some() {
            return Err(RepositoryError::Embargoed);
        }
        if !visible {
            return Err(RepositoryError::InvalidState);
        }
        let primary = deposit.primary()?;
        let _guard = self.objects.open(primary.object)?;
        self.metadata
            .edit(actor, self.clock.now(), id, Edit::Publish(primary.version))
    }
    /// Sets or changes the embargo of a deposit (academic-output.md, items 1 and 6); `today` is
    /// the day in the time zone of the library.
    ///
    /// # Errors
    /// A last day that is past, a published deposit, or an embargo that is not the one `read`.
    pub fn set_embargo(
        &self,
        actor: Operator,
        id: DepositId,
        (embargo, today): (Embargo, Date),
        read: TermsMark,
    ) -> Result<()> {
        if embargo.is_over(today) {
            return Err(RepositoryError::EmbargoPast);
        }
        self.metadata.edit(
            actor,
            self.clock.now(),
            id,
            Edit::SetEmbargo(embargo, Some(read)),
        )
    }
    /// Lifts the embargo of a deposit before its day, saying why. The deposit stays a draft.
    ///
    /// # Errors
    /// A deposit with no embargo, or with one that is not the one `read`.
    pub fn lift_embargo(
        &self,
        actor: Operator,
        id: DepositId,
        why: EmbargoWords,
        read: TermsMark,
    ) -> Result<()> {
        self.metadata
            .edit(actor, self.clock.now(), id, Edit::LiftEmbargo(why, read))
    }
    /// Sets the licence of a deposit, or takes it away (item 12).
    ///
    /// # Errors
    /// A published deposit without `confirmed`, a licence that is not the one `read`, unknown
    /// deposit or writer failure.
    pub fn set_licence(
        &self,
        actor: Operator,
        id: DepositId,
        (licence, confirmed): (Option<Licence>, bool),
        read: TermsMark,
    ) -> Result<()> {
        let (deposit, _) = self.metadata.snapshot(id)?;
        if deposit.state == DepositState::Published && !confirmed {
            return Err(RepositoryError::LicenceToConfirm);
        }
        self.metadata
            .edit(actor, self.clock.now(), id, Edit::Licence(licence, read))
    }
    /// # Errors
    /// Deposit is not published.
    pub fn withdraw(&self, actor: Operator, id: DepositId) -> Result<()> {
        self.metadata
            .edit(actor, self.clock.now(), id, Edit::Withdraw)
    }
    /// # Errors
    /// A current public principal requires simultaneous deposit withdrawal.
    pub fn withdraw_version(
        &self,
        actor: Operator,
        version: VersionRef,
        withdraw_deposit: bool,
    ) -> Result<()> {
        self.metadata.edit(
            actor,
            self.clock.now(),
            version.deposit,
            Edit::Retire(version, withdraw_deposit),
        )
    }

    /// # Errors
    /// Hidden, unknown, or withdrawn public page.
    pub fn page(&self, id: DepositId, audience: ReadAudience) -> Result<DepositPage> {
        let (deposit, visible) = self.metadata.snapshot(id)?;
        if audience == ReadAudience::Public {
            deposit.public_page(visible, |info| {
                self.objects.integrity(info) == Integrity::Ok
            })
        } else {
            Ok(deposit.into_page())
        }
    }
    /// Open the current version or a specific sequence; every opening, including a
    /// future HEAD/range request, goes through the same metadata authorization.
    ///
    /// # Errors
    /// Concealed or absent link, or an authorized version with unavailable bytes.
    pub fn download(
        &self,
        deposit: DepositId,
        file: FileId,
        seq: Option<u64>,
        audience: ReadAudience,
    ) -> Result<Download> {
        let (snapshot, visible) = self.metadata.snapshot(deposit)?;
        let ReadAudience::Staff(actor) = audience else {
            return snapshot.public_download(visible, file, seq, |info| self.objects.open(info));
        };
        let head = snapshot
            .files
            .get(&file)
            .ok_or(RepositoryError::NotVisible)?;
        let receipt = if let Some(seq) = seq {
            self.metadata.receipt(VersionRef { deposit, file, seq })?
        } else {
            head.current.clone().ok_or(RepositoryError::NotVisible)?
        };
        let reader = self.objects.open(receipt.object)?;
        self.metadata
            .audit_download(actor, self.clock.now(), receipt.version)?;
        Ok(Download::from_receipt(&receipt, reader))
    }
    /// Open a recording for the operator to play. A player asks for one recording many times,
    /// so only the request that `starts` it is audited.
    ///
    /// # Errors
    /// Unknown version, a file no browser plays, unavailable bytes or a failed audit.
    pub fn play(&self, actor: Operator, version: VersionRef, starts: bool) -> Result<Playing> {
        let receipt = self.metadata.receipt(version)?;
        let playing = Playing::from_receipt(&receipt, |info| self.objects.open_to_play(info))?;
        if starts {
            self.metadata
                .audit_download(actor, self.clock.now(), receipt.version)?;
        }
        Ok(playing)
    }
    /// Inspect health and all affected links with staff authorization.
    ///
    /// # Errors
    /// Unknown version or metadata read failure.
    pub fn diagnose(
        &self,
        _actor: Operator,
        version: VersionRef,
    ) -> Result<(Integrity, Vec<VersionRef>)> {
        let object = self.metadata.receipt(version)?.object;
        Ok((
            self.objects.integrity(object),
            self.metadata.references(object.hash)?,
        ))
    }
}

/// Ends an embargo whose last day is before `today`, and publishes the deposit when its main
/// file is sound and its record is not hidden for another reason (academic-output.md, items 4
/// and 5). `open` gives the bytes of a sound object, held until the writer answered. Whether
/// the deposit was published.
///
/// # Errors
/// An embargo that goes on or that is no longer there, or a writer failure.
pub fn end_embargo<M: RepositoryRead + RepositoryWrite, G>(
    metadata: &M,
    open: impl FnOnce(ObjectInfo) -> Option<G>,
    (actor, at): (Operator, i64),
    id: DepositId,
    today: Date,
) -> Result<bool> {
    let (deposit, _) = metadata.snapshot(id)?;
    let embargo = deposit
        .embargo
        .as_ref()
        .ok_or(RepositoryError::InvalidState)?;
    if !embargo.is_over(today) {
        return Err(RepositoryError::Embargoed);
    }
    let last_day = embargo.last_day;
    let file = deposit.primary().ok();
    let held = file.and_then(|file| open(file.object));
    let primary = file.filter(|_| held.is_some()).map(|file| file.version);
    metadata.edit(actor, at, id, Edit::EndEmbargo { last_day, primary })?;
    Ok(metadata.snapshot(id)?.0.state == DepositState::Published)
}

#[cfg(test)]
mod memory;
#[cfg(test)]
mod tests;
