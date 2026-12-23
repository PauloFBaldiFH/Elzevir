// SPDX-License-Identifier: GPL-3.0-or-later
//! Server-held approval of a reviewed native family (catalog/ai-proposals.md).

use elzevir_domain::capture::CaptureFields;
use elzevir_domain::catalog::{InstanceId, WorkId};
use sha2::{Digest, Sha256};

use crate::capture_matches::{CaptureMatches, FinalIsbns, MatchSnapshot};
use crate::capture_review::{CaptureReview, EditionOrigin};
use crate::capture_selection::{FieldChoices, Origin, Preview, SelectionError};
use crate::capture_usage::AuditedProposal;
use crate::catalog::{CatalogReadError, NewRecord};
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
    assistance: Assistance,
    local: Option<(InstanceId, i64, WorkId, i64)>,
    fingerprint: [u8; 32],
}

/// Committed exchanges supplying one or more selected properties.
/// Keys correspond to the existing per-property origin labels.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Assistance {
    /// Completion for selected transcription values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photograph: Option<i64>,
    /// Completion for selected missing values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<i64>,
}

impl Assistance {
    pub(crate) fn is_empty(&self) -> bool {
        self.photograph.is_none() && self.suggestion.is_none()
    }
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
    /// The local duplicate lookup failed.
    #[error(transparent)]
    Catalog(#[from] CatalogReadError),
    /// Could not encode the approval identity.
    #[error(transparent)]
    Encoding(#[from] serde_json::Error),
}

/// Validated selection and the local editions observed for its exact identifiers.
pub struct MatchedSelection<'a> {
    review: &'a CaptureReview,
    preview: Preview<'a>,
    matches: MatchSnapshot,
}

impl MatchedSelection<'_> {
    /// The local candidates to present for the distinct-edition decision.
    #[must_use]
    pub fn matches(&self) -> &MatchSnapshot {
        &self.matches
    }

    /// Bind the decision to this observation without querying the catalog again.
    ///
    /// # Errors
    /// Refuses an unacknowledged duplicate or inconsistent source evidence.
    pub fn confirm(
        self,
        ticket: ApprovalTicket,
        distinct_edition: bool,
    ) -> Result<Confirmation, PrepareError> {
        self.review.confirm_preview(
            ticket,
            self.preview,
            self.matches,
            distinct_edition,
            Assistance::default(),
        )
    }
}

