// SPDX-License-Identifier: GPL-3.0-or-later
//! Transient photographic evidence owned by a live cataloger session.

use super::CaptureRevision;
use super::{CaptureApprovalError as Error, REVIEW_LIFE, Sessions, editable, random_id};
use elzevir_app::capture_confirmation::{ApprovalTicket, Confirmation, PrepareError};
use elzevir_app::capture_lookup::{
    CaptureCatalog, LocalCandidates, LookupError, PhotographicLookup, lookup_photograph,
};
use elzevir_app::capture_matches::{CaptureMatches, MatchSnapshot};
use elzevir_app::capture_review::CaptureReview;
use elzevir_app::capture_selection::FieldChoices;
use elzevir_app::capture_usage::AuditedProposal;
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::drafts::DraftSource;
use elzevir_app::staff::StaffId;
use elzevir_domain::capture::{CaptureFields, GapRequest, MissingWorkFields};
use std::sync::Arc;
use std::time::Instant;

/// Keep receipts with the exact evidence returned by the institution adapter.
#[derive(Clone)]
pub(crate) enum Evidence {
    Plain(Arc<CaptureFields>),
    Audited(Arc<AuditedProposal>),
}

impl From<CaptureFields> for Evidence {
    fn from(fields: CaptureFields) -> Self {
        Self::Plain(Arc::new(fields))
    }
}

impl From<AuditedProposal> for Evidence {
    fn from(proposal: AuditedProposal) -> Self {
        Self::Audited(Arc::new(proposal))
    }
}

impl Evidence {
    fn fields_for(&self, actor: StaffId, scope: [u8; 16]) -> Result<Arc<CaptureFields>, Error> {
        match self {
            Self::Plain(fields) => Ok(Arc::clone(fields)),
            Self::Audited(p) => p.fields_for(actor, scope).ok_or(Error::Unavailable),
        }
    }
}

pub(in crate::session) struct Reading {
    pub(super) id: [u8; 16],
    pub(super) institution: [u8; 16],
    pub(super) deadline: Instant,
    evidence: Evidence,
    page: Option<([u8; 16], Arc<PhotographicLookup>)>,
    comparison: Option<Box<Comparison>>,
}

// The application queries configured sources immediately after a successful local read.
// Recheck access at that boundary in case the session changed during catalog I/O.
struct AuthorizedCatalog<'a, F> {
    catalog: &'a dyn CaptureCatalog,
    current: F,
}

impl<F: Fn() -> bool> CaptureCatalog for AuthorizedCatalog<'_, F> {
    fn isbn_candidates(&self, isbn: &str) -> Result<LocalCandidates, CatalogReadError> {
        let candidates = self.catalog.isbn_candidates(isbn)?;
        if !(self.current)() {
            return Err(CatalogReadError("capture reading expired".into()));
        }
        Ok(candidates)
    }
}

impl Sessions {
    /// Read validated fields outside the session lock after checking access.
    /// The server supplies the institution and the authorized vision operation.
    ///
    /// # Errors
    /// Refuses competing readings, lost access, expired requests and provider failures.
    pub async fn read_capture<F>(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
        read: impl FnOnce() -> F,
    ) -> Result<[u8; 16], Error>
    where
        F: Future<Output = Result<CaptureFields, Error>>,
    {
        self.read_evidence(session, csrf, institution, || async {
            read().await.map(Evidence::from)
        })
        .await
    }

