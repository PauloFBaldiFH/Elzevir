// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    DepositId, DepositState, DigitalCollectionId, Embargo, EmbargoWords, FileAccess, FileId,
    FileRole, InstanceId, Licence, ObjectInfo, Operator, RepositoryError, Result, Showing,
    TermsMark, TextKind, TextOf, Upload, UploadReceipt, VersionRef, shown_inline,
};
use jiff::civil::Date;
use std::collections::{BTreeMap, BTreeSet};

/// Editorial file description. Access applies to the logical link, even after deduplication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDescription {
    /// Stable identity.
    pub id: FileId,
    /// User-facing label.
    pub label: String,
    /// Function within the deposit.
    pub role: FileRole,
    /// Read policy.
    pub access: FileAccess,
}
/// File head; old versions are fetched individually.
#[derive(Clone, Debug)]
pub struct FileHead {
    /// Editorial description.
    pub description: FileDescription,
    /// Highest committed sequence, retained on withdrawal.
    pub last_seq: u64,
    /// Version currently designated by the operator.
    pub current: Option<UploadReceipt>,
    /// Its place among the deposit's files of the same role, from 0; files added before
    /// positions could be edited share 0 and fall back to their labels.
    pub position: u32,
    /// The recording it is the captions or the transcript of.
    pub text_of: Option<TextOf>,
}

impl FileHead {
    /// Where it is listed: by role (primary, supplements, administrative files, labels),
    /// then position, then label (stage 5, item 9). The identifier breaks the last tie.
    #[must_use]
    pub fn rank(&self) -> (u8, u32, &str, FileId) {
        (
            role_rank(self.description.role),
            self.position,
            &self.description.label,
            self.description.id,
        )
    }
}

/// The order of the roles in every list of a deposit's files.
pub(super) const fn role_rank(role: FileRole) -> u8 {
    match role {
        FileRole::Primary => 0,
        FileRole::Supplement => 1,
        FileRole::Administrative => 2,
        FileRole::Label => 3,
    }
}

/// Which way a file moves among the files of its role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// One place towards the start.
    Earlier,
    /// One place towards the end.
    Later,
}
/// Metadata snapshot for a single deposit; never includes object bytes or historical versions.
#[derive(Clone, Debug)]
pub struct Deposit {
    /// Stable public identity.
    pub id: DepositId,
    /// Catalog instance, independent of collection membership.
    pub instance: InstanceId,
    /// Publication state.
    pub state: DepositState,
    /// Until when it does not reach the public.
    pub embargo: Option<Embargo>,
    /// What the author lets others do with it.
    pub licence: Option<Licence>,
    /// Collection memberships.
    pub collections: BTreeSet<DigitalCollectionId>,
    /// Logical files.
    pub files: BTreeMap<FileId, FileHead>,
}
/// Atomic editorial command for the metadata writer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Add a reference to an existing digital collection.
    Join(DigitalCollectionId),
    /// Create a logical file.
    AddFile(FileDescription),
    /// Publish conditional on the exact principal version verified by the object store.
    Publish(VersionRef),
    /// Withdraw a published deposit.
    Withdraw,
    /// Retire the exact version; optionally withdraw the deposit in the same commit.
    Retire(VersionRef, bool),
    /// Move a file one place among the files of its role (stage 5, item 19).
    Move(FileId, Step),
    /// Say that a file is the text of a recording, or no longer is.
    Accompany(FileId, Option<TextOf>),
    /// Set or change the embargo (academic-output.md, section 2), when it is still the one that
    /// was read; `None` for who decides over whatever there is.
    SetEmbargo(Embargo, Option<TermsMark>),
    /// Lift the embargo before its day, and why. The deposit stays as it is.
    LiftEmbargo(EmbargoWords, TermsMark),
    /// End the embargo of `last_day`, which is past.
    EndEmbargo {
        /// The last day that was read, against a change meanwhile.
        last_day: Date,
        /// The main file to publish it with, already verified; `None` when there is none.
        primary: Option<VersionRef>,
    },
    /// Set the licence, or take it away, when it is still the one that was read.
    Licence(Option<Licence>, TermsMark),
}

impl Deposit {
    /// Construct after validating the instance and both uniqueness constraints.
    #[must_use]
    pub fn draft(id: DepositId, instance: InstanceId) -> Self {
        Self {
            id,
            instance,
            state: DepositState::Draft,
            embargo: None,
            licence: None,
            collections: BTreeSet::new(),
            files: BTreeMap::new(),
        }
    }

    /// What a form that read the embargo sends back, to change that one and no other.
    #[must_use]
    pub fn embargo_mark(&self) -> TermsMark {
        TermsMark::of_embargo(self.embargo.as_ref())
    }

    /// What a form that read the licence sends back.
    #[must_use]
    pub fn licence_mark(&self) -> TermsMark {
        TermsMark::from(self.licence.map_or("", Licence::code).to_owned())
    }

