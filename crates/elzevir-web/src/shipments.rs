// SPDX-License-Identifier: GPL-3.0-or-later
//! "Receive a shipment": a vendor's invoices with what each received, and the form that
//! starts a new one (docs/specs/acquisitions/receiving.md, item 19; Koha: `parcels.pl`).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::invoices::{InvoiceCommand, InvoiceOutput, StoredInvoice};
use elzevir_app::staff::Permission;
use elzevir_app::vendors::VendorId;
use elzevir_web_templates::{InvoiceRow, StaffShipments};
use serde::Deserialize;

use crate::baskets::{blocking, unavailable};
use crate::invoices::{
    Opened, Posted, duplicates, form_view, invoice_page, open, open_to_post, refused_field, row,
    vendor_names, with_status,
};
use crate::serials::patterns::today;
use crate::{AppState, render};

/// Where vendor `id`'s shipments are received.
pub(crate) fn shipments_of(id: VendorId) -> String {
    format!("/equipe/aquisicao/fornecedores/{}/recebimentos", id.0)
}

/// The page's query string.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ShipmentParams {
    /// Lists the closed invoices too.
    #[serde(default)]
    fechadas: Option<String>,
}

/// What the page shows beside its list.
#[derive(Default)]
struct Shown {
    closed: bool,
    refused_field: &'static str,
    refusal: Option<String>,
    duplicates: Vec<StoredInvoice>,
}

/// The vendor's name, or the answer that ends the request when there is no such vendor.
async fn vendor_name(opened: &Opened, vendor: VendorId) -> Result<String, Box<Response>> {
    vendor_names(&opened.vendors)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == vendor)
        .map(|(_, name, _)| name)
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))
}

async fn page(
    state: &AppState,
    opened: &Opened,
    vendor: VendorId,
    posted: &Posted,
    shown: Shown,
) -> Response {
    let name = match vendor_name(opened, vendor).await {
        Ok(name) => name,
        Err(response) => return *response,
    };
    let invoices = Arc::clone(&opened.invoices);
    let staff = opened.session.identity.id;
    let read = blocking(move || {
        let stored = invoices.vendor_invoices(vendor)?;
        let funds = invoices.fund_choices(staff, None)?;
        Ok::<_, elzevir_app::invoices::InvoicesError>((stored, funds))
    })
    .await;
    let (stored, funds) = match read {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let listed: Vec<StoredInvoice> = stored
        .into_iter()
        .filter(|invoice| shown.closed || invoice.state.closed_on().is_none())
        .collect();
    let t = &state.inner.i18n;
    let ids = listed.iter().map(|invoice| invoice.id).collect();
    let mut received = match crate::invoice_lines::received_texts(opened, t, ids).await {
        Ok(received) => received,
        Err(response) => return *response,
    };
    let rows = listed
        .iter()
        .map(|invoice| InvoiceRow {
            received: received.remove(&invoice.id).unwrap_or_default(),
            ..row(t, invoice, &name)
        })
        .collect();
    let notices = shown
        .refusal
        .iter()
        .map(|key| crate::circulation::refused(t.get(key)))
        .collect::<Vec<_>>();
    let page_url = shipments_of(vendor);
    let response = render(&StaffShipments {
        t,
        csrf: &opened.session.csrf,
        heading: t.get_with("shipments-heading", "vendor", &name),
        vendor_href: format!("/equipe/aquisicao/fornecedores/{}", vendor.0),
        notices: notices.clone(),
        rows,
        closed: shown.closed,
        toggle: if shown.closed {
            page_url.clone()
        } else {
            format!("{page_url}?fechadas=1")
        },
        form: form_view(
            t,
            page_url,
            posted,
            &funds,
            shown.refused_field,
            &shown.duplicates,
        ),
    });
    with_status(response, &notices, !shown.duplicates.is_empty())
}

/// The operator who receives, or the answer that ends the request (Koha's `parcels.pl`
/// needs `order_receive`).
fn receiver(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let opened = open(state, headers)?;
    if opened.session.identity.can(Permission::ReceiveOrders) {
        Ok(opened)
    } else {
        Err(Box::new(StatusCode::FORBIDDEN.into_response()))
    }
}

/// `GET /equipe/aquisicao/fornecedores/{id}/recebimentos` (item 19): the vendor's open
/// invoices, or all of them with `?fechadas=1`, and a new invoice's form shipped today.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ShipmentParams>,
) -> Response {
    let opened = match receiver(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let vendor = VendorId(id);
    let posted = Posted::shipped_on(vendor, today(&state));
    let shown = Shown {
        closed: params.fechadas.is_some(),
        ..Shown::default()
    };
    page(&state, &opened, vendor, &posted, shown).await
}

/// `POST /equipe/aquisicao/fornecedores/{id}/recebimentos` (items 1, 3 and 19): creates
/// the invoice, after the warning of a repeated number, and opens it.
pub(crate) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    let opened = match open_to_post(&state, &headers, &posted.csrf, Permission::ReceiveOrders) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let vendor = VendorId(id);
    let posted = posted.of_vendor(vendor);
    let t = &state.inner.i18n;
    let header = match posted.header(t) {
        Ok(header) => header,
        Err(problem) => {
            let shown = Shown {
                refused_field: problem.field,
                refusal: Some(problem.key.to_owned()),
                ..Shown::default()
            };
            return page(&state, &opened, vendor, &posted, shown).await;
        }
    };
    let found = match duplicates(&opened, vendor, &posted, None).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    if !found.is_empty() {
        let shown = Shown {
            duplicates: found,
            ..Shown::default()
        };
        return page(&state, &opened, vendor, &posted, shown).await;
    }
    match crate::invoices::send(&opened, InvoiceCommand::Add { vendor, header }).await {
        Ok(Ok(InvoiceOutput::Saved { id, .. })) => {
            Redirect::to(&format!("{}?salva=1", invoice_page(id))).into_response()
        }
        Ok(Err(refusal)) => {
            let shown = Shown {
                refused_field: refused_field(refusal),
                refusal: Some(refusal.message_key().to_owned()),
                ..Shown::default()
            };
            page(&state, &opened, vendor, &posted, shown).await
        }
        // An add answers only "saved".
        Ok(Ok(_)) => unavailable(),
        Err(response) => *response,
    }
}
