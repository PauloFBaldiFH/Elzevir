// SPDX-License-Identifier: GPL-3.0-or-later
//! The port of the single policy resolution (ADR 0021, item 1): what a channel that does not
//! write (SIP2, the web, the API) asks to show or check the policy in force.

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;

use crate::circulation_rules::CirculationDeskError;

/// Reads the circulation policy in force.
pub trait CirculationPolicies: Send + Sync {
    /// The circulation policy in force now, from the same resolution the store's operations
    /// use.
    ///
    /// # Errors
    ///
    /// When the store cannot be read.
    fn circulation_policy(&self) -> Result<CirculationPolicy, CirculationDeskError>;

    /// The policy in force now for `patron` at `desk`, with the exceptions of the branch that
    /// supplies the rules there and of the patron's category
    /// (docs/specs/operations/policy-choices.md, item 111).
    ///
    /// # Errors
    ///
    /// When the store cannot be read.
    fn circulation_policy_for(
        &self,
        patron: PatronId,
        desk: BranchId,
    ) -> Result<CirculationPolicy, CirculationDeskError>;
}
