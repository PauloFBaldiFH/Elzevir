// SPDX-License-Identifier: GPL-3.0-or-later
//! Self-service in `switch-from-koha` (docs/specs/circulation/self-service.md, item 17): Koha has
//! no station to bring, but a library whose patrons borrowed on their own device goes on.

use elzevir_app::modules::Module;
use elzevir_app::policy::CirculationPolicies as _;
use elzevir_domain::self_service::OwnDeviceLoans;
use elzevir_store::ElzevirStore;

/// Turns the module on when the preferences brought the choice, and says so.
pub(crate) fn run(store: &ElzevirStore) -> Result<String, String> {
    let policy = store.circulation_policy().map_err(|e| e.to_string())?;
    if policy.own_device_loans().value == OwnDeviceLoans::Off {
        return Ok(String::new());
    }
    crate::koha_cash_cli::turn_on(store, Module::SelfService)?;
    Ok("the module of self-service is on: patrons borrow on their own device\n".to_owned())
}
