// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's choices about signing in, handed to what counts refusals and keeps sessions
//! in memory (docs/specs/operations/policy-choices.md, item 48).

use std::sync::Arc;

use elzevir_domain::staff_policy::StaffPolicy;

use crate::AppState;

/// Puts the limits of `policy` in force, for the open sessions and the running counts too.
pub(crate) fn set(state: &AppState, policy: &StaffPolicy) {
    let wrong = policy.wrong_passwords();
    state.inner.staff_sign_ins.wait_after(wrong);
    state.inner.attempts.wait_after(wrong);
    state.inner.sessions.last_for(policy.session_length());
}

/// Reads the choices again, after a change of them and at each staff sign-in that works,
/// which also brings what another process saved. When storage cannot answer, the limits in force stay.
pub(crate) async fn refresh(state: &AppState) {
    let Some(settings) = state.circulation_settings.as_ref().map(Arc::clone) else {
        return;
    };
    let read = tokio::task::spawn_blocking(move || settings.policies_in_force()).await;
    if let Ok(Ok(policies)) = read {
        set(state, &policies.staff);
    }
}
