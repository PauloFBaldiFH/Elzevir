// SPDX-License-Identifier: GPL-3.0-or-later
//! Public views shared by the offline pilot and the OPAC.
use super::{
    CurrentVersion, Deposit, DepositId, DepositPage, DepositState, Download, FileAccess, FileId,
    FileRole, InstanceId, ObjectInfo, Playing, RepositoryError, Result, Seekable, UploadReceipt,
    VersionRef,
};
use jiff::civil::Date;
use std::io::Read;

/// The public HTTP interface can only request an authorized view or exact version.
pub trait PublicRepository: super::DiscoveryReader {
    /// Public deposit link for a visible catalog record.
    ///
    /// # Errors
    /// Metadata unavailable.
    fn for_instance(&self, instance: InstanceId) -> Result<Option<DepositId>>;
    /// The day the work of a visible record opens, while an embargo that shows the record
    /// runs (academic-output.md, item 3).
    ///
    /// # Errors
    /// Metadata unavailable.
    fn opens_on(&self, instance: InstanceId) -> Result<Option<Date>>;
    /// # Errors
    /// Concealed, withdrawn or unavailable deposit.
    fn page(&self, deposit: DepositId) -> Result<DepositPage>;
    /// # Errors
    /// Concealed version or unavailable object.
    fn download(&self, version: VersionRef) -> Result<Download>;
    /// The recording of a version, to be sent in pieces.
    ///
    /// # Errors
    /// Concealed version, a file no browser plays, or unavailable object.
    fn play(&self, version: VersionRef) -> Result<Playing>;
}

impl Deposit {
    fn public_visibility(&self, visible: bool, page: bool) -> Result<()> {
        if !visible || self.state == DepositState::Draft {
            return Err(RepositoryError::NotVisible);
        }
        if self.state == DepositState::Withdrawn {
            return Err(if page {
                RepositoryError::Withdrawn
            } else {
                RepositoryError::NotVisible
            });
        }
        Ok(())
    }

    /// Project the published links of a single catalog snapshot.
    ///
    /// # Errors
    /// A hidden or withdrawn deposit.
    pub fn public_page(
        mut self,
        visible: bool,
        healthy: impl Fn(ObjectInfo) -> bool,
    ) -> Result<DepositPage> {
        self.public_visibility(visible, true)?;
        // Labels and administrative files are never listed (stage 5, item 9).
        self.files.retain(|_, head| {
            head.description.access == FileAccess::Public
                && matches!(
                    head.description.role,
                    FileRole::Primary | FileRole::Supplement
                )
                && head.current.as_ref().is_some_and(|r| healthy(r.object))
        });
        Ok(self.into_page())
    }

    pub(super) fn into_page(self) -> DepositPage {
        let mut heads: Vec<_> = self.files.into_values().collect();
        heads.sort_by(|a, b| a.rank().cmp(&b.rank()));
        let shown: Vec<FileId> = heads.iter().map(|head| head.description.id).collect();
        let texts = heads
            .iter()
            .filter_map(|head| Some((head.description.id, head.text_of?)))
            .filter(|(_, text)| shown.contains(&text.recording))
            .collect();
        let files = heads
            .into_iter()
            .map(|f| {
                let current = f.current.map(|receipt| CurrentVersion {
                    version: receipt.version,
                    name: receipt.upload.display_name,
                    media_type: receipt.upload.media_type,
                    bytes: receipt.object.bytes,
                });
                (f.description, current)
            })
            .collect();
        DepositPage {
            id: self.id,
            instance: self.instance,
            state: self.state,
            licence: self.licence,
            collections: self.collections.into_iter().collect(),
            files,
            texts,
        }
    }

    /// Open the current public link after checking visibility and optional exact sequence.
    ///
    /// # Errors
    /// A concealed version or unavailable object.
    pub fn public_download(
        &self,
        visible: bool,
        file: FileId,
        seq: Option<u64>,
        open: impl FnOnce(ObjectInfo) -> Result<Box<dyn Read + Send>>,
    ) -> Result<Download> {
        let receipt = self.public_receipt(visible, file, seq)?;
        Ok(Download::from_receipt(receipt, open(receipt.object)?))
    }

    /// Open the current public recording at `version`, under the same rules.
    ///
    /// # Errors
    /// A concealed version, a file no browser plays, or an unavailable object.
    pub fn public_playing(
        &self,
        visible: bool,
        version: VersionRef,
        open: impl FnOnce(ObjectInfo) -> Result<Box<dyn Seekable>>,
    ) -> Result<Playing> {
        let receipt = self.public_receipt(visible, version.file, Some(version.seq))?;
        Playing::from_receipt(receipt, open)
    }

    /// The current version of a public file, when it may be read.
    fn public_receipt(
        &self,
        visible: bool,
        file: FileId,
        seq: Option<u64>,
    ) -> Result<&UploadReceipt> {
        self.public_visibility(visible, false)?;
        self.files
            .get(&file)
            .filter(|head| head.description.access == FileAccess::Public)
            .and_then(|head| head.current.as_ref())
            .filter(|r| seq.is_none_or(|s| r.version.seq == s))
            .ok_or(RepositoryError::NotVisible)
    }
}
impl Download {
    pub(super) fn from_receipt(receipt: &UploadReceipt, reader: Box<dyn Read + Send>) -> Self {
        Self {
            version: receipt.version,
            name: receipt.upload.display_name.clone(),
            media_type: receipt.upload.media_type.clone(),
            bytes: receipt.object.bytes,
            reader,
        }
    }
}
