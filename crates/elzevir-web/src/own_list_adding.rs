// SPDX-License-Identifier: GPL-3.0-or-later
//! "Save to a list" (docs/specs/opac/lists.md, item 19): records from the OPAC's results or
//! a record page go to one of the patron's lists, or to a new one. A visitor who is not
//! signed in signs in first and comes back to this page.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::opac_lists::{MAX_ADDING, list_adding};
use elzevir_app::patron_lists::{
    PatronListChange, PatronListOutput, PatronListRefusal, PatronListsError,
};
use elzevir_app::record_lists::ListId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::{ListName, ListSort};
use elzevir_web_templates::{AddingChoice, Notice, OpacListAdding, RemovableTitle};

use crate::circulation::refused;
use crate::own_lists::{Opened, answered, is_refusal, page_of, send, shared_by};
use crate::patron_login::{current_patron, no_store, sign_in_then};
use crate::security::tokens_match;
use crate::{AppState, render};

/// Where "Save to a list" is.
const ADDING: &str = "/conta/listas/adicionar";
/// The radio button of a new list.
const NEW_LIST: &str = "nova";

/// The page of "Save to a list" (item 19).
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(ADDING, get(choose).post(save))
}

/// The records a request asks to save, once read.
pub(crate) enum Records {
    /// None: "Save selected to a list" with nothing checked.
    Nothing,
    /// A value that is not a record number, or more than [`MAX_ADDING`] records; no page
    /// of ours sends either.
    Malformed,
    /// The records, without repeats, in the order asked.
    Asked(Vec<InstanceId>),
}

/// Reads the repeated `registro` of `pairs`.
pub(crate) fn records(pairs: &[(String, String)]) -> Records {
    let mut asked: Vec<InstanceId> = Vec::new();
    for (_, value) in pairs.iter().filter(|(name, _)| name == "registro") {
        let Ok(id) = value.trim().parse() else {
            return Records::Malformed;
        };
        if !asked.contains(&InstanceId(id)) {
            if asked.len() == MAX_ADDING {
                return Records::Malformed;
            }
            asked.push(InstanceId(id));
        }
    }
    if asked.is_empty() {
        Records::Nothing
    } else {
        Records::Asked(asked)
    }
}

/// This page for `records`, where the sign-in leads back to.
fn address(records: &[InstanceId]) -> String {
    let pairs: Vec<(&str, String)> = records
        .iter()
        .map(|record| ("registro", record.0.to_string()))
        .collect();
    let query = serde_urlencoded::to_string(pairs).unwrap_or_default();
    format!("{ADDING}?{query}")
}

/// The records `pairs` asks for, or the answer that ends the request: 404 while the
/// library keeps no patron lists, 400 for a malformed request, a page that asks to check
/// a title first when none was.
fn asked(state: &AppState, pairs: &[(String, String)]) -> Result<Vec<InstanceId>, Box<Response>> {
    if !state.keeps_patron_lists() {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    }
    match records(pairs) {
        Records::Asked(asked) => Ok(asked),
        Records::Malformed => Err(Box::new(StatusCode::BAD_REQUEST.into_response())),
        Records::Nothing => {
            let t = &state.inner.i18n;
            let mut page = render(&OpacListAdding {
                t,
                csrf: "",
                notice: Some(refused(t.get("opac-list-adding-nothing"))),
                records: Vec::new(),
                lists: Vec::new(),
                chosen: String::new(),
                name: String::new(),
            });
            *page.status_mut() = StatusCode::BAD_REQUEST;
            Err(Box::new(no_store(page)))
        }
    }
}

/// The signed-in patron and the lists, or the sign-in page that comes back to this page
/// for `records`.
fn open(
    state: &AppState,
    headers: &HeaderMap,
    records: &[InstanceId],
) -> Result<Opened, Box<Response>> {
    let Some(lists) = state.patron_lists.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let Some(session) = current_patron(state, headers) else {
        return Err(Box::new(sign_in_then(&address(records))));
    };
    Ok((session, lists))
}

/// The radio button chosen and the new list's name, as the patron left them.
#[derive(Default)]
struct Typed {
    chosen: Option<String>,
    name: String,
}

/// The page for `records` with `notice`; 404 when one of them is unknown or hidden from
/// the OPAC.
async fn adding_page(
    state: &AppState,
    (session, lists): &Opened,
    records: Vec<InstanceId>,
    typed: Typed,
    notice: Option<Notice>,
) -> Response {
    let patron = session.identity.id;
    let index = Arc::clone(&state.inner.opac.index);
    let lists = Arc::clone(lists);
    let read =
        tokio::task::spawn_blocking(move || list_adding(&*lists, &*index, patron, &records)).await;
    let adding = match read {
        Ok(Ok(Some(adding))) => adding,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    // The first list the patron may add to is chosen, else a new list.
    let chosen = typed.chosen.unwrap_or_else(|| {
        adding
            .lists
            .first()
            .map_or_else(|| NEW_LIST.to_owned(), |line| line.id.0.to_string())
    });
    let refusal = is_refusal(notice.as_ref());
    let page = render(&OpacListAdding {
        t,
        csrf: &session.csrf,
        notice,
        records: adding
            .records
            .into_iter()
            .map(|(instance, title)| RemovableTitle {
                instance: instance.0,
                title,
            })
            .collect(),
        lists: adding
            .lists
            .into_iter()
            .map(|line| AddingChoice {
                value: line.id.0.to_string(),
                owner: shared_by(t, line.owner_name.as_deref()),
                name: line.name,
            })
            .collect(),
        chosen,
        name: typed.name,
    });
    answered(page, refusal)
}

/// `GET /conta/listas/adicionar?registro=...`: the records and the lists the patron may
/// add them to, with "New list…" (item 19).
pub(crate) async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let records = match asked(&state, &pairs) {
        Ok(records) => records,
        Err(response) => return *response,
    };
    let opened = match open(&state, &headers, &records) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    adding_page(&state, &opened, records, Typed::default(), None).await
}

