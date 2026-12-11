// SPDX-License-Identifier: GPL-3.0-or-later
//! Server-held approval of a reviewed native family (catalog/ai-proposals.md).

use elzevir_domain::capture::CaptureFields;
use elzevir_domain::catalog::{InstanceId, WorkId};
use sha2::{Digest, Sha256};

use crate::capture_matches::{FinalIsbns, MatchSnapshot};
use crate::capture_review::{CaptureReview, EditionOrigin};
use crate::capture_selection::{FieldChoices, SelectionError};
use crate::catalog::NewRecord;
use crate::staff::StaffId;

/// Issued by the server for a particular authenticated review revision.
#[derive(Debug, Clone, Eq, PartialEq, serde::Serialize)]
pub struct ApprovalTicket {
    /// Persistent identity of the issuing institution database.
    pub institution: [u8; 16],
    /// Unique random confirmation ID.
    pub id: [u8; 16],
    /// Private review ID bound to the staff session (never a session credential).
    pub review: [u8; 16],
    /// Revision explicitly reviewed by the operator.
    pub revision: u64,
    /// Authenticated operator.
    pub actor: StaffId,
    /// Exclusive expiration instant in Unix seconds.
    pub expires: i64,
}

/// Immutable application-validated confirmation for the institution's writer.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Confirmation {
    ticket: ApprovalTicket,
    record: NewRecord,
    matches: MatchSnapshot,
    origins: serde_json::Value,
    local: Option<(InstanceId, i64, WorkId, i64)>,
    fingerprint: [u8; 32],
}

/// A preview needs correction or fresh approval.
#[derive(Debug, thiserror::Error)]
pub enum PrepareError {
    /// Selected fields failed validation.
    #[error(transparent)]
    Selection(#[from] SelectionError),
    /// Duplicate review was incomplete or did not cover the final identifiers.
    #[error("review the final ISBN matches")]
    Matches,
    /// Could not encode the approval identity.
    #[error(transparent)]
    Encoding(#[from] serde_json::Error),
}

impl CaptureReview {
    /// Prepare a command from the server-side review after checking session and revision.
    ///
    /// # Errors
    /// Refuses invalid choices, truncated observations and unacknowledged matches.
    pub fn confirm_choices(
        &self,
        ticket: ApprovalTicket,
        choices: FieldChoices,
        suggestion: Option<&CaptureFields>,
        matches: MatchSnapshot,
        distinct_edition: bool,
    ) -> Result<Confirmation, PrepareError> {
        let preview = self.select_fields(suggestion, choices)?;
        if matches.truncated
            || (!matches.candidates.is_empty() && !distinct_edition)
            || FinalIsbns::from_preview(&preview).map_err(|_| PrepareError::Matches)?
                != matches.isbns
        {
            return Err(PrepareError::Matches);
        }
        let origins = serde_json::json!({"title": preview.title, "contributions": preview.contributions,
            "isbns": preview.isbns});
        let local = match (&self.origin, self.local_work) {
            (EditionOrigin::Local(id, rev), Some((work, version))) => {
                Some((*id, *rev, work, version))
            }
            (EditionOrigin::Draft { .. }, None) => None,
            _ => return Err(PrepareError::Matches),
        };
        // Versioned identity uses only the supported capture fields, independent of
        // unrelated defaults added to the native catalog record in later releases.
        let fingerprint = Sha256::digest(serde_json::to_vec(&(
            1,
            &ticket,
            &origins,
            &preview.record.work_title,
            &preview
                .record
                .contributions
                .iter()
                .map(|c| (c.kind, &c.heading))
                .collect::<Vec<_>>(),
            &preview
                .record
                .instance
                .identifiers
                .iter()
                .map(|i| &i.value)
                .collect::<Vec<_>>(),
            &matches,
            &self.origin,
            local,
            distinct_edition,
        ))?)
        .into();
        Ok(Confirmation {
            ticket,
            record: preview.record,
            matches,
            origins,
            local,
            fingerprint,
        })
    }
}

impl Confirmation {
    /// Server-issued scope and expiry.
    #[must_use]
    pub fn ticket(&self) -> &ApprovalTicket {
        &self.ticket
    }
    /// Validated catalog input.
    #[must_use]
    pub fn record(&self) -> &NewRecord {
        &self.record
    }
    /// Matches acknowledged at review.
    #[must_use]
    pub fn matches(&self) -> &MatchSnapshot {
        &self.matches
    }
    /// Safe per-property attribution for the audit.
    #[must_use]
    pub fn origins(&self) -> &serde_json::Value {
        &self.origins
    }
    /// Selected local evidence, even if the final ISBNs have been replaced.
    #[must_use]
    pub fn local(&self) -> Option<(InstanceId, i64, WorkId, i64)> {
        self.local
    }
    /// Digest binding a retry to the reviewed decision.
    #[must_use]
    pub fn fingerprint(&self) -> &[u8; 32] {
        &self.fingerprint
    }
}

/// Stable result of a successful capture confirmation.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct CreatedFamily {
    /// Created Work.
    pub work: WorkId,
    /// Its first Instance.
    pub instance: InstanceId,
}

/// Institution writer used by the staff capture station.
pub trait CaptureWriter: Send + Sync {
    /// Dispatch the immutable server-held command under the current operator.
    ///
    /// # Errors
    /// A stale review needs replacement. An unavailable writer permits an identical retry.
    fn dispatch(
        &self,
        actor: StaffId,
        command: &Confirmation,
    ) -> Result<CreatedFamily, DispatchError>;
}

/// Outcome of an unsuccessful staff confirmation.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum DispatchError {
    /// The operator no longer has permission.
    Denied,
    /// The reviewed state or ticket is stale.
    Stale,
    /// The writer could not confirm the outcome.
    Unavailable,
}
