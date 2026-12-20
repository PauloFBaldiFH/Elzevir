// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place the store takes the circulation policy from (ADR 0021, item 1). Every write
//! path that applies policy asks [`circulation_policy`], and the readers ask it through
//! [`CirculationPolicies`], so no channel builds its own.

use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::policy::CirculationPolicies;
use elzevir_domain::policy::CirculationPolicy;

use crate::ElzevirStore;

/// The circulation policy in force: Koha's defaults, until the institution row and the
/// file values reach the resolution (`W1-8a`, pull requests 2b and 3).
pub(crate) const fn circulation_policy() -> CirculationPolicy {
    CirculationPolicy::koha_defaults()
}

impl CirculationPolicies for ElzevirStore {
    fn circulation_policy(&self) -> Result<CirculationPolicy, CirculationDeskError> {
        Ok(circulation_policy())
    }
}
