// SPDX-License-Identifier: GPL-3.0-or-later
//! The store opened directly, while no server holds it, to prepare a library or read
//! what a test left. Kept apart so `patrons.rs` stays under the file size limit.

use std::path::Path;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

pub(crate) fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

pub(crate) fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}
