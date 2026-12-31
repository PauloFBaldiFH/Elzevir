// SPDX-License-Identifier: GPL-3.0-or-later
//! Tells the search, every hour, of the subscribed titles whose access began or ended
//! (docs/specs/acquisitions/electronic-resources.md, item 41).

use std::sync::Arc;

use elzevir_app::modules::{Module, ModuleSettings as _};
use elzevir_app::online_collection::OnlineCollection as _;
use elzevir_app::tasks::{TaskEnd, TaskSwitch};
use elzevir_store::ElzevirStore;
use jiff::civil::Date;

/// Whether the library has the module on.
pub(crate) fn asked(store: &ElzevirStore) -> TaskSwitch {
    let Ok(modules) = store.modules() else {
        return TaskSwitch::Unread;
    };
    let is_on = |state: &elzevir_app::modules::ModuleState| {
        state.module == Module::ElectronicResources && state.on
    };
    if modules.iter().any(is_on) {
        TaskSwitch::On
    } else {
        TaskSwitch::Off
    }
}

/// Looks at every tied title. The history of the tasks says how many records turned, or
/// that it did not go to its end; what was told until then stays told.
pub(crate) async fn follow(store: &Arc<ElzevirStore>, today: Date) -> TaskEnd {
    let store = Arc::clone(store);
    let done = tokio::task::spawn_blocking(move || store.follow_access(today)).await;
    match done {
        Ok(Ok(turned)) => TaskEnd::done(turned),
        _ => TaskEnd::FAILED,
    }
}
