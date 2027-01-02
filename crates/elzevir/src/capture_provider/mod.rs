// SPDX-License-Identifier: GPL-3.0-or-later
//! Institution-scoped HTTPS readers for staff catalog capture.

use std::sync::Arc;

use elzevir_ai::{
    Proposal,
    capture::{CaptureError, PhotoReading, read_catalog_photos},
    provider::{
        Usage,
        transport::{HttpsProvider, PhotoError, TransportError},
        valid_model,
    },
    subjects::{SubjectReading, SubjectTerms, read_subject_photos},
    suggestions::{GapError, GapOutcome, suggest_catalog_gaps},
};
use elzevir_app::ai_control::AiCause;
use elzevir_app::{
    ai_center::AiCenterStore as _,
    capture_usage::{
        Allowance, AuditedProposal, Day, Event, Operation, Outcome, Profile, ReportedUsage,
    },
    commands::WriteRefusal,
    staff::StaffId,
};
use elzevir_store::{CommandFailed, ElzevirStore, StoreError};
use elzevir_web::{CaptureApprovalError as Error, PhotoStation};
use jiff::{Timestamp, tz::TimeZone};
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

    /// Open the photo station with these audited readers, from a blocking context.
    /// A text-only configuration leaves the station unchanged.
    ///
    /// # Errors
    /// Fails if the writer's institution binding cannot be read.
    pub fn open(
        self,
        station: &PhotoStation,
        store: Arc<ElzevirStore>,
        quota: Quota,
    ) -> Result<(), StoreError> {
        let Some(vision) = self.vision else {
            return Ok(());
        };
        let audit = Audit::new(Arc::clone(&store), quota)?;
        let scope = audit.scope;
        let client = Arc::new(self.client);
        let profile_of_subjects = vision.clone();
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
        let subjects = {
            let audit = audit.clone();
            let client = Arc::clone(&client);
            move |actor, photos, language| {
                let audit = audit.clone();
                let client = Arc::clone(&client);
                let profile = profile_of_subjects.clone();
                async move {
                    audit
                        .subjects(actor, profile, &client, photos, language)
                        .await
                }
            }
        };
        let Some((model, profile)) = self.text else {
            station.open_review(scope, store, read);
            station.read_subjects(subjects);
            return Ok(());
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
        station.open_suggestions(scope, store, read, suggest);
        station.read_subjects(subjects);
        Ok(())
    }
}

/// Where the daily limits of a request come from.
#[derive(Clone, Debug)]
pub struct Quota {
    /// `ai_daily_limit` of `elzevir.toml`, which has precedence over the screen.
    pub file: Option<u32>,
    /// The library's time zone, which says when a day begins.
    pub zone: TimeZone,
}

impl Quota {
    // Read again at each request, so a change of the limits is in force at once.
    pub(crate) fn allowance(&self, store: &ElzevirStore) -> Result<Allowance, Error> {
        let mut limits = store.ai_settings().map_err(|_| Error::Unavailable)?.limits;
        limits.institution = self.file.or(limits.institution);
        let day = Day::of(Timestamp::now(), &self.zone).map_err(|_| Error::Unavailable)?;
        Ok(Allowance { limits, day })
    }
}

#[derive(Clone)]
struct Audit {
    store: Arc<ElzevirStore>,
    scope: [u8; 16],
    quota: Quota,
}

impl Audit {
    fn new(store: Arc<ElzevirStore>, quota: Quota) -> Result<Self, StoreError> {
        let scope = store.capture_institution()?;
        Ok(Self {
            store,
            scope,
            quota,
        })
    }

    async fn read(
        &self,
        actor: StaffId,
        profile: Profile,
        client: &HttpsProvider,
        photos: Vec<Vec<u8>>,
    ) -> Result<AuditedProposal, Error> {
        let (images, bytes) = size(&photos)?;
        self.exchange(
            actor,
            profile,
            Operation::Photos { images, bytes },
            || async { read_catalog_photos(client, photos).await.into() },
        )
        .await?
        .ok_or(Error::Unreadable)
    }

    /// The headings that the photographs suggest, in `language`; none when there is none.
    async fn subjects(
        &self,
        actor: StaffId,
        profile: Profile,
        client: &HttpsProvider,
        photos: Vec<Vec<u8>>,
        language: String,
    ) -> Result<Vec<String>, Error> {
        let (images, bytes) = size(&photos)?;
        let operation = Operation::Subjects { images, bytes };
        let terms = self
            .exchange(actor, profile, operation, || async {
                read_subject_photos(client, photos, &language).await.into()
            })
            .await?;
        Ok(terms.unwrap_or_default())
    }

