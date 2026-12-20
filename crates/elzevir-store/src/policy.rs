// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place the store takes the circulation policy from (ADR 0021, item 1). A command
//! asks [`crate::WriteTx::circulation_policy`] once and hands the policy down to every step
//! that applies it; the readers ask it through [`CirculationPolicies`], so no channel builds
//! its own.

use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::policy::CirculationPolicies;
use elzevir_domain::policy::{CirculationFile, CirculationPolicy};

use crate::ElzevirStore;

/// The circulation policy in force: the file's values, given when the store opened, over
/// Koha's defaults.
pub(crate) const fn circulation_policy(file: &CirculationFile) -> CirculationPolicy {
    CirculationPolicy::resolve(file)
}

impl CirculationPolicies for ElzevirStore {
    fn circulation_policy(&self) -> Result<CirculationPolicy, CirculationDeskError> {
        Ok(circulation_policy(&self.circulation))
    }
}
