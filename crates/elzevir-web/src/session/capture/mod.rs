// SPDX-License-Identifier: GPL-3.0-or-later
//! One transient native capture approval per live staff session.

use super::{Session, Sessions};
use crate::security::tokens_match;
use elzevir_app::ai_control::AiCause;
use elzevir_app::capture_confirmation::{ApprovalTicket, Confirmation, PrepareError};
use elzevir_app::staff::{Permission, StaffIdentity};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod reading;
pub(super) use reading::Reading;
pub(crate) use reading::{Evidence, PreviewStep};

const REVIEW_LIFE: Duration = Duration::from_mins(10);

/// Opaque review ID and revision displayed to the cataloger.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CaptureRevision {
    /// Server-generated review ID, independent of session credentials.
    pub review: [u8; 16],
    /// Revision of the displayed preview.
    pub revision: u64,
}

/// The capture approval cannot proceed.
#[derive(Debug, thiserror::Error)]
pub enum CaptureApprovalError {
    /// Invalid session, grant or anti-forgery token.
    #[error("capture authorization required")]
    Denied,
    /// Missing, expired, replaced or already dispatched review.
    #[error("review the current capture preview")]
    Stale,
    /// The application refused the proposed selection.
    #[error(transparent)]
    Invalid(PrepareError),
    /// No usable transcription was returned for the uploaded images.
    #[error("unreadable catalog photographs")]
    Unreadable,
    /// A daily limit leaves no room for another request today.
    #[error("daily capture limit reached")]
    DailyLimit(elzevir_app::capture_usage::DailyLimit),
    /// Ticket issuance or the institution catalog is temporarily unavailable.
    #[error("capture ticket unavailable")]
    Unavailable,
    /// The provider of AI gave no reading, for a cause that somebody can act on.
    #[error("the provider of AI gave no reading")]
    Provider(AiCause),
}

impl From<PrepareError> for CaptureApprovalError {
    fn from(error: PrepareError) -> Self {
        match error {
            PrepareError::Catalog(_) => Self::Unavailable,
            other => Self::Invalid(other),
        }
    }
}

/// Read-only values for rendering. The server releases a dispatchable command only on approval.
pub struct CapturePreview(Arc<Confirmation>, bool);

impl CapturePreview {
    /// Whether dispatch has frozen this revision.
    #[must_use]
    pub fn dispatched(&self) -> bool {
        self.1
    }
    /// Exact normalized family shown for approval.
    #[must_use]
    pub fn record(&self) -> &elzevir_app::catalog::NewRecord {
        self.0.record()
    }
    /// Source selected for each property.
    #[must_use]
    pub fn origins(&self) -> &serde_json::Value {
        self.0.origins()
    }
    /// Matches the operator reviewed.
    #[must_use]
    pub fn matches(&self) -> &elzevir_app::capture_matches::MatchSnapshot {
        self.0.matches()
    }
}

pub(super) struct Held {
    key: CaptureRevision,
    deadline: Instant,
    command: Arc<Confirmation>,
    dispatched: bool,
    committed: bool,
}

impl Sessions {
    fn with_capture<T>(
        &self,
        session: &str,
        csrf: &str,
        action: impl FnOnce(&mut Session<StaffIdentity>) -> Result<T, CaptureApprovalError>,
    ) -> Result<T, CaptureApprovalError> {
        let mut active = self.lock();
        let now = Instant::now();
        let entry = active
            .get_mut(session)
            .ok_or(CaptureApprovalError::Denied)?;
        if now.duration_since(entry.last_seen) >= self.idle() {
            active.remove(session);
            return Err(CaptureApprovalError::Denied);
        }
        let grants = &entry.identity.permissions;
        if !tokens_match(&entry.csrf, csrf)
            || !grants.contains(&Permission::StaffInterface)
            || !grants.contains(&Permission::Cataloguing)
        {
            return Err(CaptureApprovalError::Denied);
        }
        entry.last_seen = now;
        if entry.capture.as_ref().is_some_and(|c| {
            now >= c.deadline || jiff::Timestamp::now().as_second() >= c.command.ticket().expires
        }) {
            entry.capture = None;
        }
        if entry.reading.as_ref().is_some_and(|r| now >= r.deadline) {
            entry.reading = None;
            entry.capture_generation += 1;
        }
        action(entry)
    }

    /// Install the immutable preview prepared from trusted server-side evidence.
    /// An edit names the revision displayed in the originating tab. Preparation runs
    /// outside the session lock. Installation rechecks ownership and revision.
    ///
    /// # Errors
    /// Refuses stale revisions, lost privileges, invalid choices or a failed ticket.
    pub fn prepare_capture(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
        previous: Option<CaptureRevision>,
        build: impl FnOnce(ApprovalTicket) -> Result<Confirmation, PrepareError>,
    ) -> Result<CaptureRevision, CaptureApprovalError> {
        self.prepare_revision(session, csrf, institution, previous, None, build)
    }

    /// Replace this session's exact transcription with its first final preview.
    ///
    /// # Errors
    /// Rejects a stale transcription, permission loss or invalid selection.
    pub fn prepare_reading(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
        id: [u8; 16],
        build: impl FnOnce(ApprovalTicket) -> Result<Confirmation, PrepareError>,
    ) -> Result<CaptureRevision, CaptureApprovalError> {
        self.prepare_revision(session, csrf, institution, None, Some(id), build)
    }