    pub(crate) async fn read_evidence<F>(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
        read: impl FnOnce() -> F,
    ) -> Result<[u8; 16], Error>
    where
        F: Future<Output = Result<Evidence, Error>>,
    {
        let (generation, actor) = self.with_capture(session, csrf, |entry| {
            editable(entry, None)?;
            if entry.reading.is_some() {
                return Err(Error::Stale);
            }
            Ok((entry.capture_generation, entry.identity.id))
        })?;
        let id = random_id()?;
        let deadline = Instant::now() + REVIEW_LIFE;
        let evidence = read().await?;
        let fields = evidence.fields_for(actor, institution)?;
        if fields.observed_title().is_none()
            && fields.contributions.is_empty()
            && fields.isbns.is_empty()
        {
            return Err(Error::Unreadable);
        }
        self.with_capture(session, csrf, |entry| {
            if entry.identity.id != actor
                || entry.capture_generation != generation
                || Instant::now() >= deadline
            {
                return Err(Error::Stale);
            }
            entry.capture_generation += 1;
            entry.reading = Some(Reading {
                id,
                institution,
                deadline,
                evidence,
                page: None,
                comparison: None,
            });
            Ok(id)
        })
    }

    pub(crate) fn current_reading(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
    ) -> Result<Option<[u8; 16]>, Error> {
        self.with_capture(session, csrf, |entry| {
            editable(entry, None)?;
            Ok(entry
                .reading
                .as_ref()
                .filter(|r| r.institution == institution)
                .map(|r| r.id))
        })
    }

    /// Read the original transcription for display or selection.
    ///
    /// # Errors
    /// Refuses stale IDs, a different institution or unauthorized sessions.
    pub fn capture_reading(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
        id: [u8; 16],
    ) -> Result<Arc<CaptureFields>, Error> {
        self.with_capture(session, csrf, |entry| {
            let reading = entry
                .reading
                .as_ref()
                .filter(|r| r.id == id && r.institution == institution)
                .ok_or(Error::Stale)?;
            reading.evidence.fields_for(entry.identity.id, institution)
        })
    }

    /// Look up a printed ISBN through the institution's ports in a blocking context.
    ///
    /// # Errors
    /// Refuses lost authorization, a stale reading, invalid positions and failed reads.
    pub fn lookup_reading(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
        id: [u8; 16],
        position: usize,
        ports: (&dyn CaptureCatalog, Option<&dyn DraftSource>),
    ) -> Result<PhotographicLookup, Error> {
        let fields = self.capture_reading(session, csrf, institution, id)?;
        let (catalog, sources) = ports;
        let guarded = AuthorizedCatalog {
            catalog,
            current: || self.capture_reading(session, csrf, institution, id).is_ok(),
        };
        let result = lookup_photograph((*fields).clone(), position, &guarded, sources);
        self.capture_reading(session, csrf, institution, id)?;
        result.map_err(|error| match error {
            LookupError::InvalidIsbn => Error::Stale,
            LookupError::Catalog(_) => Error::Unavailable,
        })
    }

    /// Bind just the latest result page to the reading, without renewing its deadline.
    pub(crate) fn keep_page(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
        id: [u8; 16],
        page: Arc<PhotographicLookup>,
    ) -> Result<[u8; 16], Error> {
        let key = random_id()?;
        self.with_capture(session, csrf, |entry| {
            let reading = entry
                .reading
                .as_mut()
                .filter(|r| r.id == id && r.institution == institution)
                .ok_or(Error::Stale)?;
            reading.page = Some((key, page));
            reading.comparison = None;
            entry.capture_generation += 1;
            Ok(key)
        })
    }

    pub(crate) fn lookup_page(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
        key: [u8; 16],
    ) -> Result<Arc<PhotographicLookup>, Error> {
        self.with_capture(session, csrf, |entry| {
            entry
                .reading
                .as_ref()
                .filter(|r| r.institution == institution)
                .and_then(|r| r.page.as_ref())
                .filter(|(held, _)| *held == key)
                .map(|(_, page)| Arc::clone(page))
                .ok_or(Error::Stale)
        })
    }

    /// Release a transcription before preparing a review.
    ///
    /// # Errors
    /// Refuses an unauthorized request or a different reading.
    pub fn discard_reading(
        &self,
        session: &str,
        csrf: &str,
        institution: [u8; 16],
        id: [u8; 16],
    ) -> Result<(), Error> {
        self.with_capture(session, csrf, |entry| {
            if !entry
                .reading
                .as_ref()
                .is_some_and(|r| r.id == id && r.institution == institution)
            {
                return Err(Error::Stale);
            }
            entry.reading = None;
            entry.capture_generation += 1;
            Ok(())
        })
    }
}