    async fn exchange<T: Audited, F: Future<Output = Reply<T>>>(
        &self,
        actor: StaffId,
        profile: Profile,
        operation: Operation,
        send: impl FnOnce() -> F,
    ) -> Result<Option<T::Released>, Error> {
        let scope = self.scope;
        let store = Arc::clone(&self.store);
        let quota = self.quota.clone();
        let authorization = spawn_blocking(move || {
            let event = Event::Authorized {
                profile,
                operation,
                allowance: quota.allowance(&store)?,
            };
            store
                .audit_capture(actor, scope, event)
                .map_err(|error| refusal(&error))
        })
        .await
        .map_err(|_| Error::Unavailable)??;

        // Neither the audit writer nor a database reader spans the exchange.
        let reply = send().await;
        let store = Arc::clone(&self.store);
        spawn_blocking(move || {
            let mut why = None;
            let (outcome, usage) = match reply {
                Reply::Validated(Some(values), usage) => {
                    let receipt = (actor, scope, authorization);
                    return values
                        .release(store.as_ref(), receipt, usage.map(counters))
                        .map(Some)
                        .map_err(|error| refusal(&error));
                }
                Reply::Validated(None, usage) => (Outcome::Empty, usage),
                Reply::Rejected(usage) => (Outcome::Rejected, usage),
                Reply::Failed(cause) => {
                    why = cause;
                    (Outcome::Failed, None)
                }
                Reply::NotSent(cause) => {
                    why = cause;
                    (Outcome::NotSent, None)
                }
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
                Err(why.map_or(Error::Unavailable, Error::Provider))
            }
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }
}

fn size(photos: &[Vec<u8>]) -> Result<(u8, u32), Error> {
    let images = u8::try_from(photos.len()).map_err(|_| Error::Unreadable)?;
    let bytes = u32::try_from(photos.iter().map(Vec::len).sum::<usize>());
    Ok((images, bytes.map_err(|_| Error::Unreadable)?))
}

/// The operator, the institution and the authorization that an exchange ran under.
type Receipt = (StaffId, [u8; 16], i64);

/// Validated values that leave only after the end of their exchange is in the audit.
trait Audited: Send + 'static {
    type Released: Send + 'static;

    fn release(
        self,
        store: &ElzevirStore,
        receipt: Receipt,
        usage: Option<ReportedUsage>,
    ) -> Result<Self::Released, CommandFailed<WriteRefusal>>;
}

impl Audited for Proposal {
    type Released = AuditedProposal;

    fn release(
        self,
        store: &ElzevirStore,
        (actor, scope, authorization): Receipt,
        usage: Option<ReportedUsage>,
    ) -> Result<AuditedProposal, CommandFailed<WriteRefusal>> {
        AuditedProposal::record(store, actor, scope, authorization, self.into(), usage)
    }
}

impl Audited for SubjectTerms {
    type Released = Vec<String>;

    fn release(
        self,
        store: &ElzevirStore,
        (actor, scope, authorization): Receipt,
        usage: Option<ReportedUsage>,
    ) -> Result<Vec<String>, CommandFailed<WriteRefusal>> {
        let event = Event::Finished {
            authorization,
            outcome: Outcome::Proposed,
            usage,
        };
        store.audit_capture(actor, scope, event)?;
        Ok(self.into_vec())
    }
}

fn refusal(error: &CommandFailed<WriteRefusal>) -> Error {
    match error {
        CommandFailed::Rejected(WriteRefusal::CaptureDailyLimit(reached)) => {
            Error::DailyLimit(*reached)
        }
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

enum Reply<T> {
    Validated(Option<T>, Option<Usage>),
    Rejected(Option<Usage>),
    Failed(Option<AiCause>),
    NotSent(Option<AiCause>),
}

/// [`told`], for a reading of photographs.
fn photo_trouble(error: PhotoError) -> Option<AiCause> {
    match error {
        PhotoError::Exchange(error) => told(error),
        _ => None,
    }
}

/// The cause of a failed exchange that somebody can act on; the others say nothing of use.
fn told(error: TransportError) -> Option<AiCause> {
    let cause = crate::ai_center::failure(error).cause;
    (!matches!(cause, AiCause::Provider | AiCause::Server)).then_some(cause)
}

impl<T> Reply<T> {
    fn of_photos(reply: Result<(Option<T>, Option<Usage>), CaptureError>) -> Self {
        match reply {
            Ok((values, usage)) => Self::Validated(values, usage),
            Err(CaptureError::InvalidProposal { usage, .. }) => Self::Rejected(usage),
            Err(CaptureError::Photo(error)) if error.nothing_sent() => {
                Self::NotSent(photo_trouble(error))
            }
            Err(CaptureError::Photo(error)) => Self::Failed(photo_trouble(error)),
        }
    }
}

impl From<Result<PhotoReading, CaptureError>> for Reply<Proposal> {
    fn from(reply: Result<PhotoReading, CaptureError>) -> Self {
        Self::of_photos(reply.map(|reading| (reading.proposal, reading.usage)))
    }
}

impl From<Result<SubjectReading, CaptureError>> for Reply<SubjectTerms> {
    fn from(reply: Result<SubjectReading, CaptureError>) -> Self {
        Self::of_photos(reply.map(|reading| (reading.terms, reading.usage)))
    }
}

impl From<Result<GapOutcome, GapError>> for Reply<Proposal> {
    fn from(reply: Result<GapOutcome, GapError>) -> Self {
        match reply {
            Ok(GapOutcome::Completed { suggestion, usage }) => Self::Validated(suggestion, usage),
            Err(GapError::InvalidProposal { usage, .. } | GapError::OutsideRequest { usage }) => {
                Self::Rejected(usage)
            }
            Err(GapError::Exchange(error)) if error.nothing_sent() => Self::NotSent(told(error)),
            Ok(GapOutcome::NotRequested) => Self::NotSent(None),
            Err(GapError::Exchange(error)) => Self::Failed(told(error)),
        }
    }
}
