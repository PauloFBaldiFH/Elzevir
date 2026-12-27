// SPDX-License-Identifier: GPL-3.0-or-later
//! The profiles a library can start from (docs/specs/operations/library-profiles.md).
//! The table comes from `data/elzevir/library-profiles.json`.

use crate::RuleKind;
pub use crate::generated::library_profiles::{LibraryProfile, NETWORK_STAFF, STARTING_RULES};
use crate::policy_choice::ChoiceKey;

/// What the registry declares of one profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileInfo {
    /// Its stable key, which the command line takes.
    pub key: &'static str,
    /// Whether a librarian of that kind of library read its values; until then they are a
    /// proposal.
    pub checked: bool,
    /// The rules it starts with, for any branch, category and policy.
    pub rules: &'static [(RuleKind, &'static str)],
    /// Its answers to the policy choices, each as the settings row stores it.
    pub choices: &'static [(ChoiceKey, &'static str)],
    /// The staff profiles it offers to create.
    pub staff: &'static [StarterStaff],
    /// The patron categories it offers to create.
    pub categories: &'static [StarterCategory],
}

/// A staff profile a library can start from. Its name is Fluent's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StarterStaff {
    /// Its stable key.
    pub key: &'static str,
    /// The stable names of its permissions; `None` is every one.
    pub permissions: Option<&'static [&'static str]>,
}

/// A patron category a library can start from. Its name is Fluent's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StarterCategory {
    /// Its stable key.
    pub key: &'static str,
    /// How many months an enrolment lasts.
    pub months: u16,
    /// Whether its patrons have guarantors.
    pub guarantors: StarterGuarantors,
    /// Whether its patrons may be guarantors.
    pub may_guarantee: bool,
}

/// Whether the patrons of a category have guarantors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StarterGuarantors {
    /// They have none.
    Never,
    /// They may have some.
    Allowed,
    /// They must have one.
    Required,
}

impl LibraryProfile {
    /// The profile of the stable key `key`.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|profile| profile.info().key == key)
    }
}