struct Comparison {
    key: [u8; 16],
    review: Arc<CaptureReview>,
    pending: Option<Duplicate>,
    requested: bool,
    sources: Sources,
}

#[derive(Clone)]
enum Sources {
    Plain(Option<Arc<CaptureFields>>),
    Audited {
        photo: Arc<AuditedProposal>,
        suggestion: Option<Arc<AuditedProposal>>,
    },
}

impl Sources {
    fn new(photo: &Evidence) -> Self {
        match photo {
            Evidence::Plain(_) => Self::Plain(None),
            Evidence::Audited(p) => Self::Audited {
                photo: Arc::clone(p),
                suggestion: None,
            },
        }
    }

    fn retain(&mut self, reply: Evidence) -> Result<(), Error> {
        match (self, reply) {
            (Self::Plain(slot), Evidence::Plain(fields)) => *slot = Some(fields),
            (Self::Audited { suggestion, .. }, Evidence::Audited(p)) => *suggestion = Some(p),
            _ => return Err(Error::Unavailable),
        }
        Ok(())
    }

    fn suggested(&self) -> Option<&CaptureFields> {
        match self {
            Self::Plain(fields) => fields.as_deref(),
            Self::Audited { suggestion, .. } => suggestion.as_ref().map(|p| p.fields()),
        }
    }

    fn confirm(
        &self,
        review: &CaptureReview,
        ticket: ApprovalTicket,
        choices: FieldChoices,
        matches: MatchSnapshot,
        distinct: bool,
    ) -> Result<Confirmation, PrepareError> {
        match self {
            Self::Audited { photo, suggestion } => review.confirm_audited(
                ticket,
                choices,
                photo,
                suggestion.as_deref(),
                matches,
                distinct,
            ),
            Self::Plain(fields) => {
                review.confirm_choices(ticket, choices, fields.as_deref(), matches, distinct)
            }
        }
    }
}

struct Duplicate {
    key: [u8; 16],
    fields: FieldChoices,
    matches: Arc<MatchSnapshot>,
}

pub(crate) enum PreviewStep {
    Matches([u8; 16], Arc<MatchSnapshot>),
    Ready(CaptureRevision),
}

impl Sessions {
    pub(crate) fn keep_comparison(
        &self,
        session: &str,
        csrf: &str,
        scope: [u8; 16],
        page: [u8; 16],
        review: Arc<CaptureReview>,
    ) -> Result<[u8; 16], Error> {
        let key = random_id()?;
        self.with_capture(session, csrf, |entry| {
            let reading = entry
                .reading
                .as_mut()
                .filter(|r| {
                    r.institution == scope && r.page.as_ref().is_some_and(|(k, _)| *k == page)
                })
                .ok_or(Error::Stale)?;
            reading.comparison = Some(Box::new(Comparison {
                key,
                review,
                pending: None,
                requested: false,
                sources: Sources::new(&reading.evidence),
            }));
            entry.capture_generation += 1;
            Ok(key)
        })
    }

    fn with_comparison<T>(
        &self,
        session: &str,
        csrf: &str,
        scope: [u8; 16],
        key: [u8; 16],
        action: impl FnOnce([u8; 16], StaffId, &mut Comparison) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.with_capture(session, csrf, |entry| {
            let reading = entry
                .reading
                .as_mut()
                .filter(|r| r.institution == scope)
                .ok_or(Error::Stale)?;
            let comparison = reading
                .comparison
                .as_deref_mut()
                .filter(|c| c.key == key)
                .ok_or(Error::Stale)?;
            action(reading.id, entry.identity.id, comparison)
        })
    }

