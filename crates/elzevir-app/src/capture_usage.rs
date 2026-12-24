// SPDX-License-Identifier: GPL-3.0-or-later
//! Content-free evidence for authorized catalog assistance.

use crate::{ai_center::AiLimits, staff::StaffId};
use elzevir_domain::capture::CaptureFields;
use jiff::{Timestamp, tz::TimeZone};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// Match an institution profile without persisting its free-text settings.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Profile {
    provider_sha256: String,
    model_sha256: String,
}

impl Profile {
    /// Fingerprint each configured label separately, before queuing the command.
    #[must_use]
    pub fn new(provider: &str, model: &str) -> Self {
        Self {
            provider_sha256: format!("{:x}", Sha256::digest(provider)),
            model_sha256: format!("{:x}", Sha256::digest(model)),
        }
    }
}

/// One day of the library, or some days in a row, as the instants between two midnights.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Day {
    /// First instant.
    pub from: Timestamp,
    /// First instant of the next day.
    pub until: Timestamp,
}

impl Day {
    /// The day of `now` in the library's time zone.
    ///
    /// # Errors
    /// Only at the ends of the calendar.
    pub fn of(now: Timestamp, zone: &TimeZone) -> Result<Self, jiff::Error> {
        let day = now.to_zoned(zone.clone()).date();
        Ok(Self {
            from: day.to_zoned(zone.clone())?.timestamp(),
            until: day.tomorrow()?.to_zoned(zone.clone())?.timestamp(),
        })
    }

    /// The last `days` days of the library, with the day of `now` as the last one.
    ///
    /// # Errors
    /// Only at the ends of the calendar.
    pub fn last(days: u16, now: Timestamp, zone: &TimeZone) -> Result<Self, jiff::Error> {
        let today = Self::of(now, zone)?;
        let back = jiff::Span::new().days(i64::from(days.saturating_sub(1)));
        let first = now.to_zoned(zone.clone()).date().checked_sub(back)?;
        Ok(Self {
            from: first.to_zoned(zone.clone())?.timestamp(),
            until: today.until,
        })
    }
}

/// How many exchanges the library allows on the day of a request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Allowance {
    /// Limits of the institution and of each operator.
    pub limits: AiLimits,
    /// The day the request belongs to.
    pub day: Day,
}

/// Whose limit a refused request reached.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LimitOf {
    /// All the institution's exchanges of the day.
    Institution,
    /// The operator's own exchanges of the day.
    Operator,
}

/// A daily limit that leaves no room for another request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DailyLimit {
    /// Whose limit it is.
    pub of: LimitOf,
    /// Exchanges it allows in a day.
    pub limit: u32,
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
    /// Suggest subject headings from a validated batch. It never supports a capture.
    Subjects {
        /// Number of input photographs.
        images: u8,
        /// Total input bytes before normalization.
        bytes: u32,
    },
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
    /// No usable response, and the request may have left.
    Failed,
    /// Nothing left for the provider, so the attempt spends no allowance.
    NotSent,
}

/// Exact counters from the provider, never estimates. The three of the input add up to
/// everything the model read.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, serde::Deserialize)]
pub struct ReportedUsage {
    /// Input tokens outside the provider's cache.
    pub input_tokens: u64,
    /// Output tokens.
    pub output_tokens: u64,
    /// Input tokens written to the cache, when reported.
    pub cache_creation_input_tokens: Option<u64>,
    /// Input tokens read from the cache, when reported.
    pub cache_read_input_tokens: Option<u64>,
}

impl ReportedUsage {
    /// Everything the model read, from the cache or not.
    #[must_use]
    pub fn input(&self) -> u128 {
        let cache = [
            self.cache_creation_input_tokens,
            self.cache_read_input_tokens,
        ];
        let cache: u128 = cache.into_iter().flatten().map(u128::from).sum();
        u128::from(self.input_tokens) + cache
    }

    /// What of it came from the cache, as far as the provider said.
    #[must_use]
    pub fn cached(&self) -> u128 {
        self.cache_read_input_tokens.map_or(0, u128::from)
    }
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
        /// Checked by the writer and left out of the audit.
        #[serde(skip)]
        allowance: Allowance,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_runs_between_two_midnights_of_the_library() {
        let zone = TimeZone::get("America/Bahia").unwrap();
        // Half past nine in the evening there is already the next day in UTC.
        let day = Day::of("2026-12-22T00:30:00Z".parse().unwrap(), &zone).unwrap();
        assert_eq!(day.from.to_string(), "2026-12-21T03:00:00Z");
        assert_eq!(day.until.to_string(), "2026-12-22T03:00:00Z");
    }

    #[test]
    fn the_last_days_begin_at_a_midnight_and_end_with_today() {
        let zone = TimeZone::get("America/Bahia").unwrap();
        let now = "2026-12-22T00:30:00Z".parse().unwrap();
        let week = Day::last(7, now, &zone).unwrap();
        assert_eq!(week.from.to_string(), "2026-12-15T03:00:00Z");
        assert_eq!(week.until.to_string(), "2026-12-22T03:00:00Z");
        for one in [0, 1] {
            assert_eq!(
                Day::last(one, now, &zone).unwrap(),
                Day::of(now, &zone).unwrap()
            );
        }
    }

    #[test]
    fn a_day_can_have_twenty_three_hours() {
        let zone = TimeZone::get("America/New_York").unwrap();
        let day = Day::of("2026-03-08T12:00:00Z".parse().unwrap(), &zone).unwrap();
        assert_eq!(day.from.until(day.until).unwrap().get_seconds(), 23 * 3600);
    }
}