/// The change the posted form asks for, or why the new list's name cannot be taken;
/// `None` for a form no page sends.
fn change_of(
    chosen: &str,
    name: &str,
    records: &[InstanceId],
) -> Option<Result<PatronListChange, PatronListRefusal>> {
    let instances = records.to_vec();
    if chosen == NEW_LIST {
        return Some(
            ListName::parse(name)
                .map(|name| PatronListChange::Create {
                    name,
                    sort: ListSort::default(),
                    instances,
                })
                .map_err(PatronListRefusal::Invalid),
        );
    }
    let list = ListId(chosen.parse().ok()?);
    Some(Ok(PatronListChange::Add { list, instances }))
}

/// `POST /conta/listas/adicionar`: saves the records to the list chosen or to a new one,
/// then shows that list (item 19); 404 for a list the patron neither owns nor shares or a
/// record the OPAC does not show, 403 for a shared list only its owner changes.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let records = match asked(&state, &pairs) {
        Ok(records) => records,
        Err(response) => return *response,
    };
    let opened = match open(&state, &headers, &records) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let value = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| name == key)
            .map_or("", |(_, value)| value.as_str())
    };
    if !tokens_match(value("csrf"), &opened.0.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let typed = Typed {
        chosen: Some(value("lista").to_owned()),
        name: value("nome").to_owned(),
    };
    let refusal = match change_of(value("lista"), &typed.name, &records) {
        None => return StatusCode::BAD_REQUEST.into_response(),
        Some(Err(refusal)) => refusal,
        Some(Ok(change)) => match saved(&opened, change).await {
            Ok(response) => return response,
            Err(refusal) => refusal,
        },
    };
    let notice = refused(state.inner.i18n.get(refusal.message_key()));
    adding_page(&state, &opened, records, typed, Some(notice)).await
}

/// Sends `change` and leads to the list it saved to; the refusal a page shows again, or
/// the answer that ends the request.
async fn saved(
    (session, lists): &Opened,
    change: PatronListChange,
) -> Result<Response, PatronListRefusal> {
    Ok(match send(Arc::clone(lists), session, change).await {
        Ok(PatronListOutput::Saved(list)) => {
            Redirect::to(&format!("{}?aviso=adicionados", page_of(list))).into_response()
        }
        Err(PatronListsError::Refused(
            PatronListRefusal::Unknown(_)
            | PatronListRefusal::UnknownInstance(_)
            | PatronListRefusal::LinkGone
            | PatronListRefusal::OwnList(_)
            | PatronListRefusal::AlreadyShared(_)
            | PatronListRefusal::NotSharee(_)
            | PatronListRefusal::OwnerStays(_),
        )) => StatusCode::NOT_FOUND.into_response(),
        Err(PatronListsError::Refused(PatronListRefusal::OwnerOnly(_))) => {
            StatusCode::FORBIDDEN.into_response()
        }
        Err(PatronListsError::Refused(invalid @ PatronListRefusal::Invalid(_))) => {
            return Err(invalid);
        }
        Ok(PatronListOutput::Deleted(_))
        | Err(PatronListsError::Busy | PatronListsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(values: &[&str]) -> Vec<(String, String)> {
        values
            .iter()
            .map(|value| ("registro".to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn records_are_read_without_repeats_and_up_to_the_limit() {
        assert!(matches!(
            records(&pairs(&["7", "3", "7"])),
            Records::Asked(asked) if asked == [InstanceId(7), InstanceId(3)]
        ));
        assert!(matches!(records(&[]), Records::Nothing));
        assert!(matches!(records(&pairs(&["7", "x"])), Records::Malformed));
        let most: Vec<String> = (1..=100).map(|id| id.to_string()).collect();
        let most: Vec<&str> = most.iter().map(String::as_str).collect();
        assert!(matches!(records(&pairs(&most)), Records::Asked(asked) if asked.len() == 100));
        let mut over = most.clone();
        over.push("101");
        assert!(matches!(records(&pairs(&over)), Records::Malformed));
        // A repeat does not count against the limit.
        over.pop();
        over.push("1");
        assert!(matches!(records(&pairs(&over)), Records::Asked(_)));
    }

    #[test]
    fn the_address_carries_every_record() {
        assert_eq!(
            address(&[InstanceId(7), InstanceId(3)]),
            "/conta/listas/adicionar?registro=7&registro=3"
        );
    }

    #[test]
    fn a_new_list_needs_a_name_and_a_list_a_number() {
        let records = [InstanceId(7)];
        assert!(matches!(
            change_of(NEW_LIST, "Férias", &records),
            Some(Ok(PatronListChange::Create { .. }))
        ));
        assert!(matches!(
            change_of(NEW_LIST, "  ", &records),
            Some(Err(PatronListRefusal::Invalid(_)))
        ));
        assert!(matches!(
            change_of("12", "", &records),
            Some(Ok(PatronListChange::Add {
                list: ListId(12),
                ..
            }))
        ));
        assert!(change_of("", "", &records).is_none());
    }
}
