// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging invoices (docs/specs/acquisitions/receiving.md, item 5): the invoices chosen on
//! the list, the one kept with its header form, and the merge.
//!
//! Koha: `acqui/invoices.pl` ("Merge selected invoices") and `acqui/invoice.pl` with
//! `merge`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::invoices::{
    InvoiceChangeRefusal, InvoiceCommand, InvoiceId, InvoiceOutput, InvoicesError, MAX_MERGED,
    StoredInvoice,
};
use elzevir_app::staff::Permission;
use elzevir_app::vendors::VendorId;
use elzevir_web_templates::{InvoiceForm, MergeRow, Notice, StaffInvoiceMerge};

use crate::baskets::{blocking, unavailable};
use crate::circulation::refused;
use crate::invoices::{
    Opened, Posted, invoice_page, open, refused_field, row, vendor_names, with_status,
};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::suggestion_cost::fund_groups;
use crate::{AppState, render};

/// Where invoices are merged.
pub(crate) const MERGE: &str = "/equipe/aquisicao/notas-fiscais/juntar";

/// The invoice ids named by `name` in `pairs`, each once, in their order, at most one more
/// than [`MAX_MERGED`].
fn ids(pairs: &[(String, String)], name: &str) -> Vec<InvoiceId> {
    let mut seen = BTreeSet::new();
    pairs
        .iter()
        .filter(|(key, _)| key == name)
        .filter_map(|(_, value)| value.split(':').next()?.trim().parse().ok())
        .map(InvoiceId)
        .filter(|id| seen.insert(*id))
        .take(MAX_MERGED + 1)
        .collect()
}

/// The value of `name` in `pairs`, if any.
fn value<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// Whether the operator may merge invoices, as `open_to_merge` checks it.
pub(crate) fn merges_invoices(state: &AppState, session: &ActiveSession) -> bool {
    crate::invoices::keeps_invoices(state, session)
        && session.identity.can(Permission::MergeInvoices)
}

/// The operator signed in with `merge_invoices`; or the answer that ends the request.
fn open_to_merge(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let opened = open(state, headers)?;
    if !opened.session.identity.can(Permission::MergeInvoices) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::MergeInvoices,
        ])));
    }
    Ok(opened)
}

/// Reads the invoices `ids` that still exist, in that order.
async fn chosen(opened: &Opened, ids: Vec<InvoiceId>) -> Result<Vec<StoredInvoice>, Box<Response>> {
    let invoices = Arc::clone(&opened.invoices);
    blocking(move || {
        let mut found = Vec::new();
        for id in ids {
            if let Some(stored) = invoices.invoice(id)? {
                found.push(stored);
            }
        }
        Ok::<_, InvoicesError>(found)
    })
    .await
}

/// Why `invoices` cannot be merged, as a Fluent key; `None` when they can.
fn unmergeable(invoices: &[StoredInvoice]) -> Option<&'static str> {
    let first = invoices.first()?;
    if invoices.len() < 2 {
        Some(InvoiceChangeRefusal::MergeAlone.message_key())
    } else if invoices.len() > MAX_MERGED + 1 {
        Some(InvoiceChangeRefusal::MergeTooMany.message_key())
    } else if invoices.iter().any(|other| other.vendor != first.vendor) {
        Some(InvoiceChangeRefusal::MergeVendors.message_key())
    } else if invoices
        .iter()
        .any(|other| other.state.closed_on().is_some() != first.state.closed_on().is_some())
    {
        Some(InvoiceChangeRefusal::MergeStates.message_key())
    } else {
        None
    }
}

/// What the merge page shows besides the invoices.
struct Shown {
    notices: Vec<Notice>,
    posted: Option<Posted>,
    refused_field: &'static str,
}

/// The page for `invoices`, the one `kept` first.
async fn merge_page(
    state: &AppState,
    opened: &Opened,
    mut invoices: Vec<StoredInvoice>,
    kept: Option<InvoiceId>,
    mut shown: Shown,
) -> Response {
    let t = &state.inner.i18n;
    if let Some(position) =
        kept.and_then(|kept| invoices.iter().position(|stored| stored.id == kept))
    {
        let stays = invoices.remove(position);
        invoices.insert(0, stays);
    }
    let vendors = match vendor_names(&opened.vendors).await {
        Ok(vendors) => vendors,
        Err(response) => return *response,
    };
    let names: BTreeMap<VendorId, &str> = vendors
        .iter()
        .map(|(id, name, _)| (*id, name.as_str()))
        .collect();
    let problem = unmergeable(&invoices);
    if let Some(key) = problem
        && shown.notices.is_empty()
    {
        shown.notices.push(refused(t.get(key)));
    }
    let every = invoices
        .iter()
        .map(|stored| format!("nota={}", stored.id.0))
        .collect::<Vec<_>>()
        .join("&");
    let rows = invoices
        .iter()
        .enumerate()
        .map(|(position, stored)| MergeRow {
            invoice: row(
                t,
                stored,
                names.get(&stored.vendor).copied().unwrap_or_default(),
            ),
            keep: (position > 0).then(|| format!("{MERGE}?{every}&manter={}", stored.id.0)),
        })
        .collect();
    let form = match (invoices.first(), problem) {
        (Some(stays), None) => {
            match header_form(opened, stays, shown.posted.take(), shown.refused_field, t).await {
                Ok(form) => Some(form),
                Err(response) => return *response,
            }
        }
        _ => None,
    };
    let response = render(&StaffInvoiceMerge {
        t,
        csrf: &opened.session.csrf,
        notices: shown.notices.clone(),
        rows,
        form,
        kept: invoices.first().map_or(0, |stays| stays.id.0),
        others: invoices
            .iter()
            .skip(1)
            .map(|other| format!("{}:{}", other.id.0, other.row_version))
            .collect(),
    });
    with_status(response, &shown.notices, false)
}

