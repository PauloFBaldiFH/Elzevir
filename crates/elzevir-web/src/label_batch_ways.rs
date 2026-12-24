// SPDX-License-Identifier: GPL-3.0-or-later
//! The ways into a label batch from elsewhere: the catalog selection bar and the item
//! batches report send their Items here, a batch is chosen in a short list or a new one
//! made, and the batch opens (docs/specs/catalog/labels.md, item 56).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::batch::selection;
use elzevir_app::label_batches::{
    LabelBatchCommand, LabelBatchId, LabelBatchOutput, LabelBatchRefusal, LabelBatches,
    MAX_DESCRIPTION, offered, selected_items, within_limit,
};
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{I18n, Notice, PrintChoice, StaffLabelBatchChoose};

use crate::circulation::refused;
use crate::item_batches::number;
use crate::label_batches::{LIST, open, page_of, refusal_text, submit};
use crate::print_adjustments::tabs;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Where the ways in send their Items.
pub(crate) const CHOOSE: &str = "/equipe/etiquetas/lotes/adicionar";

/// The chooser's routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(CHOOSE, get(choose).post(add))
}

/// The Items named by `item` fields, in order; `None` when one is not a number.
fn named_items(pairs: &[(String, String)]) -> Option<Vec<ItemId>> {
    pairs
        .iter()
        .filter(|(name, _)| name == "item")
        .map(|(_, value)| value.parse().ok().map(ItemId))
        .collect()
}

/// The Items of the selected families (`head` fields), families in selection order, then
/// the Items named by `item` fields, in order (item 56). 400 when an `item` is not a
/// number.
pub(crate) async fn listed_items(
    state: &AppState,
    pairs: &[(String, String)],
) -> Result<Vec<ItemId>, Box<Response>> {
    let Some(named) = named_items(pairs) else {
        return Err(Box::new(StatusCode::BAD_REQUEST.into_response()));
    };
    let heads = selection(
        pairs
            .iter()
            .filter(|(name, _)| name == "head")
            .map(|(_, value)| value.as_str()),
    );
    let mut items = Vec::new();
    if !heads.is_empty() {
        let listing = Arc::clone(&state.inner.staff_ports.listing);
        match tokio::task::spawn_blocking(move || selected_items(&*listing, &heads)).await {
            Ok(Ok(found)) => items = found,
            _ => return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
        }
    }
    items.extend(named);
    Ok(items)
}

/// The chooser with `items`, the batch `chosen` (none for a new one) and `notices`.
async fn chooser(
    state: &AppState,
    session: &ActiveSession,
    batches: Arc<dyn LabelBatches>,
    items: &[ItemId],
    chosen: Option<LabelBatchId>,
    description: String,
    notices: Vec<Notice>,
) -> Response {
    let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || batches.label_batches()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let stored = offered(stored);
    // With no choice made yet, the most recently changed batch is offered first.
    let chosen = chosen.or_else(|| stored.first().map(|batch| batch.id));
    let mut choices: Vec<PrintChoice> = stored
        .iter()
        .map(|batch| PrintChoice {
            value: batch.id.0.to_string(),
            label: batch_label(t, batch.id, batch.description.as_deref(), batch.entries),
            selected: Some(batch.id) == chosen,
        })
        .collect();
    choices.push(PrintChoice {
        value: "new".to_owned(),
        label: t.get("label-batches-new"),
        selected: chosen.is_none(),
    });
    render(&StaffLabelBatchChoose {
        t,
        csrf: &session.csrf,
        tabs: tabs(t, session, LIST),
        notices,
        count: t.get_numbers(
            "label-batch-choose-items",
            &[("count", number(items.len()))],
        ),
        items: items.iter().map(|item| item.0).collect(),
        choices,
        description,
        limit: MAX_DESCRIPTION,
    })
}

/// "12 · Doação (40 entries)" for the short list.
fn batch_label(t: &I18n, id: LabelBatchId, description: Option<&str>, entries: usize) -> String {
    let entries = t.get_numbers("label-batches-entries", &[("entries", number(entries))]);
    match description {
        Some(description) => format!("{} · {description} ({entries})", id.0),
        None => format!("{} ({entries})", id.0),
    }
}

/// `GET /equipe/etiquetas/lotes/adicionar?head=…&item=…`: the Items of the selected
/// families, then the Items named, and the short list of batches (item 56).
async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let (session, batches) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let items = match listed_items(&state, &pairs).await {
        Ok(items) => items,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notices = match within_limit(0, &items) {
        _ if items.is_empty() => vec![refused(t.get("label-batch-choose-none"))],
        Ok(_) => Vec::new(),
        Err(refusal) => vec![refused(refusal_text(t, refusal))],
    };
    chooser(
        &state,
        &session,
        batches,
        &items,
        None,
        String::new(),
        notices,
    )
    .await
}

/// `POST /equipe/etiquetas/lotes/adicionar`: adds the Items to the batch chosen, or to a
/// new one, and opens it at its last page (item 56). A refusal shows the chooser again.
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, batches) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let field = |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map_or("", |(_, value)| value.as_str())
    };
    if !tokens_match(&session.csrf, field("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(items) = named_items(&pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let description = field("description").to_owned();
    let chosen = match field("batch") {
        "new" => None,
        number => match number.parse() {
            Ok(number) => Some(LabelBatchId(number)),
            Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        },
    };
    let command = match chosen {
        Some(batch) => LabelBatchCommand::Add {
            batch,
            items: items.clone(),
        },
        None => LabelBatchCommand::Create {
            description: Some(description.clone()),
            items: items.clone(),
        },
    };
    let t = &state.inner.i18n;
    let refusal = match submit(&session, Arc::clone(&batches), command).await {
        Ok(Ok(LabelBatchOutput::Changed(changed))) => {
            return Redirect::to(&format!(
                "{}?adicionados={}",
                page_of(changed.batch),
                changed.added
            ))
            .into_response();
        }
        Ok(Ok(LabelBatchOutput::Deleted(_))) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        Ok(Err(refusal)) => refusal,
        Err(response) => return *response,
    };
    // A batch deleted meanwhile leaves the choice to be made again.
    let chosen = chosen.filter(|_| !matches!(refusal, LabelBatchRefusal::UnknownBatch(_)));
    let notices = vec![refused(refusal_text(t, refusal))];
    chooser(
        &state,
        &session,
        batches,
        &items,
        chosen,
        description,
        notices,
    )
    .await
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::ItemId;

    use super::named_items;

    fn pairs(fields: &[(&str, &str)]) -> Vec<(String, String)> {
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_items_named_keep_their_order_and_a_bad_number_is_refused() {
        let named = named_items(&pairs(&[("item", "7"), ("head", "w1"), ("item", "3")]));
        assert_eq!(named, Some(vec![ItemId(7), ItemId(3)]));
        assert_eq!(named_items(&pairs(&[("item", "x")])), None);
        assert_eq!(named_items(&pairs(&[])), Some(Vec::new()));
    }
}
