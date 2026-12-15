// SPDX-License-Identifier: GPL-3.0-or-later
//! Institution-scoped HTTPS readers for staff catalog capture.

use std::sync::Arc;

use elzevir_ai::{
    Proposal,
    capture::{CaptureError, PhotoReading, read_catalog_photos},
    provider::{
        Usage,
        transport::{HttpsProvider, TransportError},
        valid_model,
    },
    suggestions::{GapError, GapOutcome, suggest_catalog_gaps},
};
use elzevir_app::{
    capture_usage::{AuditedProposal, Event, Operation, Outcome, Profile, ReportedUsage},
    commands::WriteRefusal,
    staff::StaffId,
};
use elzevir_store::{CommandFailed, ElzevirStore, StoreError};
use elzevir_web::{AppState, CaptureApprovalError as Error};
use tokio::task::spawn_blocking;

#[cfg(test)]
mod tests;

/// A single institution's host-approved client and selected capabilities.
pub struct CaptureProvider {
    client: HttpsProvider,
    vision: Option<Profile>,
    text: Option<(String, Profile)>,
}

impl CaptureProvider {
    /// Bind each audit fingerprint to the model used for the corresponding request.
    ///
    /// # Errors
    /// Rejects invalid labels and profiles without a model.
    pub fn new(
        mut client: HttpsProvider,
        provider: &str,
        vision: Option<&str>,
        text: Option<&str>,
    ) -> Result<Self, TransportError> {
        if !valid_model(provider)
            || (vision.is_none() && text.is_none())
            || text.is_some_and(|model| !valid_model(model))
        {
            return Err(TransportError::Configuration);
        }
        if let Some(model) = vision {
            client = client.with_vision_model(model)?;
        }
        Ok(Self {
            client,
            vision: vision.map(|model| Profile::new(provider, model)),
            text: text.map(|model| (model.to_owned(), Profile::new(provider, model))),
        })
    }

    /// Apply one institution allowance to both kinds of authorized exchange.
    #[must_use]
    pub fn with_daily_limit(mut self, limit: Option<u32>) -> Self {
        self.vision = self.vision.map(|profile| profile.with_daily_limit(limit));
        self.text = self
            .text
            .map(|(model, profile)| (model, profile.with_daily_limit(limit)));
        self
    }

    /// Install the audited staff readers during blocking institution setup.
    /// A text-only configuration leaves photographic capture unchanged.
    ///
    /// # Errors
    /// Fails if the writer's institution binding cannot be read.
    pub fn attach(self, state: AppState, store: Arc<ElzevirStore>) -> Result<AppState, StoreError> {
        let Some(vision) = self.vision else {
            return Ok(state);
        };
        let audit = Audit::new(Arc::clone(&store))?;
        let scope = audit.scope;
        let client = Arc::new(self.client);
        let read = {
            let audit = audit.clone();
            let client = Arc::clone(&client);
            move |actor, photos| {
                let audit = audit.clone();
                let client = Arc::clone(&client);
                let profile = vision.clone();
                async move { audit.read(actor, profile, &client, photos).await }
            }
        };
        let Some((model, profile)) = self.text else {
            return Ok(state.with_audited_capture_review(scope, store, read));
        };
        let suggest = move |actor, request| {
            let audit = audit.clone();
            let client = Arc::clone(&client);
            let model = model.clone();
            let profile = profile.clone();
            async move {
                audit
                    .exchange(actor, profile, Operation::SuggestGaps, || async {
                        suggest_catalog_gaps(&client, &model, Some(&request))
                            .await
                            .into()
                    })
                    .await
            }
        };
        Ok(state.with_audited_capture_suggestions(scope, store, read, suggest))
    }
}

#[derive(Clone)]
struct Audit {
    store: Arc<ElzevirStore>,
    scope: [u8; 16],
}

impl Audit {
    fn new(store: Arc<ElzevirStore>) -> Result<Self, StoreError> {
        let scope = store.capture_institution()?;
        Ok(Self { store, scope })
    }