    /// # Errors
    /// Publication requires a current, public primary file.
    pub fn primary(&self) -> Result<&UploadReceipt> {
        self.files
            .values()
            .find(|f| {
                f.description.role == FileRole::Primary
                    && f.description.access == FileAccess::Public
            })
            .and_then(|f| f.current.as_ref())
            .ok_or(RepositoryError::InvalidState)
    }

    /// Apply inside the writer transaction. Returns whether the index projection changed:
    /// the public one, or the deposit state the staff filter on.
    /// The adapter checks collection existence, persists version withdrawals and appends audit and effects.
    ///
    /// # Errors
    /// Invalid transition, unknown file or stale principal.
    pub fn apply(&mut self, edit: &Edit, opac_visible: bool) -> Result<bool> {
        let public = opac_visible && self.state == DepositState::Published;
        match edit {
            Edit::Join(id) => Ok(self.collections.insert(*id) && public),
            Edit::AddFile(description) => {
                if description.label.trim().is_empty()
                    || description.role == FileRole::Administrative
                        && description.access != FileAccess::Staff
                    || description.role == FileRole::Primary
                        && self
                            .files
                            .values()
                            .any(|f| f.description.role == FileRole::Primary)
                    || self.files.contains_key(&description.id)
                {
                    return Err(RepositoryError::InvalidState);
                }
                let position = self.next_position(description.role);
                self.files.insert(
                    description.id,
                    FileHead {
                        description: description.clone(),
                        last_seq: 0,
                        current: None,
                        position,
                        text_of: None,
                    },
                );
                Ok(false)
            }
            Edit::Move(file, step) => {
                self.move_file(*file, *step)?;
                // Neither the index nor any cached page holds the order of the files.
                Ok(false)
            }
            Edit::Accompany(file, text) => {
                self.accompany(*file, *text)?;
                // The index does not hold which file is the text of which.
                Ok(false)
            }
            Edit::Publish(expected) => {
                if self.embargo.is_some() {
                    return Err(RepositoryError::Embargoed);
                }
                if !opac_visible || self.state == DepositState::Published {
                    return Err(RepositoryError::InvalidState);
                }
                if self.primary()?.version != *expected {
                    return Err(RepositoryError::VersionConflict);
                }
                self.state = DepositState::Published;
                Ok(true)
            }
            Edit::SetEmbargo(embargo, read) => {
                self.set_embargo(embargo, read.as_ref())?;
                Ok(true)
            }
            Edit::LiftEmbargo(_, read) => {
                self.lift_embargo(read)?;
                Ok(true)
            }
            Edit::EndEmbargo { last_day, primary } => {
                self.end_embargo(*last_day, *primary, opac_visible)?;
                Ok(true)
            }
            Edit::Licence(licence, read) => {
                if *read != self.licence_mark() {
                    return Err(RepositoryError::TermsConflict);
                }
                self.licence = *licence;
                Ok(public)
            }
            Edit::Withdraw => {
                if self.state != DepositState::Published {
                    return Err(RepositoryError::InvalidState);
                }
                self.state = DepositState::Withdrawn;
                // The staff's index keeps every state, hidden Instances included.
                Ok(true)
            }
            Edit::Retire(version, withdraw) => {
                let file = self
                    .files
                    .get_mut(&version.file)
                    .ok_or(RepositoryError::NotVisible)?;
                if version.deposit != self.id || version.seq == 0 || version.seq > file.last_seq {
                    return Err(RepositoryError::NotVisible);
                }
                let current = file.current.as_ref().is_some_and(|r| r.version == *version);
                let needs_withdrawal = current
                    && file.description.role == FileRole::Primary
                    && self.state == DepositState::Published;
                if *withdraw != needs_withdrawal {
                    return Err(RepositoryError::InvalidState);
                }
                if *withdraw {
                    self.state = DepositState::Withdrawn;
                }
                if current {
                    file.current = None;
                }
                Ok(*withdraw || current && public && file.description.access == FileAccess::Public)
            }
        }
    }

    /// Ties a text to its recording. Only a supplement is a text, a text has no text of its
    /// own, and captions are of the one format every browser reads.
    fn accompany(&mut self, file: FileId, text: Option<TextOf>) -> Result<()> {
        if let Some(TextOf { recording, kind }) = text {
            let of = self
                .files
                .get(&recording)
                .ok_or(RepositoryError::NotVisible)?;
            let has_texts = self
                .files
                .values()
                .any(|head| head.text_of.is_some_and(|text| text.recording == file));
            if recording == file || of.text_of.is_some() || has_texts {
                return Err(RepositoryError::InvalidState);
            }
            let head = self.files.get(&file).ok_or(RepositoryError::NotVisible)?;
            if head.description.role != FileRole::Supplement {
                return Err(RepositoryError::InvalidState);
            }
            if kind == TextKind::Captions
                && (head.current.as_ref()).is_some_and(|sent| !are_captions(&sent.upload))
            {
                return Err(RepositoryError::NotCaptions);
            }
        }
        let head = self
            .files
            .get_mut(&file)
            .ok_or(RepositoryError::NotVisible)?;
        head.text_of = text;
        Ok(())
    }

