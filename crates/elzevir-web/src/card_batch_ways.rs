// SPDX-License-Identifier: GPL-3.0-or-later
//! The ways into a card batch from the patron pages: the patron search results send every
//! patron found and the patron record sends its patron, a batch is chosen in a short list
//! or a new one made, and the batch opens (docs/specs/circulation/patron-cards.md, item
//! 35).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::card_batches::{
    CardBatchCommand, CardBatchId, CardBatchOutput, CardBatchRefusal, CardBatches, offered,
    within_limit,
};
use elzevir_app::label_batches::MAX_DESCRIPTION;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{I18n, Notice, PrintChoice, StaffCardBatchChoose};

use crate::card_batches::{LIST, entries_text, open, page_of, refusal_text, submit};
use crate::circulation::refused;
use crate::item_batches::number;
use crate::print_adjustments::tabs;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Where the ways in send their patrons.
pub(crate) const CHOOSE: &str = "/equipe/etiquetas/lotes/carteirinhas/adicionar";

/// The chooser's routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(CHOOSE, get(choose).post(add))
}

/// The address that offers `patrons`, in order, to a card batch.
pub(crate) fn choose_url(patrons: impl IntoIterator<Item = i64>) -> String {
    let fields: Vec<String> = patrons
        .into_iter()
        .map(|patron| format!("leitor={patron}"))
        .collect();
    format!("{CHOOSE}?{}", fields.join("&"))
}

/// The patrons named by `leitor` fields, in order; `None` when one is not a number.
pub(crate) fn named_patrons(pairs: &[(String, String)]) -> Option<Vec<PatronId>> {
    pairs
        .iter()
        .filter(|(name, _)| name == "leitor")
        .map(|(_, value)| value.parse().ok().map(PatronId))
        .collect()
}

/// "12 · Turma A (40 entries)" for the short list.
fn batch_label(t: &I18n, id: CardBatchId, description: Option<&str>, entries: usize) -> String {
    let entries = entries_text(t, entries);
    match description {
        Some(description) => format!("{} · {description} ({entries})", id.0),
        None => format!("{} ({entries})", id.0),
    }
}

/// What the chooser shows besides the batches.
struct Offer {
    patrons: Vec<PatronId>,
    chosen: Option<CardBatchId>,
    description: String,
    notices: Vec<Notice>,
}

/// The chooser with the `offer` (item 35).
async fn chooser(
    state: &AppState,
    session: &ActiveSession,
    batches: Arc<dyn CardBatches>,
    offer: Offer,
) -> Response {
    let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || batches.card_batches()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let stored = offered(stored);
    // With no choice made yet, the most recently changed batch is offered first.
    let chosen = offer
        .chosen
        .or_else(|| stored.first().map(|batch| batch.id));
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
        label: t.get("card-batches-new"),
        selected: chosen.is_none(),
    });
    render(&StaffCardBatchChoose {
        t,
        csrf: &session.csrf,
        tabs: tabs(t, session, LIST),
        notices: offer.notices,
        count: t.get_numbers(
            "card-batch-choose-patrons",
            &[("count", number(offer.patrons.len()))],
        ),
        patrons: offer.patrons.iter().map(|patron| patron.0).collect(),
        choices,
        description: offer.description,
        limit: MAX_DESCRIPTION,
    })
}

/// `GET /equipe/etiquetas/lotes/carteirinhas/adicionar?leitor=…`: the patrons named and
/// the short list of batches (item 35).
async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let (session, batches) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(patrons) = named_patrons(&pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let t = &state.inner.i18n;
    let notices = match within_limit(0, &patrons) {
        _ if patrons.is_empty() => vec![refused(t.get("card-batch-choose-none"))],
        Ok(_) => Vec::new(),
        Err(refusal) => vec![refused(refusal_text(t, refusal))],
    };
    let offer = Offer {
        patrons,
        chosen: None,
        description: String::new(),
        notices,
    };
    chooser(&state, &session, batches, offer).await
}

/// `POST /equipe/etiquetas/lotes/carteirinhas/adicionar`: adds the patrons to the batch
/// chosen, or to a new one, and opens it at its last page (item 35). A refusal shows the
/// chooser again.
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
    let Some(patrons) = named_patrons(&pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let description = field("description").to_owned();
    let chosen = match field("batch") {
        "new" => None,
        number => match number.parse() {
            Ok(number) => Some(CardBatchId(number)),
            Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        },
    };
    let command = match chosen {
        Some(batch) => CardBatchCommand::Add {
            batch,
            patrons: patrons.clone(),
        },
        None => CardBatchCommand::Create {
            description: Some(description.trim().to_owned()).filter(|typed| !typed.is_empty()),
            patrons: patrons.clone(),
        },
    };
    let refusal = match submit(&session, Arc::clone(&batches), command).await {
        Ok(Ok(CardBatchOutput::Changed(changed))) => {
            return Redirect::to(&format!(
                "{}?adicionados={}&ausentes={}",
                page_of(changed.batch),
                changed.added,
                changed.gone
            ))
            .into_response();
        }
        Ok(Ok(CardBatchOutput::Deleted(_) | CardBatchOutput::Printed)) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        Ok(Err(refusal)) => refusal,
        Err(response) => return *response,
    };
    // A batch deleted meanwhile leaves the choice to be made again.
    let chosen = chosen.filter(|_| !matches!(refusal, CardBatchRefusal::UnknownBatch(_)));
    let offer = Offer {
        patrons,
        chosen,
        description,
        notices: vec![refused(refusal_text(&state.inner.i18n, refusal))],
    };
    chooser(&state, &session, batches, offer).await
}

#[cfg(test)]
mod tests {
    use elzevir_domain::patron::PatronId;

    use super::{choose_url, named_patrons};

    fn pairs(fields: &[(&str, &str)]) -> Vec<(String, String)> {
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_patrons_named_keep_their_order_and_a_bad_number_is_refused() {
        let named = named_patrons(&pairs(&[("leitor", "7"), ("csrf", "x"), ("leitor", "3")]));
        assert_eq!(named, Some(vec![PatronId(7), PatronId(3)]));
        assert_eq!(named_patrons(&pairs(&[("leitor", "x")])), None);
        assert_eq!(named_patrons(&pairs(&[])), Some(Vec::new()));
        assert_eq!(
            choose_url([7, 3]),
            "/equipe/etiquetas/lotes/carteirinhas/adicionar?leitor=7&leitor=3"
        );
    }
}