    pub(crate) async fn suggest_fields<F>(
        &self,
        session: &str,
        csrf: &str,
        scope: [u8; 16],
        key: [u8; 16],
        ask: impl FnOnce(GapRequest) -> F,
    ) -> Result<Arc<CaptureFields>, Error>
    where
        F: Future<Output = Result<Option<Evidence>, Error>>,
    {
        let request = self.with_comparison(session, csrf, scope, key, |_, _, c| {
            if c.requested {
                return Err(Error::Stale);
            }
            let request = c.review.gap_request().ok_or(Error::Unreadable)?;
            // Even cancellation or a lost response may represent a billable call.
            c.requested = true;
            c.pending = None;
            Ok(request)
        })?;
        let allowed = request.fields();
        let result = ask(request).await;
        self.with_comparison(session, csrf, scope, key, |_, actor, c| {
            let Some(evidence) = result? else {
                return Ok(Arc::new(CaptureFields::default()));
            };
            let fields = evidence.fields_for(actor, scope)?;
            if !fields.isbns.is_empty()
                || (allowed == MissingWorkFields::Contributions && fields.work_title.is_some())
                || (allowed == MissingWorkFields::Title && !fields.contributions.is_empty())
            {
                return Err(Error::Unavailable);
            }
            c.sources.retain(evidence)?;
            Ok(fields)
        })
    }

    // The institution permit serializes comparisons. A discard or permission
    // change can still invalidate the reading during the catalog read.
    pub(crate) fn choose_fields(
        &self,
        session: &str,
        csrf: &str,
        scope: [u8; 16],
        key: [u8; 16],
        fields: impl Clone + Into<FieldChoices>,
        catalog: &dyn CaptureMatches,
    ) -> Result<PreviewStep, Error> {
        let (id, review, sources) =
            self.with_comparison(session, csrf, scope, key, |id, _, c| {
                c.pending = None;
                Ok((id, Arc::clone(&c.review), c.sources.clone()))
            })?;
        let selected =
            review.match_selection(fields.clone().into(), sources.suggested(), catalog)?;
        if selected.matches().candidates.is_empty() {
            return self
                .prepare_reading(session, csrf, scope, id, |ticket| {
                    if matches!(sources, Sources::Plain(_)) {
                        return selected.confirm(ticket, false);
                    }
                    sources.confirm(
                        &review,
                        ticket,
                        fields.into(),
                        selected.matches().clone(),
                        false,
                    )
                })
                .map(PreviewStep::Ready);
        }
        let decision = random_id()?;
        let matches = Arc::new(selected.matches().clone());
        let pending = Duplicate {
            key: decision,
            fields: fields.into(),
            matches: Arc::clone(&matches),
        };
        self.with_comparison(session, csrf, scope, key, |_, _, c| {
            c.pending = Some(pending);
            Ok(PreviewStep::Matches(decision, matches))
        })
    }

    pub(crate) fn distinct_edition(
        &self,
        session: &str,
        csrf: &str,
        scope: [u8; 16],
        key: [u8; 16],
        decision: [u8; 16],
    ) -> Result<PreviewStep, Error> {
        let (id, review, pending, sources) =
            self.with_comparison(session, csrf, scope, key, |id, _, c| {
                let pending = c
                    .pending
                    .take_if(|p| p.key == decision)
                    .ok_or(Error::Stale)?;
                Ok((id, Arc::clone(&c.review), pending, c.sources.clone()))
            })?;
        self.prepare_reading(session, csrf, scope, id, |ticket| {
            sources.confirm(
                &review,
                ticket,
                pending.fields,
                Arc::unwrap_or_clone(pending.matches),
                true,
            )
        })
        .map(PreviewStep::Ready)
    }

    pub(crate) fn pending_preview(
        &self,
        session: &str,
        csrf: &str,
        scope: [u8; 16],
    ) -> Result<Option<CaptureRevision>, Error> {
        self.with_capture(session, csrf, |entry| {
            Ok(entry
                .capture
                .as_ref()
                .filter(|held| !held.committed && held.command.ticket().institution == scope)
                .map(|held| held.key))
        })
    }
}
