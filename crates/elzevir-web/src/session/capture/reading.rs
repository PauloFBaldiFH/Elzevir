// SPDX-License-Identifier: GPL-3.0-or-later
//! Transient photographic evidence owned by a live cataloger session.

use super::{CaptureApprovalError as Error, REVIEW_LIFE, Sessions, editable, random_id};
use elzevir_app::capture_lookup::{
    CaptureCatalog, LocalCandidates, LookupError, PhotographicLookup, lookup_photograph,
};
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::drafts::DraftSource;
use elzevir_domain::capture::CaptureFields;
use std::sync::Arc;
use std::time::Instant;

pub(in crate::session) struct Reading {
    pub(super) id: [u8; 16],
    pub(super) institution: [u8; 16],
    pub(super) deadline: Instant,
    fields: Arc<CaptureFields>,
    page: Option<([u8; 16], Arc<PhotographicLookup>)>,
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
        let generation = self.with_capture(session, csrf, |entry| {
            editable(entry, None)?;
            if entry.reading.is_some() {
                return Err(Error::Stale);
            }
            Ok(entry.capture_generation)
        })?;
        let id = random_id()?;
        let deadline = Instant::now() + REVIEW_LIFE;
        let fields = Arc::new(read().await?);
        if fields.observed_title().is_none()
            && fields.contributions.is_empty()
            && fields.isbns.is_empty()
        {
            return Err(Error::Unreadable);
        }
        self.with_capture(session, csrf, |entry| {
            if entry.capture_generation != generation || Instant::now() >= deadline {
                return Err(Error::Stale);
            }
            entry.capture_generation += 1;
            entry.reading = Some(Reading {
                id,
                institution,
                deadline,
                fields,
                page: None,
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
            Ok(Arc::clone(&reading.fields))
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