    async fn read(
        &self,
        actor: StaffId,
        profile: Profile,
        client: &HttpsProvider,
        photos: Vec<Vec<u8>>,
    ) -> Result<AuditedProposal, Error> {
        let operation = Operation::Photos {
            images: u8::try_from(photos.len()).map_err(|_| Error::Unreadable)?,
            bytes: u32::try_from(photos.iter().map(Vec::len).sum::<usize>())
                .map_err(|_| Error::Unreadable)?,
        };
        self.exchange(actor, profile, operation, || async {
            read_catalog_photos(client, photos).await.into()
        })
        .await?
        .ok_or(Error::Unreadable)
    }

    async fn exchange<F: Future<Output = Reply>>(
        &self,
        actor: StaffId,
        profile: Profile,
        operation: Operation,
        send: impl FnOnce() -> F,
    ) -> Result<Option<AuditedProposal>, Error> {
        let scope = self.scope;
        let store = Arc::clone(&self.store);
        let authorization = spawn_blocking(move || {
            store.audit_capture(actor, scope, Event::Authorized { profile, operation })
        })
        .await
        .map_err(|_| Error::Unavailable)?
        .map_err(|error| refusal(&error))?;

        // Neither the audit writer nor a database reader spans the exchange.
        let reply = send().await;
        let store = Arc::clone(&self.store);
        spawn_blocking(move || {
            let (outcome, usage) = match reply {
                Reply::Validated(Some(proposal), usage) => {
                    return AuditedProposal::record(
                        store.as_ref(),
                        actor,
                        scope,
                        authorization,
                        proposal.into(),
                        usage.map(counters),
                    )
                    .map(Some)
                    .map_err(|error| refusal(&error));
                }
                Reply::Validated(None, usage) => (Outcome::Empty, usage),
                Reply::Rejected(usage) => (Outcome::Rejected, usage),
                Reply::Failed => (Outcome::Failed, None),
            };
            store
                .audit_capture(
                    actor,
                    scope,
                    Event::Finished {
                        authorization,
                        outcome,
                        usage: usage.map(counters),
                    },
                )
                .map_err(|error| refusal(&error))?;
            if outcome == Outcome::Empty {
                Ok(None)
            } else {
                Err(Error::Unavailable)
            }
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }
}

fn refusal(error: &CommandFailed<WriteRefusal>) -> Error {
    match error {
        CommandFailed::Rejected(WriteRefusal::CaptureDailyLimit) => Error::DailyLimit,
        CommandFailed::Rejected(WriteRefusal::NotPermitted(_)) => Error::Denied,
        _ => Error::Unavailable,
    }
}

fn counters(usage: Usage) -> ReportedUsage {
    ReportedUsage {
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        cache_creation_input_tokens: usage.cache_creation_input_tokens,
        cache_read_input_tokens: usage.cache_read_input_tokens,
    }
}

enum Reply {
    Validated(Option<Proposal>, Option<Usage>),
    Rejected(Option<Usage>),
    Failed,
}

impl From<Result<PhotoReading, CaptureError>> for Reply {
    fn from(reply: Result<PhotoReading, CaptureError>) -> Self {
        match reply {
            Ok(reading) => Self::Validated(reading.proposal, reading.usage),
            Err(CaptureError::InvalidProposal { usage, .. }) => Self::Rejected(usage),
            Err(CaptureError::Photo(_)) => Self::Failed,
        }
    }
}

impl From<Result<GapOutcome, GapError>> for Reply {
    fn from(reply: Result<GapOutcome, GapError>) -> Self {
        match reply {
            Ok(GapOutcome::Completed { suggestion, usage }) => Self::Validated(suggestion, usage),
            Err(GapError::InvalidProposal { usage, .. } | GapError::OutsideRequest { usage }) => {
                Self::Rejected(usage)
            }
            Err(GapError::Exchange(_)) | Ok(GapOutcome::NotRequested) => Self::Failed,
        }
    }
}
