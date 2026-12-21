// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff and patron sessions, held in memory. A restart signs everyone out; persisting
//! sessions comes with the institution lifecycle work (open on demand, close when idle).

pub(crate) mod capture;

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use std::collections::BTreeSet;

use elzevir_app::staff::{Permission, StaffId, StaffIdentity};

use crate::security::random_token;

/// Active sessions of one kind, keyed by an unguessable id stored in a cookie.
pub struct SessionStore<T> {
    active: Mutex<HashMap<String, Session<T>>>,
    idle: Duration,
}

/// The staff's sessions.
pub type Sessions = SessionStore<StaffIdentity>;

type PendingCorrection = Option<(String, Vec<elzevir_app::batch::identifiers::Correction>)>;

struct Session<T> {
    identity: T,
    csrf: String,
    /// The staff session's active branch, once chosen; patron sessions have none.
    branch: Option<i64>,
    last_seen: Instant,
    capture: Option<Box<capture::Held>>,
    correction: PendingCorrection,
    capture_generation: u64,
    reading: Option<capture::Reading>,
}

/// A live session as seen by a request.
#[derive(Debug, Clone)]
pub(crate) struct Live<T> {
    pub(crate) identity: T,
    pub(crate) csrf: String,
    /// The active branch the session chose or started at (docs/specs/operations/
    /// staff-profiles.md, items 50 to 55); `None` until it has one, when the first branch
    /// stands in.
    pub(crate) branch: Option<i64>,
}

/// A live staff session.
pub(crate) type ActiveSession = Live<StaffIdentity>;

impl<T: Clone> SessionStore<T> {
    /// Sessions expire after `idle` without requests.
    #[must_use]
    pub fn new(idle: Duration) -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
            idle,
        }
    }

    /// Starts a session and returns its id.
    pub(crate) fn start(&self, identity: T) -> Result<String, getrandom::Error> {
        self.start_at(identity, None)
    }

    /// Starts a session at `branch` and returns its id.
    pub(crate) fn start_at(
        &self,
        identity: T,
        branch: Option<i64>,
    ) -> Result<String, getrandom::Error> {
        let id = random_token()?;
        let csrf = random_token()?;
        let mut active = self.lock();
        let now = Instant::now();
        active.retain(|_, s| now.duration_since(s.last_seen) < self.idle);
        active.insert(
            id.clone(),
            Session {
                identity,
                csrf,
                branch,
                last_seen: now,
                capture: None,
                correction: None,
                reading: None,
                capture_generation: 0,
            },
        );
        Ok(id)
    }

    /// The session with `id`, if it exists and has not expired; refreshes its idle timer.
    pub(crate) fn touch(&self, id: &str) -> Option<Live<T>> {
        let mut active = self.lock();
        let now = Instant::now();
        let session = active.get_mut(id)?;
        if now.duration_since(session.last_seen) >= self.idle {
            active.remove(id);
            return None;
        }
        session.last_seen = now;
        Some(Live {
            identity: session.identity.clone(),
            csrf: session.csrf.clone(),
            branch: session.branch,
        })
    }

    /// Ends a session.
    pub(crate) fn end(&self, id: &str) {
        self.lock().remove(id);
    }

    /// Counts unexpired sessions without returning identities or extending idle time.
    #[must_use]
    pub fn count(&self) -> usize {
        self.count_at(Instant::now())
    }

    fn count_at(&self, now: Instant) -> usize {
        let mut active = self.lock();
        active.retain(|_, session| now.saturating_duration_since(session.last_seen) < self.idle);
        active.len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Session<T>>> {
        // A poisoned lock means a request panicked mid-update of one entry; the map is
        // still a valid map, and the worst case is one stale session.
        self.active.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SessionStore<elzevir_app::patron_account::PatronIdentity> {
    /// Ends every open session of `patron` but the one with id `keep`
    /// (docs/specs/opac/patron-account.md, item 63).
    pub(crate) fn end_patron_except(&self, patron: elzevir_domain::patron::PatronId, keep: &str) {
        self.lock()
            .retain(|id, session| session.identity.id != patron || id == keep);
    }
}

impl Sessions {
    /// Moves the session `id` of `operator` to `branch`; `false` when the session has
    /// ended or belongs to someone else, and nothing changes.
    pub(crate) fn set_branch(&self, id: &str, operator: &StaffIdentity, branch: i64) -> bool {
        let mut active = self.lock();
        match active.get_mut(id) {
            Some(session)
                if session.last_seen.elapsed() < self.idle && session.identity == *operator =>
            {
                session.branch = Some(branch);
                true
            }
            _ => false,
        }
    }

    /// Replace or consume the pending selection under the same lock as logout.
    pub(crate) fn with_correction<T>(
        &self,
        id: &str,
        operator: &StaffIdentity,
        action: impl FnOnce(&mut PendingCorrection) -> T,
    ) -> Option<T> {
        let mut active = self.lock();
        let session = active.get_mut(id)?;
        if session.last_seen.elapsed() >= self.idle
            || session.identity != *operator
            || !operator.can(Permission::StaffInterface)
            || !operator.can(Permission::Cataloguing)
        {
            return None;
        }
        Some(action(&mut session.correction))
    }

    /// Ends every open session of the `accounts` (docs/specs/operations/staff-profiles.md,
    /// items 14 and 15).
    pub(crate) fn end_accounts(&self, accounts: &[StaffId]) {
        if !accounts.is_empty() {
            self.lock()
                .retain(|_, session| !accounts.contains(&session.identity.id));
        }
    }

    /// Gives the open sessions of the `changed` accounts their new permissions, and ends
    /// those whose account lost the staff interface (docs/specs/operations/staff-profiles.md,
    /// item 7).
    pub(crate) fn follow(&self, changed: &[(StaffId, BTreeSet<Permission>)]) {
        if changed.is_empty() {
            return;
        }
        self.lock().retain(|_, session| {
            let Some((_, permissions)) = changed
                .iter()
                .find(|(staff, _)| *staff == session.identity.id)
            else {
                return true;
            };
            if !permissions.contains(&Permission::Cataloguing) {
                session.capture = None;
                session.correction = None;
                session.reading = None;
                session.capture_generation += 1;
            }
            session.identity.permissions.clone_from(permissions);
            permissions.contains(&Permission::StaffInterface)
        });
    }
}

#[cfg(test)]
mod operational_tests {
    use super::*;
    #[test]
    fn operational_count_does_not_extend_session_idle_time() {
        let sessions = Sessions::new(Duration::from_mins(1));
        let now = Instant::now();
        sessions.lock().insert(
            "fictional-token".to_owned(),
            Session {
                identity: StaffIdentity {
                    id: StaffId(1),
                    login: "fictional".to_owned(),
                    permissions: BTreeSet::default(),
                },
                csrf: "fictional-csrf".to_owned(),
                branch: None,
                last_seen: now,
                capture: None,
                correction: None,
                reading: None,
                capture_generation: 0,
            },
        );
        assert_eq!(sessions.count_at(now + Duration::from_secs(59)), 1);
        assert_eq!(sessions.count_at(now + Duration::from_mins(1)), 0);
    }
}
