// SPDX-License-Identifier: GPL-3.0-or-later
//! A server-held comparison for one publication. Neither input is an authorization.
use super::super::versions::{Change, Command, Impact, Publication, Refusal};
use super::super::{Profile, System};
use super::{AuthorTable, Mapping, Report, Version, check_selected};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Resolve these values from the current installation, never from the upload.
#[derive(Clone, Copy)]
pub enum Baseline<'a> {
    /// First takeover of an existing section from the startup file.
    File(&'a AuthorTable),
    /// A new section. Include the startup file when installed to detect collisions.
    New(Option<&'a AuthorTable>),
    /// Verified selection from the store, already narrowed to one section.
    Managed {
        /// Exact section ID read from the store.
        section: &'a str,
        /// Selection revision, including any intervening rollback.
        revision: i64,
        /// Single verified table.
        table: &'a AuthorTable,
    },
}

/// Rebuild from the resubmitted file and fresh installation state at confirmation.
pub struct Submission<'a> {
    /// Bounded original upload.
    pub bytes: &'a [u8],
    /// Parsing choices and explicit destination section.
    pub mapping: &'a Mapping,
    /// Current ownership and content.
    pub baseline: Baseline<'a>,
    /// Declared source for this publication.
    pub source: &'a str,
    /// Declared edition for this publication.
    pub edition: &'a str,
    /// Declared notation system for this publication.
    pub system: Option<System>,
    /// Current saved layouts.
    pub profiles: &'a BTreeMap<String, Profile>,
}

/// Opaque, ephemeral comparison. Keep it with the reviewing session.
pub struct Review([u8; 32]);

impl Submission<'_> {
    /// Return the report to display and retain only the review on the server.
    ///
    /// # Errors
    /// Refuses an ambiguous baseline, missing destination or ineligible upload.
    pub fn review(&self) -> Result<(Review, Report), Refusal> {
        let (review, report, _) = self.prepare()?;
        Ok((review, report))
    }

    /// The comparison report alone, to explain an upload that cannot be published.
    ///
    /// # Errors
    /// The file-level problem and its record, as in [`super::check`].
    pub fn report(&self) -> Result<Report, (&'static str, u64)> {
        let current = match self.baseline {
            Baseline::File(file) => self.mapping.section.as_deref().and_then(|s| file.select(s)),
            Baseline::New(_) => None,
            Baseline::Managed { table, .. } => Some(table),
        };
        check_selected(self.bytes, self.mapping, current)
    }

    fn prepare(&self) -> Result<(Review, Report, Command), Refusal> {
        let section = self.mapping.section.as_deref().ok_or(Refusal::Invalid)?;
        let (expected, current) = match self.baseline {
            Baseline::File(file) => (0, Some(file.select(section).ok_or(Refusal::Target)?)),
            Baseline::New(file) if file.and_then(|t| t.select(section)).is_none() => (0, None),
            Baseline::Managed {
                section: id,
                revision,
                table,
            } if section == id && revision > 0 => (revision, Some(table)),
            _ => return Err(Refusal::Target),
        };
        let mut report =
            check_selected(self.bytes, self.mapping, current).map_err(|_| Refusal::Invalid)?;
        if current.is_none() {
            report.added = report.accepted;
        }
        let new = Publication {
            version: report.candidate().map_err(|_| Refusal::Invalid)?.clone(),
            source: self.source.to_owned(),
            edition: self.edition.to_owned(),
            system: self.system,
        };
        let prior = current
            .map(Version::capture)
            .transpose()
            .map_err(|_| Refusal::Invalid)?;
        let impact = Impact::review(section, self.profiles).map_err(|_| Refusal::Invalid)?;
        report.impact = Some(impact.clone());
        // Fingerprint the old content even when it already has a stored version.
        let binding = serde_json::to_vec(&(self.mapping, expected, &prior, &new, &impact))
            .map_err(|_| Refusal::Invalid)?;
        let baseline = prior.filter(|_| expected == 0).map(|version| Publication {
            version,
            source: "Startup file".into(),
            edition: "Snapshot before takeover".into(),
            system: None,
        });
        let command = Command {
            section: section.to_owned(),
            expected,
            impact,
            change: Change::Publish {
                new: Box::new(new),
                baseline,
            },
        };
        command.check()?;
        let fingerprint = Sha256::new()
            .chain_update(Sha256::digest(self.bytes))
            .chain_update(binding)
            .finalize();
        Ok((Review(fingerprint.into()), report, command))
    }
}

impl Review {
    /// Reparse and return only a command built from the fresh submission.
    ///
    /// # Errors
    /// Refuses invalid input or a difference from the reviewed state.
    pub fn confirm(&self, input: &Submission<'_>) -> Result<Command, Refusal> {
        let (fresh, _, command) = input.prepare()?;
        if self.0 != fresh.0 {
            return Err(Refusal::Stale);
        }
        Ok(command)
    }
}
