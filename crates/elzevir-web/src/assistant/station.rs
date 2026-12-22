// SPDX-License-Identifier: GPL-3.0-or-later
//! The model in service for the conversation, which the AI Center opens and closes.

use std::sync::{Arc, PoisonError, RwLock};

use elzevir_app::assistant::host::AssistantHost;

/// The conversation of this institution. Putting another model in it takes effect on the
/// next question, without a restart, and ends the conversations of the one before.
#[derive(Clone, Default)]
pub struct AssistantStation(Arc<RwLock<Option<Arc<dyn AssistantHost>>>>);

impl AssistantStation {
    pub(crate) fn host(&self) -> Option<Arc<dyn AssistantHost>> {
        // Only a whole value is ever stored, so a poisoned lock still holds a good one.
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn put(&self, host: Option<Arc<dyn AssistantHost>>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = host;
    }

    /// Puts a model in service.
    pub fn open(&self, host: Arc<dyn AssistantHost>) {
        self.put(Some(host));
    }

    /// Closes the conversation. The local help and every screen go on.
    pub fn close(&self) {
        self.put(None);
    }

    /// Whether a model is in service.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.host().is_some()
    }
}