/// The header form of the invoice that stays, with `posted` as typed or its own values.
async fn header_form(
    opened: &Opened,
    stays: &StoredInvoice,
    posted: Option<Posted>,
    refused_field: &'static str,
    t: &elzevir_web_templates::I18n,
) -> Result<InvoiceForm, Box<Response>> {
    let posted = posted.unwrap_or_else(|| Posted::of(t, stays));
    let invoices = Arc::clone(&opened.invoices);
    let staff = opened.session.identity.id;
    let kept = stays.shipping_fund;
    let funds = blocking(move || invoices.fund_choices(staff, kept)).await?;
    Ok(InvoiceForm {
        action: MERGE.to_owned(),
        row_version: Some(stays.row_version),
        vendors: None,
        number: posted.numero.clone(),
        shipped_on: posted.envio.clone(),
        billed_on: posted.cobranca.clone(),
        shipping: posted.frete.clone(),
        funds: fund_groups(t, &funds, &posted.fundo),
        no_fund: posted.fundo.trim().is_empty(),
        refused_field: refused_field.to_owned(),
        duplicates: Vec::new(),
    })
}

/// `GET /equipe/aquisicao/notas-fiscais/juntar?nota=…&manter=…` (item 5): the invoices
/// chosen on the list and the header of the one kept, the first by default.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let opened = match open_to_merge(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let invoices = match chosen(&opened, ids(&pairs, "nota")).await {
        Ok(invoices) => invoices,
        Err(response) => return *response,
    };
    let kept = value(&pairs, "manter")
        .and_then(|id| id.trim().parse().ok())
        .map(InvoiceId);
    let shown = Shown {
        notices: Vec::new(),
        posted: None,
        refused_field: "",
    };
    merge_page(&state, &opened, invoices, kept, shown).await
}

/// `POST /equipe/aquisicao/notas-fiscais/juntar` (item 5): merges the others into the
/// invoice kept, whose header becomes the one typed.
pub(crate) async fn merge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open_to_merge(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted: Posted =
        serde_urlencoded::from_str(&serde_urlencoded::to_string(&pairs).unwrap_or_default())
            .unwrap_or_default();
    if !tokens_match(&opened.session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(kept) = value(&pairs, "manter")
        .and_then(|id| id.trim().parse().ok())
        .map(InvoiceId)
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let others: Vec<(InvoiceId, i64)> = pairs
        .iter()
        .filter(|(key, _)| key == "outra")
        .filter_map(|(_, value)| {
            let (id, version) = value.split_once(':')?;
            Some((
                InvoiceId(id.trim().parse().ok()?),
                version.trim().parse().ok()?,
            ))
        })
        .take(MAX_MERGED + 1)
        .collect();
    let t = &state.inner.i18n;
    let again = |notices: Vec<Notice>, refused_field: &'static str, posted: Posted| Shown {
        notices,
        posted: Some(posted),
        refused_field,
    };
    let chosen_ids = std::iter::once(kept)
        .chain(others.iter().map(|(id, _)| *id))
        .collect();
    let header = match posted.header(t) {
        Ok(header) => header,
        Err(problem) => {
            let invoices = match chosen(&opened, chosen_ids).await {
                Ok(invoices) => invoices,
                Err(response) => return *response,
            };
            let shown = again(vec![refused(t.get(problem.key))], problem.field, posted);
            return merge_page(&state, &opened, invoices, Some(kept), shown).await;
        }
    };
    let command = InvoiceCommand::Merge {
        id: kept,
        row_version: posted.row_version.unwrap_or_default(),
        header,
        others,
    };
    let invoices = Arc::clone(&opened.invoices);
    let staff = opened.session.identity.id;
    match tokio::task::spawn_blocking(move || invoices.change_invoices(staff, command)).await {
        Ok(Ok(InvoiceOutput::Saved { id, .. })) => {
            Redirect::to(&format!("{}?juntada=1", invoice_page(id))).into_response()
        }
        Ok(Err(InvoicesError::Refused(refusal))) => {
            let invoices = match chosen(&opened, chosen_ids).await {
                Ok(invoices) => invoices,
                Err(response) => return *response,
            };
            let shown = again(
                vec![refused(t.get(refusal.message_key()))],
                refused_field(refusal),
                posted,
            );
            merge_page(&state, &opened, invoices, Some(kept), shown).await
        }
        Ok(Ok(_) | Err(InvoicesError::Busy | InvoicesError::Unavailable(_))) | Err(_) => {
            unavailable()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_chosen_invoices_count_once_in_their_order() {
        let chosen = pairs(&[
            ("nota", "3"),
            ("nota", " 1 "),
            ("manter", "1"),
            ("nota", "3"),
            ("nota", "x"),
        ]);
        assert_eq!(ids(&chosen, "nota"), [InvoiceId(3), InvoiceId(1)]);
        assert_eq!(value(&chosen, "manter"), Some("1"));
        let many: Vec<(String, String)> = (0..500)
            .map(|id| ("nota".to_owned(), id.to_string()))
            .collect();
        assert_eq!(ids(&many, "nota").len(), MAX_MERGED + 1);
    }
}
