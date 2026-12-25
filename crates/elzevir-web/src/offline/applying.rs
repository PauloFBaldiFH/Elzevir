// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying what was received, which goes on whether or not a browser waits
//! (docs/specs/circulation/offline.md, items 18 and 30).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use elzevir_app::offline::{LineState, LinesAsked, OfflineError};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;

use super::{Desks, with};
use crate::AppState;

/// How long the button waits for the lines before the page shows how far they are.
const WAIT: Duration = Duration::from_secs(5);
/// Lines looked at before the server may do something else, or stop.
const SLICE: usize = 25;

/// The branches whose lines this server is applying, so that a page tells an applying that
/// goes on from one that stopped.
#[derive(Debug, Clone, Default)]
pub(super) struct Applying(Arc<Mutex<BTreeSet<i64>>>);

/// The lines of a branch being applied, until dropped.
struct GoingOn {
    all: Applying,
    branch: BranchId,
}

impl Applying {
    pub(super) fn has(&self, branch: BranchId) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&branch.0)
    }

    /// Marks the lines of `branch` as being applied; `None` when they already are.
    fn start(&self, branch: BranchId) -> Option<GoingOn> {
        let new = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(branch.0);
        new.then(|| GoingOn {
            all: self.clone(),
            branch,
        })
    }
}

impl Drop for GoingOn {
    fn drop(&mut self) {
        self.all
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.branch.0);
    }
}

/// Applies what was received at `branch`, and waits for it a few seconds.
pub(super) async fn start(state: &AppState, desks: &Desks, actor: StaffId, branch: BranchId) {
    let (desks, zone) = (desks.clone(), state.inner.config.time_zone.clone());
    let work = tokio::spawn(async move {
        // Another applying of the branch takes these lines too: they are already stored.
        while let Some(going_on) = desks.applying.start(branch) {
            loop {
                let now = jiff::Timestamp::now().to_zoned(zone.clone());
                let slice = with(&desks, move |port| {
                    port.apply_received(actor, branch, &now, SLICE)
                });
                match slice.await {
                    Ok(done) if done.left == 0 => break,
                    Ok(_) => {}
                    // The file's page says that it stopped, and offers to go on.
                    Err(_) => return,
                }
            }
            drop(going_on);
            // A file received between the last slice and the mark's end is not left behind.
            if left(&desks, branch).await.unwrap_or(0) == 0 {
                break;
            }
        }
    });
    // Past the wait the lines go on by themselves, and the page shows how far they are.
    drop(tokio::time::timeout(WAIT, work).await);
}

/// How many lines of `branch` nobody looked at yet.
async fn left(desks: &Desks, branch: BranchId) -> Result<usize, OfflineError> {
    let read = with(desks, move |port| {
        port.offline_lines(LinesAsked {
            branch: Some(branch),
            file: None,
            states: &[LineState::Received],
            offset: 0,
            most: 0,
        })
    });
    Ok(read.await?.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_a_branch_are_applied_once_at_a_time() {
        let applying = Applying::default();
        let first = applying.start(BranchId(1)).unwrap();
        assert!(applying.has(BranchId(1)));
        assert!(applying.start(BranchId(1)).is_none());
        let other = applying.start(BranchId(2));
        assert!(other.is_some());
        drop(first);
        assert!(!applying.has(BranchId(1)) && applying.has(BranchId(2)));
    }
}
