// SPDX-License-Identifier: GPL-3.0-or-later
//! A value read from the database and kept until the database changes
//! (docs/performance/2026-12-otimizacao.md, step 5): small lists that nearly every screen
//! reads and that change a few times a year, such as the names of branches and shelving
//! places.

use std::sync::{Mutex, PoisonError};

/// The last value read, with the database's version when it was read
/// ([`crate::ReadPool::data_version`]).
pub(crate) struct Versioned<T> {
    kept: Mutex<Option<(i64, T)>>,
}

impl<T> Default for Versioned<T> {
    fn default() -> Self {
        Self {
            kept: Mutex::new(None),
        }
    }
}

impl<T: Clone> Versioned<T> {
    /// The value kept for `version`, or what `read` answers, kept from then on. `version`
    /// must have been read before calling, so a commit in between is noticed by the next
    /// caller. `read` runs outside the lock: two callers may both read after a change,
    /// and both keep what the database then holds.
    pub(crate) fn get<E>(&self, version: i64, read: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        // A poisoned lock only means a reader panicked while cloning; what is kept is
        // whole or absent.
        let kept = self
            .kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|(at, _)| *at == version)
            .map(|(_, value)| value.clone());
        if let Some(value) = kept {
            return Ok(value);
        }
        let value = read()?;
        *self.kept.lock().unwrap_or_else(PoisonError::into_inner) = Some((version, value.clone()));
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_read_once_for_each_version() {
        let kept = Versioned::default();
        let reads = std::cell::Cell::new(0);
        let read = || {
            reads.set(reads.get() + 1);
            Ok::<_, ()>(reads.get())
        };
        assert_eq!(kept.get(7, read), Ok(1));
        assert_eq!(kept.get(7, read), Ok(1));
        assert_eq!(kept.get(8, read), Ok(2));
        assert_eq!(kept.get(8, read), Ok(2));
    }

    #[test]
    fn a_failed_read_keeps_nothing() {
        let kept = Versioned::default();
        assert_eq!(
            kept.get(1, || Err::<i32, _>("unreadable")),
            Err("unreadable")
        );
        assert_eq!(kept.get(1, || Ok::<_, &str>(5)), Ok(5));
    }
}
