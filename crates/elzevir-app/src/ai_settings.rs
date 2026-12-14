// SPDX-License-Identifier: GPL-3.0-or-later
//! Institution choice for the next staff server start.
use crate::staff::StaffId;

/// Revision zero uses the file default. Later revisions explicitly select a profile or off.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Selection {
    /// Expected revision when saving.
    pub revision: i64,
    /// Host profile fingerprint, never configuration text.
    pub profile: Option<String>,
}

impl Selection {
    /// Use the file default only while there is no administrative decision.
    #[must_use]
    pub fn effective<'a>(&'a self, default: Option<&'a str>) -> Option<&'a str> {
        if self.revision == 0 {
            default
        } else {
            self.profile.as_deref()
        }
    }
}

/// Failures safe to report to an administrator.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// The account no longer administers this institution.
    #[error("administration required")]
    Denied,
    /// Another save has committed since display.
    #[error("reload capture settings")]
    Stale,
    /// The institution could not read or commit the choice.
    #[error("capture settings unavailable")]
    Unavailable,
}

/// The selection belongs to the same institution as the audited readers.
pub trait CaptureSettings: Send + Sync {
    /// Read the persisted choice.
    ///
    /// # Errors
    /// Storage failure. Never substitute the default on error.
    fn selection(&self) -> Result<Selection, SettingsError>;

    /// Commit a host-validated choice through the writer.
    ///
    /// # Errors
    /// Refuses revoked permissions, stale edits and uncommitted writes.
    fn select(&self, actor: StaffId, choice: Selection) -> Result<(), SettingsError>;
}