    /// Puts the deposit under `embargo`, when the one there is is still the one `read`.
    fn set_embargo(&mut self, embargo: &Embargo, read: Option<&TermsMark>) -> Result<()> {
        if self.state == DepositState::Published {
            return Err(RepositoryError::EmbargoOnPublished);
        }
        if read.is_some_and(|read| *read != self.embargo_mark()) {
            return Err(RepositoryError::TermsConflict);
        }
        self.embargo = Some(embargo.clone());
        Ok(())
    }

    /// Takes the embargo away, when it is still the one `read`.
    fn lift_embargo(&mut self, read: &TermsMark) -> Result<()> {
        if self.embargo.is_none() {
            return Err(RepositoryError::InvalidState);
        }
        if *read != self.embargo_mark() {
            return Err(RepositoryError::TermsConflict);
        }
        self.embargo = None;
        Ok(())
    }

    /// Ends the embargo whose last day was `last_day`, and publishes the deposit when `primary`
    /// is still its main file.
    fn end_embargo(
        &mut self,
        last_day: Date,
        primary: Option<VersionRef>,
        opac_visible: bool,
    ) -> Result<()> {
        let embargo = self.embargo.take().ok_or(RepositoryError::InvalidState)?;
        if embargo.last_day != last_day {
            return Err(RepositoryError::Embargoed);
        }
        let current = self.primary().ok().map(|file| file.version);
        if opac_visible && primary.is_some() && primary == current {
            self.state = DepositState::Published;
        }
        Ok(())
    }

    /// The position a new file of `role` takes: after the last file of that role.
    fn next_position(&self, role: FileRole) -> u32 {
        self.files
            .values()
            .filter(|f| f.description.role == role)
            .map(|f| f.position.saturating_add(1))
            .max()
            .unwrap_or(0)
    }

    /// The files of `role` in their listed order.
    #[must_use]
    pub fn of_role(&self, role: FileRole) -> Vec<FileId> {
        let mut heads: Vec<&FileHead> = self
            .files
            .values()
            .filter(|f| f.description.role == role)
            .collect();
        heads.sort_by(|a, b| a.rank().cmp(&b.rank()));
        heads.iter().map(|f| f.description.id).collect()
    }

    /// Swaps a file with its neighbour among the files of its role, then numbers that
    /// role's files from 0, so files that shared a position keep their listed order.
    fn move_file(&mut self, file: FileId, step: Step) -> Result<()> {
        let role = self
            .files
            .get(&file)
            .ok_or(RepositoryError::NotVisible)?
            .description
            .role;
        let mut group = self.of_role(role);
        let at = group
            .iter()
            .position(|id| *id == file)
            .ok_or(RepositoryError::NotVisible)?;
        let to = match step {
            Step::Earlier => at.checked_sub(1),
            Step::Later => Some(at + 1).filter(|to| *to < group.len()),
        }
        .ok_or(RepositoryError::InvalidState)?;
        group.swap(at, to);
        for (position, id) in group.iter().enumerate() {
            if let Some(head) = self.files.get_mut(id) {
                head.position =
                    u32::try_from(position).map_err(|_| RepositoryError::InvalidState)?;
            }
        }
        Ok(())
    }

    /// Advance a file head in the same transaction as recording the immutable receipt.
    /// The writer resolves an existing operation key before calling this function.
    ///
    /// # Errors
    /// Invalid metadata, stale revision, or unknown destination.
    pub fn attach(
        &mut self,
        upload: Upload,
        object: ObjectInfo,
        actor: Operator,
        at: i64,
    ) -> Result<UploadReceipt> {
        if self.id != upload.deposit {
            return Err(RepositoryError::NotVisible);
        }
        if object.bytes == 0
            || upload.display_name.trim().is_empty()
            || upload.media_type.trim().is_empty()
        {
            return Err(RepositoryError::InvalidState);
        }
        let file = self
            .files
            .get_mut(&upload.file)
            .ok_or(RepositoryError::NotVisible)?;
        if file.current.as_ref().map(|r| r.version.seq) != upload.expected_current_seq {
            return Err(RepositoryError::VersionConflict);
        }
        if file
            .text_of
            .is_some_and(|text| text.kind == TextKind::Captions)
            && !are_captions(&upload)
        {
            return Err(RepositoryError::NotCaptions);
        }
        let seq = file
            .last_seq
            .checked_add(1)
            .ok_or(RepositoryError::InvalidState)?;
        let version = VersionRef {
            deposit: self.id,
            file: upload.file,
            seq,
        };
        let receipt = UploadReceipt {
            version,
            object,
            upload,
            actor: actor.id(),
            at,
        };
        file.last_seq = seq;
        file.current = Some(receipt.clone());
        Ok(receipt)
    }
}

/// Whether a version is captions a player reads.
fn are_captions(upload: &Upload) -> bool {
    shown_inline(&upload.media_type, &upload.display_name)
        .is_some_and(|(_, showing)| showing == Showing::Captions)
}
