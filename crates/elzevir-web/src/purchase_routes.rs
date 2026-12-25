// SPDX-License-Identifier: GPL-3.0-or-later
//! The addresses of the basket groups and of the vendors' invoices.

use axum::Router;
use axum::routing::{get, post};

use crate::{
    AppState, basket_group_order, basket_groups, invoice_adjustments, invoice_merge,
    invoice_receiving, invoices, order_receipt_form, shipments,
};

/// The pages of the basket groups of a vendor.
pub(crate) fn basket_group_pages() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/aquisicao/fornecedores/{id}/grupos",
            get(basket_groups::list).post(basket_groups::add),
        )
        .route(
            "/equipe/aquisicao/fornecedores/{id}/grupos/novo",
            get(basket_groups::new),
        )
        .route(
            "/equipe/aquisicao/grupos/{id}",
            get(basket_groups::show).post(basket_groups::save),
        )
        .route(
            "/equipe/aquisicao/grupos/{id}/fechar",
            post(basket_groups::close),
        )
        .route(
            "/equipe/aquisicao/grupos/{id}/reabrir",
            post(basket_groups::reopen),
        )
        .route(
            "/equipe/aquisicao/grupos/{id}/apagar",
            post(basket_groups::delete),
        )
        .route(
            "/equipe/aquisicao/grupos/{id}/pdf",
            get(basket_group_order::pdf),
        )
}

/// The pages of vendors' invoices (docs/specs/acquisitions/receiving.md, item 9).
pub(crate) fn invoice_pages() -> Router<AppState> {
    Router::new()
        .route(invoices::LIST, get(invoices::list))
        .route(
            "/equipe/aquisicao/notas-fiscais/nova",
            get(invoices::new).post(invoices::add),
        )
        .route(
            invoice_merge::MERGE,
            get(invoice_merge::show).post(invoice_merge::merge),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}",
            get(invoices::show).post(invoices::save),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/fechar",
            post(invoices::close),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/reabrir",
            post(invoices::reopen),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/apagar",
            post(invoices::delete),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/ajustes",
            post(invoice_adjustments::add),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/ajustes/{adjustment}",
            post(invoice_adjustments::save),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/receber",
            get(invoice_receiving::show),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/receber/{line}",
            get(order_receipt_form::show).post(order_receipt_form::receive),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/receber/{line}/desfazer",
            post(invoice_receiving::undo),
        )
        .route(
            "/equipe/aquisicao/fornecedores/{id}/recebimentos",
            get(shipments::show).post(shipments::create),
        )
        .route(
            invoice_adjustments::REASONS,
            get(invoice_adjustments::reasons).post(invoice_adjustments::change_reason),
        )
}
