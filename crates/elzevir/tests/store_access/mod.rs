// SPDX-License-Identifier: GPL-3.0-or-later
//! The store opened directly, while no server holds it, to prepare a library or read
//! what a test left. Kept apart so `patrons.rs` stays under the file size limit.

use std::path::Path;

use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::loans::CheckoutRequest;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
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

/// Lends Item `0001` to `patron` at the first branch on `day` (a time with its offset),
/// confirmed and without an exception.
pub(crate) fn lend_first_item(store: &ElzevirStore, patron: i64, day: &str) {
    submit(
        store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(patron),
            barcode: "0001".to_owned(),
            desk: BranchId(1),
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: format!("{day}[America/Sao_Paulo]").parse().unwrap(),
        })),
    );
}
