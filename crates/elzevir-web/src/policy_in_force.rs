// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation policy the screens follow: the one the operations use, read at each
//! request, so a choice saved in the library's settings applies without a restart
//! (docs/specs/operations/policy-choices.md, items 15 and 29).

use axum::http::StatusCode;
use elzevir_domain::opac_policy::OpacPolicy;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::staff_policy::StaffPolicy;

use crate::AppState;

/// The policy in force now, or 503 when it cannot be read. Without the store of the
/// choices, Koha's defaults.
pub(crate) async fn read(state: &AppState) -> Result<CirculationPolicy, StatusCode> {
    let Some(settings) = state.circulation_settings.clone() else {
        return Ok(CirculationPolicy::koha_defaults());
    };
    match tokio::task::spawn_blocking(move || settings.policy_in_force()).await {
        Ok(Ok(policy)) => Ok(policy),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// The policy of the patron's account in the OPAC in force now, or 503 when it cannot be
/// read. Without the store of the choices, Koha's defaults.
pub(crate) async fn read_opac(state: &AppState) -> Result<OpacPolicy, StatusCode> {
    let Some(settings) = state.circulation_settings.clone() else {
        return Ok(OpacPolicy::koha_defaults());
    };
    match tokio::task::spawn_blocking(move || settings.policies_in_force()).await {
        Ok(Ok(policies)) => {
            // Every request passes here (`opac_closed::gate`).
            state.set_technical(policies.technical);
            Ok(policies.opac)
        }
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// The policy of the staff accounts in force now, or 503 when it cannot be read. Without
/// the store of the choices, Koha's defaults.
pub(crate) async fn read_staff(state: &AppState) -> Result<StaffPolicy, StatusCode> {
    let Some(settings) = state.circulation_settings.clone() else {
        return Ok(StaffPolicy::koha_defaults());
    };
    match tokio::task::spawn_blocking(move || settings.policies_in_force()).await {
        Ok(Ok(policies)) => Ok(policies.staff),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}
