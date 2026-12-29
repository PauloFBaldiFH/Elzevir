// SPDX-License-Identifier: GPL-3.0-or-later
//! Cancelling an order line on its page (docs/specs/acquisitions/orders.md, item 19):
//! the form for staff who manage the basket, open or closed, and what the cancelling did
//! to the line's Items and record. Koha: `cancelorder.pl`.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::baskets::StoredBasket;
use elzevir_app::item_deletion::DeletedResult;
use elzevir_app::order_cancellations::{
    CancelReasonId, Cancellation, CancelledRecord, LineCancel, RecordKept,
};
use elzevir_app::order_lines::{
    LineChangeRefusal, LineCommand, LineId, LineOutput, OrderLines, StoredLine,
};
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_web_templates::{BasketFact, I18n, Notice, OrderLineCancelling};
use serde::Deserialize;

use crate::AppState;
use crate::baskets::{Opened, blocking, manages};
use crate::circulation::{now, ok, refused};
use crate::order_line_pages::{open_line, send, stored_line_page};
use crate::patrons::shown;
use crate::security::tokens_match;

/// The cancel form of `line`, for staff who manage its basket, and the facts of its
/// cancelling once cancelled, or why it is not cancelled once received.
pub(crate) async fn cancelling(
    t: &I18n,
    opened: &Opened,
    lines: &Arc<dyn OrderLines>,
    basket: &StoredBasket,
    line: Option<&StoredLine>,
) -> Result<(Option<OrderLineCancelling>, Vec<BasketFact>), Box<Response>> {
    let Some(line) = line else {
        return Ok((None, Vec::new()));
    };
    let reader = Arc::clone(lines);
    if line.status == LineStatus::Cancelled {
        let id = line.id;
        let Some(cancelled) = blocking(move || reader.cancellation(id)).await? else {
            return Ok((None, Vec::new()));
        };
        let mut facts = vec![BasketFact {
            label: t.get("order-line-cancelled-on"),
            value: shown(t, cancelled.on),
        }];
        if let Some(reason) = cancelled.reason {
            facts.push(BasketFact {
                label: t.get("order-line-cancel-reason"),
                value: reason,
            });
        }
        return Ok((None, facts));
    }
    if !manages(&opened.session, basket) {
        return Ok((None, Vec::new()));
    }
    if line.status == LineStatus::Complete {
        let why = BasketFact {
            label: t.get("order-line-cancel"),
            value: t.get(LineChangeRefusal::CancelReceived.message_key()),
        };
        return Ok((None, vec![why]));
    }
    let reasons = blocking(move || reader.cancel_reasons()).await?;
    let form = OrderLineCancelling {
        action: format!("/equipe/aquisicao/linhas/{}/cancelar", line.id.0),
        row_version: line.row_version,
        reasons: reasons
            .into_iter()
            .map(|reason| (reason.id.0, reason.name))
            .collect(),
        record: line.instance.is_some(),
    };
    Ok((Some(form), Vec::new()))
}

/// The cancel form as posted.
#[derive(Deserialize)]
pub(crate) struct CancelForm {
    csrf: String,
    row_version: i64,
    #[serde(default)]
    motivo: String,
    #[serde(default)]
    apagar_registro: Option<String>,
    #[serde(default)]
    confirm: Option<String>,
}

/// `POST /equipe/aquisicao/linhas/{id}/cancelar` (item 19): cancels the line, then shows
/// its page with what became of its Items and record.
pub(crate) async fn cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<CancelForm>,
) -> Response {
    let (opened, lines, _) = match open_line(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let reason = match form.motivo.trim() {
        "" => None,
        typed => match typed.parse() {
            Ok(reason) => Some(CancelReasonId(reason)),
            Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        },
    };
    let command = LineCommand::Cancel(LineCancel {
        id: LineId(id),
        row_version: form.row_version,
        reason,
        delete_record: form.apagar_registro.is_some(),
        at: now(&state),
    });
    let t = &state.inner.i18n;
    if form.confirm.is_none() {
        let notices = vec![refused(t.get("patron-anonymize-unconfirmed"))];
        return stored_line_page(&state, &opened, lines, LineId(id), notices).await;
    }
    let notices = match send(&opened, &lines, command).await {
        Ok(Ok(LineOutput::Cancelled(done))) => outcome(t, &done),
        Ok(Err(LineChangeRefusal::Unknown(_))) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(refusal)) => vec![refused(t.get(refusal.message_key()))],
        Ok(Ok(_)) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => return *response,
    };
    // Read again: the line is cancelled, or stays as it was.
    stored_line_page(&state, &opened, lines, LineId(id), notices).await
}

/// What the cancelling did, as the page says it. Koha: `cancelorder.pl`'s messages.
pub(crate) fn outcome(t: &I18n, done: &Cancellation) -> Vec<Notice> {
    let mut notices = vec![ok(t.get("order-line-cancelled"))];
    for item in &done.items {
        if let DeletedResult::Refused(reason) = item.result {
            let why = t.get(&format!("item-batches-refusal-{}", reason.name()));
            notices.push(Notice {
                text: t.get_texts(
                    "order-line-cancel-item-kept",
                    &[("item", item.label.as_str()), ("reason", why.as_str())],
                ),
                refused: false,
            });
        }
    }
    match done.record {
        CancelledRecord::Untouched => {}
        CancelledRecord::Deleted { .. } => {
            notices.push(ok(t.get("order-line-cancel-record-deleted")));
        }
        CancelledRecord::Kept { reason, .. } => {
            let why = t.get(&kept_key(reason));
            notices.push(Notice {
                text: t.get_with("order-line-cancel-record-kept", "reason", &why),
                refused: false,
            });
        }
    }
    notices
}

/// The Fluent key of why a record stayed.
fn kept_key(reason: RecordKept) -> String {
    match reason {
        RecordKept::OtherLines => "item-batches-keep-order".to_owned(),
        RecordKept::Items => "order-line-cancel-keep-items".to_owned(),
        RecordKept::Subscription => "item-batches-keep-subscription".to_owned(),
        RecordKept::Catalog(reason) => format!("item-batches-keep-{}", reason.name()),
    }
}
