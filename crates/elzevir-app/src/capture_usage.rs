// SPDX-License-Identifier: GPL-3.0-or-later
//! Content-free evidence for authorized catalog assistance.

use crate::staff::StaffId;
use elzevir_domain::capture::CaptureFields;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// Match an institution profile without persisting its free-text settings.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Profile {
    provider_sha256: String,
    model_sha256: String,
    // Host policy travels with both model bindings, outside the audit payload.
    #[serde(skip)]
    daily_limit: Option<u32>,
}

impl Profile {
    /// Apply the host's institution-wide ceiling to this model.
    #[must_use]
    pub fn with_daily_limit(mut self, limit: Option<u32>) -> Self {
        self.daily_limit = limit;
        self
    }

    /// Maximum authorizations across all operators and models per UTC day.
    #[must_use]
    pub const fn daily_limit(&self) -> Option<u32> {
        self.daily_limit
    }

    /// Fingerprint each configured label separately, before queuing the command.
    #[must_use]
    pub fn new(provider: &str, model: &str) -> Self {
        Self {
            daily_limit: None,
            provider_sha256: format!("{:x}", Sha256::digest(provider)),
            model_sha256: format!("{:x}", Sha256::digest(model)),
        }
    }
}

/// Input dimensions, excluding all photographic and bibliographic content.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    /// Read a validated batch.
    Photos {
        /// Number of input photographs.
        images: u8,
        /// Total input bytes before normalization.
        bytes: u32,
    },
    /// Suggest missing Work values for an identified edition.
    SuggestGaps,
}

/// Outcome of a single exchange, independent of subsequent human approval.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Values passed native validation.
    Proposed,
    /// No supported values were returned.
    Empty,
    /// Invalid proposal or values beyond the requested fields.
    Rejected,
    /// No usable response.
    Failed,
}

/// Exact counters from the provider. Never substitute estimates or add cache counts.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, serde::Deserialize)]
pub struct ReportedUsage {
    /// Input tokens under the provider's accounting rules.
    pub input_tokens: u64,
    /// Output tokens.
    pub output_tokens: u64,
    /// Separately reported cache writes.
    pub cache_creation_input_tokens: Option<u64>,
    /// Separately reported cache reads.
    pub cache_read_input_tokens: Option<u64>,
}

/// Each phase has its own audit kind. A lone authorization leaves billing unknown.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Event {
    /// Commit before dispatching the request.
    Authorized {
        /// Configured provider and selected model.
        profile: Profile,
        /// Requested capability.
        operation: Operation,
    },
    /// Commit before disclosing a result.
    Finished {
        /// Sequence of the same operator's authorization.
        authorization: i64,
        /// Content-free result category.
        outcome: Outcome,
        /// Absent if the provider supplied no counters.
        usage: Option<ReportedUsage>,
    },
}

impl Event {
    /// Stable writer audit kind.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Authorized { .. } => "catalog.capture_authorized",
            Self::Finished { .. } => "catalog.capture_finished",
        }
    }
}

/// Institution writer for the two phases of an assistance request.
pub trait CaptureAudit {
    /// Refusal or storage failure from the institution writer.
    type Error;

    /// Commit an event under the current actor and return its audit sequence.
    ///
    /// # Errors
    /// Refuses unauthorized, stale or uncommitted events.
    fn audit_capture(
        &self,
        actor: StaffId,
        institution: [u8; 16],
        event: Event,
    ) -> Result<i64, Self::Error>;
}

/// Transient, server-held proposal. Never serialize or log the supporting fields.
pub struct AuditedProposal {
    actor: StaffId,
    institution: [u8; 16],
    completion: i64,
    fields: Arc<CaptureFields>,
}

impl AuditedProposal {
    /// Bind a validated response to the writer's receipt before releasing its fields.
    /// The server supplies the authorization of this exact exchange.
    ///
    /// # Errors
    /// A failed commit releases no proposal. Do not retry the provider exchange.
    pub fn record<W: CaptureAudit>(
        writer: &W,
        actor: StaffId,
        institution: [u8; 16],
        authorization: i64,
        fields: CaptureFields,
        usage: Option<ReportedUsage>,
    ) -> Result<Self, W::Error> {
        let completion = writer.audit_capture(
            actor,
            institution,
            Event::Finished {
                authorization,
                outcome: Outcome::Proposed,
                usage,
            },
        )?;
        Ok(Self {
            actor,
            institution,
            completion,
            fields: Arc::new(fields),
        })
    }

    /// Read validated values in the authorized review.
    #[must_use]
    pub fn fields(&self) -> &CaptureFields {
        &self.fields
    }

    /// Share the validated values only with this proposal's operator and institution.
    /// The completion sequence stays in the application.
    #[must_use]
    pub fn fields_for(&self, actor: StaffId, institution: [u8; 16]) -> Option<Arc<CaptureFields>> {
        self.completion_for(actor, institution)
            .map(|_| Arc::clone(&self.fields))
    }

    pub(crate) fn completion_for(&self, actor: StaffId, institution: [u8; 16]) -> Option<i64> {
        (actor == self.actor && institution == self.institution).then_some(self.completion)
    }
}