    fn prepare_revision(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
        previous: Option<CaptureRevision>,
        reading: Option<[u8; 16]>,
        build: impl FnOnce(ApprovalTicket) -> Result<Confirmation, PrepareError>,
    ) -> Result<CaptureRevision, CaptureApprovalError> {
        let (ticket, deadline, generation) = self.with_capture(session, csrf, |entry| {
            if entry.reading.as_ref().map(|r| (r.institution, r.id))
                != reading.map(|id| (institution, id))
            {
                return Err(CaptureApprovalError::Stale);
            }
            let held = editable(entry, previous)?;
            let (review, revision, expires, deadline) = if let Some(current) = held {
                let ticket = current.command.ticket();
                if ticket.institution != institution {
                    return Err(CaptureApprovalError::Stale);
                }
                (
                    ticket.review,
                    ticket
                        .revision
                        .checked_add(1)
                        .ok_or(CaptureApprovalError::Stale)?,
                    ticket.expires,
                    current.deadline,
                )
            } else {
                (
                    random_id()?,
                    1,
                    jiff::Timestamp::now().as_second() + REVIEW_LIFE.as_secs().cast_signed(),
                    Instant::now() + REVIEW_LIFE,
                )
            };
            Ok((
                ApprovalTicket {
                    institution,
                    id: random_id()?,
                    review,
                    revision,
                    actor: entry.identity.id,
                    expires,
                },
                deadline,
                entry.capture_generation,
            ))
        })?;
        let key = CaptureRevision {
            review: ticket.review,
            revision: ticket.revision,
        };
        let command = build(ticket.clone())?;
        if command.ticket() != &ticket {
            return Err(CaptureApprovalError::Stale);
        }
        self.with_capture(session, csrf, |entry| {
            editable(entry, previous)?;
            if entry.capture_generation != generation
                || Instant::now() >= deadline
                || jiff::Timestamp::now().as_second() >= ticket.expires
            {
                return Err(CaptureApprovalError::Stale);
            }
            entry.capture_generation += 1;
            entry.reading = None;
            entry.capture = Some(Box::new(Held {
                key,
                deadline,
                command: Arc::new(command),
                dispatched: false,
                committed: false,
            }));
            Ok(key)
        })
    }

    /// Read the exact values and attribution of the revision being displayed.
    ///
    /// # Errors
    /// Refuses an expired or superseded revision and unauthorized sessions.
    pub fn capture_preview(
        &self,
        session: &str,
        csrf: &str,
        key: CaptureRevision,
    ) -> Result<CapturePreview, CaptureApprovalError> {
        self.with_capture(session, csrf, |entry| {
            let held = entry
                .capture
                .as_ref()
                .filter(|h| h.key == key)
                .ok_or(CaptureApprovalError::Stale)?;
            Ok(CapturePreview(Arc::clone(&held.command), held.dispatched))
        })
    }

    /// Freeze the displayed revision and obtain the exact command to dispatch or retry.
    ///
    /// # Errors
    /// Refuses a missing grant, session, anti-forgery token or matching live revision.
    pub fn approve_capture(
        &self,
        session: &str,
        csrf: &str,
        key: CaptureRevision,
    ) -> Result<Arc<Confirmation>, CaptureApprovalError> {
        self.with_capture(session, csrf, |entry| {
            let held = entry
                .capture
                .as_mut()
                .filter(|h| h.key == key)
                .ok_or(CaptureApprovalError::Stale)?;
            held.dispatched = true;
            Ok(Arc::clone(&held.command))
        })
    }

    /// Discard a preview before dispatch. The catalog is never touched.
    ///
    /// # Errors
    /// Refuses stale, unauthorized or dispatched revisions.
    pub fn discard_capture(
        &self,
        session: &str,
        csrf: &str,
        key: CaptureRevision,
    ) -> Result<(), CaptureApprovalError> {
        self.with_capture(session, csrf, |entry| {
            editable(entry, Some(key))?;
            entry.capture = None;
            Ok(())
        })
    }

    pub(crate) fn capture_committed(
        &self,
        session: &str,
        csrf: &str,
        key: CaptureRevision,
    ) -> Result<(), CaptureApprovalError> {
        self.with_capture(session, csrf, |entry| {
            let held = entry
                .capture
                .as_mut()
                .filter(|h| h.key == key && h.dispatched)
                .ok_or(CaptureApprovalError::Stale)?;
            held.committed = true;
            Ok(())
        })
    }

    /// Release a frozen revision after the server receives a definitive writer outcome.
    /// An ambiguous outcome must keep the same command for retry.
    ///
    /// # Errors
    /// Refuses unauthorized requests and revisions that were never dispatched.
    pub fn finish_capture(
        &self,
        session: &str,
        csrf: &str,
        key: CaptureRevision,
    ) -> Result<(), CaptureApprovalError> {
        self.with_capture(session, csrf, |entry| {
            if !entry
                .capture
                .as_ref()
                .is_some_and(|h| h.dispatched && h.key == key)
            {
                return Err(CaptureApprovalError::Stale);
            }
            entry.capture = None;
            Ok(())
        })
    }
}

fn editable(
    entry: &Session<StaffIdentity>,
    expected: Option<CaptureRevision>,
) -> Result<Option<&Held>, CaptureApprovalError> {
    let held = entry
        .capture
        .as_deref()
        .filter(|h| !(expected.is_none() && h.committed));
    if held.map(|h| h.key) != expected || held.is_some_and(|h| h.dispatched) {
        return Err(CaptureApprovalError::Stale);
    }
    Ok(held)
}

fn random_id() -> Result<[u8; 16], CaptureApprovalError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| CaptureApprovalError::Unavailable)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests;
