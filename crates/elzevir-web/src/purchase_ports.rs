// SPDX-License-Identifier: GPL-3.0-or-later
//! What a purchase keeps beside its order lines, joined for the web state and the router.

use std::sync::Arc;

use axum::Router;

use crate::{
    AppState, order_line_pages, order_sheet_return, purchase_fields, purchase_files,
    purchase_pendings,
};

/// The ports of what a purchase keeps beside its order lines. Without one of them, its
/// pages answer 404.
#[derive(Clone, Default)]
pub(crate) struct PurchasePorts {
    /// The documents of baskets and invoices.
    pub(crate) files: Option<Arc<dyn elzevir_app::purchase_files::PurchaseFiles>>,
    /// The fields the library creates for them.
    pub(crate) fields: Option<Arc<dyn elzevir_app::purchase_fields::PurchaseFields>>,
    /// The fund in view and what waits.
    pub(crate) overview: Option<Arc<dyn elzevir_app::purchase_overview::PurchaseOverview>>,
}

/// The routes of the sheet that comes back and of what a purchase keeps.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .merge(order_sheet_return::routes())
        .merge(purchase_files::routes())
        .merge(purchase_fields::routes())
        .merge(purchase_pendings::routes())
        .merge(order_line_pages::fund_routes())
}
