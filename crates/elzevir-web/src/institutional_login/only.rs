// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether the password kept here still opens, or only the institution's sign-in does
//! (docs/specs/operations/institutional-login.md, items 33 to 35).

use std::sync::Arc;

use elzevir_app::sign_in_providers::{ProviderId, SignInProvider};
use elzevir_app::staff::StaffId;
use elzevir_domain::patron::PatronId;

use super::{door, patrons};
use crate::AppState;

/// Whether the right password of `staff` opens nothing, because the account enters by the
/// institution's sign-in alone. `None` when the links cannot be read.
pub(crate) async fn refuses_password_of(state: &AppState, staff: StaffId) -> Option<bool> {
    let Some(login) = state.institution.login.as_ref() else {
        return Some(false);
    };
    let links = Arc::clone(&login.links);
    let instead = tokio::task::spawn_blocking(move || links.instead_of_password(staff))
        .await
        .ok()?
        .ok()?;
    Some(!instead.is_empty() && any(&door::providers(state).await, &instead))
}

/// The same for the password of `patron`.
pub(crate) async fn refuses_patron_password(state: &AppState, patron: PatronId) -> Option<bool> {
    let Some(login) = state.institution.login.as_ref() else {
        return Some(false);
    };
    let links = Arc::clone(&login.patrons);
    let instead = tokio::task::spawn_blocking(move || links.instead_of_password(patron))
        .await
        .ok()?
        .ok()?;
    Some(!instead.is_empty() && any(&patrons::providers(state).await, &instead))
}

/// Whether one of `instead` can be used at this server now. Where none can (no address to
/// come back to, no certificates of the system), refusing the password would leave no way in.
fn any(offered: &[SignInProvider], instead: &[ProviderId]) -> bool {
    offered.iter().any(|one| instead.contains(&one.id))
}
