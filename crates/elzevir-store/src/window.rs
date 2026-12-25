// SPDX-License-Identifier: GPL-3.0-or-later
//! How many commands of bulk work may wait in the writer's queue at once
//! (docs/performance/t-med-01-writer-queue.md).
//!
//! The queue is first in, first out, so a desk waits behind everything that is there. An
//! import hands over thousands of commands, and without a limit of its own it fills the
//! queue and keeps it full.

use std::sync::{Arc, Condvar, Mutex, PoisonError};

/// The places that bulk work shares, however many imports run.
pub(crate) struct Window {
    free: Mutex<usize>,
    freed: Condvar,
}

impl Window {
    pub(crate) fn of(places: usize) -> Arc<Self> {
        Arc::new(Self {
            free: Mutex::new(places),
            freed: Condvar::new(),
        })
    }

    /// Takes a place, waiting for one. It is free again when the [`Place`] is dropped:
    /// when the writer takes the command, or with the queue when the writer is gone, so
    /// whoever waits here always wakes.
    pub(crate) fn enter(self: &Arc<Self>) -> Place {
        let free = self.free.lock().unwrap_or_else(PoisonError::into_inner);
        let mut free = self
            .freed
            .wait_while(free, |free| *free == 0)
            .unwrap_or_else(PoisonError::into_inner);
        *free -= 1;
        Place(Arc::clone(self))
    }
}

/// One command of bulk work in the queue.
pub(crate) struct Place(Arc<Window>);

impl Drop for Place {
    fn drop(&mut self) {
        *self.0.free.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        self.0.freed.notify_one();
    }
}
