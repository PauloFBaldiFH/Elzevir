// SPDX-License-Identifier: GPL-3.0-or-later
//! Public views shared by the offline pilot and the OPAC.
use super::{
    CurrentVersion, Deposit, DepositId, DepositPage, DepositState, Download, FileAccess, FileId,
    FileRole, InstanceId, ObjectInfo, RepositoryError, Result, UploadReceipt, VersionRef,
};
use std::io::Read;

/// The public HTTP interface can only request an authorized view or exact version.
pub trait PublicRepository: super::DiscoveryReader {
    /// Public deposit link for a visible catalog record.
    ///
    /// # Errors
    /// Metadata unavailable.
    fn for_instance(&self, instance: InstanceId) -> Result<Option<DepositId>>;
    /// # Errors
    /// Concealed, withdrawn or unavailable deposit.
    fn page(&self, deposit: DepositId) -> Result<DepositPage>;
    /// # Errors
    /// Concealed version or unavailable object.
    fn download(&self, version: VersionRef) -> Result<Download>;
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
        let mut files: Vec<_> = self
            .files
            .into_values()
            .map(|f| {
                let current = f.current.map(|receipt| CurrentVersion {
                    version: receipt.version,
                    media_type: receipt.upload.media_type,
                    bytes: receipt.object.bytes,
                });
                (f.description, current)
            })
            .collect();
        // File positions cannot be edited yet, so the label orders each group.
        files.sort_by(|(a, _), (b, _)| {
            (role_rank(a.role), &a.label, a.id).cmp(&(role_rank(b.role), &b.label, b.id))
        });
        DepositPage {
            id: self.id,
            instance: self.instance,
            state: self.state,
            collections: self.collections.into_iter().collect(),
            files,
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
        self.public_visibility(visible, false)?;
        let receipt = self
            .files
            .get(&file)
            .filter(|head| head.description.access == FileAccess::Public)
            .and_then(|head| head.current.as_ref())
            .filter(|r| seq.is_none_or(|s| r.version.seq == s))
            .ok_or(RepositoryError::NotVisible)?;
        Ok(Download::from_receipt(receipt, open(receipt.object)?))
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

/// The place of a role on a page: primary, supplements, then the rest.
const fn role_rank(role: FileRole) -> u8 {
    match role {
        FileRole::Primary => 0,
        FileRole::Supplement => 1,
        FileRole::Administrative => 2,
        FileRole::Label => 3,
    }
}

/// The media type a browser may show inline for a file of `media_type`, or `None` when the
/// file is only offered as an attachment: PDF and raster images, which cannot run scripts
/// (docs/specs/repository/deposit.md, stage 5, item 13).
///
/// Koha: `Koha::UploadedFile::httpheaders` (PDF inline, the rest attached).
#[must_use]
pub fn viewable_inline(media_type: &str) -> Option<&'static str> {
    let essence = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match essence.as_str() {
        "application/pdf" => Some("application/pdf"),
        "image/png" => Some("image/png"),
        "image/jpeg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        _ => None,
    }
}
