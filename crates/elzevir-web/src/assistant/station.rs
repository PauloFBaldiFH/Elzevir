// SPDX-License-Identifier: GPL-3.0-or-later
//! The model in service for the conversation, which the AI Center opens and closes.

use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock};

type Host = Arc<dyn AssistantHost>;

#[derive(Default)]
struct Serving {
    library: Option<Host>,
    /// The hosts with a key of the person's own, and whether people may have one
    /// (assistant.md, item 2.11).
    own: BTreeMap<StaffId, Host>,
    own_offered: bool,
}

use elzevir_app::assistant::host::AssistantHost;
use elzevir_app::staff::StaffId;

/// The conversation of this institution. Putting another model in it takes effect on the
/// next question, without a restart, and ends the conversations of the one before.
#[derive(Clone, Default)]
pub struct AssistantStation(Arc<RwLock<Serving>>);

impl AssistantStation {
    fn read<T>(&self, read: impl FnOnce(&Serving) -> T) -> T {
        // Each change below is whole, so a poisoned lock still holds a good value.
        read(&self.0.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn change(&self, change: impl FnOnce(&mut Serving)) {
        change(&mut self.0.write().unwrap_or_else(PoisonError::into_inner));
    }

    /// Who answers this person: the host with their own key, or the library's.
    pub(crate) fn host(&self, who: StaffId) -> Option<Host> {
        self.read(|now| now.own.get(&who).or(now.library.as_ref()).cloned())
    }

    /// Whether people may use keys of their own.
    pub(crate) fn offers_own_keys(&self) -> bool {
        self.read(|now| now.own_offered)
    }

    /// Puts a model in service with the key of the library.
    pub fn open(&self, host: Host) {
        self.change(|now| now.library = Some(host));
    }

    /// Closes the conversation with the key of the library. The local help and every
    /// screen go on.
    pub fn close(&self) {
        self.change(|now| now.library = None);
    }

    /// Lets people use keys of their own, or stops every one of them.
    pub fn offer_own_keys(&self, offered: bool) {
        self.change(|now| {
            now.own_offered = offered;
            if !offered {
                now.own.clear();
            }
        });
    }

    /// Puts a model in service for one person, with their own key, or takes it away.
    pub fn serve(&self, who: StaffId, host: Option<Host>) {
        self.change(|now| match host {
            Some(host) if now.own_offered => {
                now.own.insert(who, host);
            }
            _ => {
                now.own.remove(&who);
            }
        });
    }
}
