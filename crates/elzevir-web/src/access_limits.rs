// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's choices about its staff accounts, handed to what counts refusals, keeps
//! sessions and draws pages in memory (docs/specs/operations/policy-choices.md, items 48, 61,
//! 67, 69 and 73).

use std::sync::Arc;
use std::sync::atomic::Ordering;

use elzevir_domain::staff_policy::StaffPolicy;

use crate::AppState;

/// Puts `policy` in force, for the open sessions and the running counts too.
pub(crate) fn set(state: &AppState, policy: &StaffPolicy) {
    let wrong = policy.wrong_passwords();
    state.sign_ins.wait_after(wrong);
    state.inner.attempts.wait_after(wrong);
    state.second_factor.set(policy);
    state.inner.sessions.last_for(policy.session_length());
    let sounds = policy.desk_sounds().value;
    state.inner.desk_sounds.store(sounds, Ordering::Relaxed);
    let weekday = policy.first_weekday().value as u8;
    state.inner.first_weekday.store(weekday, Ordering::Relaxed);
    let order = policy.staff_search_order().value;
    state
        .inner
        .staff_search_order
        .store(order as u8, Ordering::Relaxed);
    let own = policy.own_branch_items().value;
    state.inner.own_branch_items.store(own, Ordering::Relaxed);
    let browses = policy.browse_results().value;
    state.inner.browse_results.store(browses, Ordering::Relaxed);
    let last = policy.last_patrons_kept();
    state.inner.last_patrons.store(last, Ordering::Relaxed);
    let patrons = policy.patron_suggestions().value;
    let suggested = &state.inner.patron_suggestions;
    suggested.store(patrons, Ordering::Relaxed);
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