impl CaptureReview {
    /// Resolve the operator's choices before querying the institution catalog.
    ///
    /// # Errors
    /// Refuses invalid selections, failed reads, incomplete results and mismatched keys.
    pub fn match_selection(
        &self,
        choices: FieldChoices,
        suggestion: Option<&CaptureFields>,
        catalog: &dyn CaptureMatches,
    ) -> Result<MatchedSelection<'_>, PrepareError> {
        self.resolve_selection(choices, suggestion, |keys| {
            Ok(catalog.capture_matches(keys)?)
        })
    }

    fn resolve_selection(
        &self,
        choices: FieldChoices,
        suggestion: Option<&CaptureFields>,
        lookup: impl FnOnce(&FinalIsbns) -> Result<MatchSnapshot, PrepareError>,
    ) -> Result<MatchedSelection<'_>, PrepareError> {
        let preview = self.select_fields(suggestion, choices)?;
        let keys = FinalIsbns::from_preview(&preview).map_err(|_| PrepareError::Matches)?;
        let matches = lookup(&keys)?;
        if matches.truncated || matches.isbns != keys {
            return Err(PrepareError::Matches);
        }
        Ok(MatchedSelection {
            review: self,
            preview,
            matches,
        })
    }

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
        self.resolve_selection(choices, suggestion, |_| Ok(matches))?
            .confirm(ticket, distinct_edition)
    }

    /// Resolve a reviewed decision using the server's committed provider replies.
    /// Only a selected provider origin may link to the corresponding exchange.
    ///
    /// # Errors
    /// Refuses another actor's or institution's evidence, a changed transcription,
    /// invalid selections and unacknowledged duplicates.
    pub fn confirm_audited(
        &self,
        ticket: ApprovalTicket,
        choices: FieldChoices,
        photograph: &AuditedProposal,
        suggestion: Option<&AuditedProposal>,
        matches: MatchSnapshot,
        distinct_edition: bool,
    ) -> Result<Confirmation, PrepareError> {
        let unavailable = || SelectionError::Unavailable("capture evidence");
        if photograph.fields() != &self.photograph {
            return Err(unavailable().into());
        }
        let completion = |proposal: &AuditedProposal| {
            proposal
                .completion_for(ticket.actor, ticket.institution)
                .ok_or_else(unavailable)
        };
        let photo_seq = completion(photograph)?;
        let suggestion_seq = suggestion.map(completion).transpose()?;
        let selected =
            self.resolve_selection(choices, suggestion.map(AuditedProposal::fields), |_| {
                Ok(matches)
            })?;
        let preview = selected.preview;
        let mut links = Assistance::default();
        for origin in preview.origins() {
            match origin {
                Origin::Photograph => links.photograph = Some(photo_seq),
                Origin::Suggestion => {
                    links.suggestion = Some(suggestion_seq.ok_or_else(unavailable)?);
                }
                Origin::Edition(_) | Origin::Operator => {}
            }
        }
        self.confirm_preview(ticket, preview, selected.matches, distinct_edition, links)
    }

    fn confirm_preview(
        &self,
        ticket: ApprovalTicket,
        preview: Preview<'_>,
        matches: MatchSnapshot,
        distinct_edition: bool,
        assistance: Assistance,
    ) -> Result<Confirmation, PrepareError> {
        if !matches.candidates.is_empty() && !distinct_edition {
            return Err(PrepareError::Matches);
        }
        let origins = origins(&preview)?;
        let local = match (&self.origin, self.local_work) {
            (EditionOrigin::Local(id, rev), Some((work, version))) => {
                Some((*id, *rev, work, version))
            }
            (EditionOrigin::Draft { .. }, None) => None,
            _ => return Err(PrepareError::Matches),
        };
        // Versioned identity uses only the supported capture fields, independent of
        // unrelated defaults added to the native catalog record in later releases.
        let fingerprint: [u8; 32] = Sha256::digest(serde_json::to_vec(&(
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
        // A confirmation with none of the later properties keeps the identity it had.
        let fingerprint = if preview.stated.is_empty() && preview.languages.is_none() {
            fingerprint
        } else {
            let instance = &preview.record.instance;
            let stated = [
                &instance.edition,
                &instance.place,
                &instance.publisher,
                &instance.date,
                &instance.extent,
                &instance.series,
            ];
            let later = (3, fingerprint, stated, &preview.record.languages);
            Sha256::digest(serde_json::to_vec(&later)?).into()
        };
        // Preserve version one for every unlinked receipt, including existing retries.
        let fingerprint = if assistance.is_empty() {
            fingerprint
        } else {
            Sha256::digest(serde_json::to_vec(&(2, fingerprint, assistance))?).into()
        };
        Ok(Confirmation {
            assistance,
            ticket,
            record: preview.record,
            matches,
            origins,
            local,
            fingerprint,
        })
    }
}

/// The origin of each property. The first three are always there; a later one only when it
/// has a value.
fn origins(preview: &Preview<'_>) -> Result<serde_json::Value, serde_json::Error> {
    let mut origins = serde_json::Map::new();
    for (property, origin) in [
        ("title", &preview.title),
        ("contributions", &preview.contributions),
        ("isbns", &preview.isbns),
    ] {
        origins.insert(property.to_owned(), serde_json::to_value(origin)?);
    }
    for (text, origin) in &preview.stated {
        origins.insert(text.name().to_owned(), serde_json::to_value(origin)?);
    }
    if let Some(origin) = &preview.languages {
        origins.insert("languages".to_owned(), serde_json::to_value(origin)?);
    }
    Ok(origins.into())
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
    /// Committed exchanges to verify in the writer, separate from preview data.
    #[must_use]
    pub fn assistance(&self) -> &Assistance {
        &self.assistance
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
