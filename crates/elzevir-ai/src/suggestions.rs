// SPDX-License-Identifier: GPL-3.0-or-later
//! Optional, read-only suggestions confined to missing bibliographic values.

use elzevir_domain::capture::{GapRequest, MissingWorkFields};
use thiserror::Error;

use crate::provider::{
    Usage,
    transport::{HttpsProvider, TransportError},
};
use crate::{Proposal, ProposalError, validate_proposal};

/// The outcome of an explicit request, separate from photographic and catalog evidence.
pub enum GapOutcome {
    /// No eligible request. The provider was never contacted.
    NotRequested,
    /// Completed exchange, including a provider that offered no suggestion.
    Completed {
        /// Unverified model suggestion for staff review.
        suggestion: Option<Proposal>,
        /// Provider-reported usage, if available.
        usage: Option<Usage>,
    },
}

/// Content-free errors, retaining usage for a completed but unusable reply.
#[derive(Debug, Error)]
pub enum GapError {
    /// The provider exchange failed before a completed reply was available.
    #[error(transparent)]
    Exchange(#[from] TransportError),
    /// An invalid native proposal.
    #[error("invalid gap suggestion: {reason}")]
    InvalidProposal {
        /// Validation category without model text.
        #[source]
        reason: ProposalError,
        /// Usage on this completed reply.
        usage: Option<Usage>,
    },
    /// A value targeted a property outside the review's gaps.
    #[error("suggestion includes an unrequested field")]
    OutsideRequest {
        /// Usage on this completed reply.
        usage: Option<Usage>,
    },
}

/// Makes at most one text exchange, only on behalf of an authorized operator.
/// Empty or partial proposals are permitted. Never retries or applies a value.
///
/// # Errors
/// Refuses malformed, incomplete or out-of-scope replies as a whole.
pub async fn suggest_catalog_gaps(
    client: &HttpsProvider,
    model: &str,
    request: Option<&GapRequest>,
) -> Result<GapOutcome, GapError> {
    let Some(request) = request else {
        return Ok(GapOutcome::NotRequested);
    };
    let fields = request.fields();
    let allowed = match fields {
        MissingWorkFields::Title => "Work.title (a string)",
        MissingWorkFields::Contributions => {
            "Work.contribution (an ordered array of single-key Person or Organization objects with string headings)"
        }
        MissingWorkFields::TitleAndContributions => {
            "Work.title (a string) and Work.contribution (an ordered array of single-key Person or Organization objects with string headings)"
        }
    };
    let instructions = format!(
        "Suggest only {allowed} for the edition identified by the supplied ISBN. \
Return a single JSON object with the requested properties nested under Work. Omit uncertain \
values and return {{}} if the ISBN alone is insufficient. Never invent a value or repeat the ISBN."
    );
    let reply = client
        .text(model, &instructions, request.isbn(), 1024)
        .await?;
    let usage = reply.usage;
    let suggestion = match validate_proposal(reply.text.as_bytes()) {
        Ok(proposal) => {
            if !proposal.isbns().is_empty()
                || !proposal.stated().is_empty()
                || !proposal.languages().is_empty()
                || (fields == MissingWorkFields::Title && !proposal.contributions().is_empty())
                || (fields == MissingWorkFields::Contributions && proposal.work_title().is_some())
            {
                return Err(GapError::OutsideRequest { usage });
            }
            Some(proposal)
        }
        Err(ProposalError::Empty) => None,
        Err(reason) => return Err(GapError::InvalidProposal { reason, usage }),
    };
    Ok(GapOutcome::Completed { suggestion, usage })
}
