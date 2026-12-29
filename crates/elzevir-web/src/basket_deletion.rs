// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting a basket from its page (docs/specs/acquisitions/orders.md, item 7): the lines
//! are cancelled first, then the vendor's baskets page says what became of their Items and
//! records. Koha: `basket.pl`, `cud-delete`, and its `cannotdelbiblios`.

use std::collections::BTreeMap;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::baskets::{
    BasketChangeRefusal, BasketCommand, BasketDeleted, BasketDeletion, BasketId, BasketOutput,
};
use elzevir_app::order_lines::LineId;
use elzevir_app::staff::Permission;
use elzevir_web_templates::{I18n, Notice};
use serde::Deserialize;

use crate::AppState;
use crate::baskets::{
    basket_page_of, blocking, open, send, stored_basket, unavailable, vendor_baskets,
};
use crate::circulation::{now, ok, refused};
use crate::order_line_cancel::outcome;
use crate::security::tokens_match;

/// The delete form as posted.
#[derive(Deserialize)]
pub(crate) struct DeleteForm {
    csrf: String,
    row_version: i64,
    #[serde(default)]
    apagar_registros: Option<String>,
    #[serde(default)]
    confirm: Option<String>,
}

/// `POST /equipe/aquisicao/cestas/{id}/apagar` (item 7): deletes the basket, then shows
/// the vendor's baskets with what cancelling its lines did.
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<DeleteForm>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    // The writer checks it too; the page answers as for a page the operator may not use.
    if !tokens_match(&opened.session.csrf, &form.csrf)
        || !opened.session.identity.can(Permission::DeleteBaskets)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = BasketId(id);
    let stored = match stored_basket(&opened, id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    if form.confirm.is_none() {
        let notices = vec![refused(
            state.inner.i18n.get("patron-anonymize-unconfirmed"),
        )];
        return basket_page_of(&state, &opened, stored, None, notices, None).await;
    }
    // The titles, read before the lines go, to name them in the result.
    let titles = match state.order_lines.clone() {
        Some(lines) => match blocking(move || lines.lines(id)).await {
            Ok(lines) => lines
                .into_iter()
                .map(|line| (line.id, line.title))
                .collect(),
            Err(response) => return *response,
        },
        None => BTreeMap::new(),
    };
    let command = BasketCommand::Delete(BasketDeletion {
        id,
        row_version: form.row_version,
        delete_records: form.apagar_registros.is_some(),
        at: now(&state),
    });
    match send(&opened, command).await {
        Ok(Ok(BasketOutput::Deleted(deleted))) => {
            let notices = result(&state.inner.i18n, &deleted, &titles);
            vendor_baskets(&state, &opened, deleted.vendor, notices).await
        }
        Ok(Err(BasketChangeRefusal::Unknown(_))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(refusal)) => {
            basket_page_of(&state, &opened, stored, None, Vec::new(), Some(refusal)).await
        }
        Ok(Ok(_)) => unavailable(),
        Err(response) => *response,
    }
}

/// What deleting did: the basket gone, then what each line's cancelling kept, named by
/// the line's title.
fn result(t: &I18n, deleted: &BasketDeleted, titles: &BTreeMap<LineId, String>) -> Vec<Notice> {
    let mut notices = vec![ok(t.get("basket-deleted"))];
    for line in &deleted.lines {
        let title = titles.get(&line.id).map_or("", String::as_str);
        // The first notice says the line is cancelled, which deleting says for all.
        notices.extend(outcome(t, line).into_iter().skip(1).map(|notice| Notice {
            text: t.get_texts(
                "basket-deleted-line",
                &[("title", title), ("text", notice.text.as_str())],
            ),
            refused: notice.refused,
        }));
    }
    notices
}
