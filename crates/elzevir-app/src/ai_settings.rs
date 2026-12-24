// SPDX-License-Identifier: GPL-3.0-or-later
//! Institution choice for the next staff server start.
use crate::{ai_center::AiFunction, capture_usage::Day, staff::StaffId};

/// Revision zero uses the file default. Later revisions explicitly select a profile or off.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Selection {
    /// Expected revision when saving.
    pub revision: i64,
    /// Host profile fingerprint, never configuration text.
    pub profile: Option<String>,
}

impl Selection {
    /// Use the file default only while there is no administrative decision.
    #[must_use]
    pub fn effective<'a>(&'a self, default: Option<&'a str>) -> Option<&'a str> {
        if self.revision == 0 {
            default
        } else {
            self.profile.as_deref()
        }
    }
}

/// Failures safe to report to an administrator.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// The account no longer administers this institution.
    #[error("administration required")]
    Denied,
    /// Another save has committed since display.
    #[error("reload capture settings")]
    Stale,
    /// The institution could not read or commit the choice.
    #[error("capture settings unavailable")]
    Unavailable,
}

/// Activity by the library's day of the authorization. Token sums cover reported counters only.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DailyUsage {
    /// Authorized questions to the assistant.
    pub questions: u64,
    /// Authorized batches, regardless of the number of photos.
    pub photos: u64,
    /// Authorized missing-field requests.
    pub suggestions: u64,
    /// Authorized attempts that sent nothing. They spend no allowance.
    pub not_sent: u64,
    /// Committed outcomes, including failures.
    pub finished: u64,
    /// Failed exchanges among the committed outcomes.
    pub failed: u64,
    /// Outcomes with provider counters.
    pub reported: u64,
    /// Sum of everything the model read, from the provider's cache or not.
    pub input_tokens: u128,
    /// What of it came from the cache.
    pub cached_tokens: u128,
    /// Sum of reported outputs.
    pub output_tokens: u128,
}

/// What one person asked of one function in a period.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonUsage {
    /// Login of the account. `None`: the account no longer exists.
    pub login: Option<String>,
    /// The function.
    pub function: AiFunction,
    /// Exchanges that may have reached the provider.
    pub exchanges: u64,
    /// Those that brought no usable answer.
    pub failed: u64,
    /// Those whose tokens the provider reported. The others are unknown, never zero.
    pub reported: u64,
    /// Sum of everything the model read, from the provider's cache or not.
    pub input_tokens: u128,
    /// What of it came from the cache.
    pub cached_tokens: u128,
    /// Sum of reported outputs.
    pub output_tokens: u128,
}

/// The selection belongs to the same institution as the audited readers.
pub trait CaptureSettings: Send + Sync {
    /// Aggregate one day's authorizations if this adapter offers usage review.
    ///
    /// # Errors
    /// Never substitute zero for unavailable audit data.
    fn daily_usage(&self, _day: Day) -> Result<Option<DailyUsage>, SettingsError> {
        Ok(None)
    }

    /// The use of each person and function in some days, by login and function. Attempts
    /// that sent nothing are left out.
    ///
    /// # Errors
    /// Never substitute zero for unavailable audit data.
    fn usage_by_person(&self, period: Day) -> Result<Vec<PersonUsage>, SettingsError>;

    /// Read the persisted choice.
    ///
    /// # Errors
    /// Storage failure. Never substitute the default on error.
    fn selection(&self) -> Result<Selection, SettingsError>;

    /// Commit a host-validated choice through the writer.
    ///
    /// # Errors
    /// Refuses revoked permissions, stale edits and uncommitted writes.
    fn select(&self, actor: StaffId, choice: Selection) -> Result<(), SettingsError>;
}
