// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items aside for a period, set aside by their barcode
//! (docs/specs/circulation/course-reserves.md, items 15, 16 and 21).

use std::collections::HashSet;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{CodeLists, Place};
use elzevir_app::courses::{CourseCommand, CourseError, ITEMS_PAGE_SIZE, ItemAside, Offering};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, PolicyId, SublocationId,
};
use elzevir_domain::course_rule::{CourseChange, OfferingId};
use elzevir_web_templates::{
    AsideRow, CashFact, ChangingItem, CourseChoice, CourseChoices, I18n, Notice, OfferingPage,
    url_encode,
};
use serde::Deserialize;

use super::words::{days, period, said, state as state_text};
use super::{
    PATH, Port, answered, around, counted, course_address, failed, go, is_gone, keeps, notice,
    offering_address, opened, there, with,
};
use crate::AppState;
use crate::circulation::ok;
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// What the address asks for: the page, the Item whose rule changes, and what the next Item
/// starts with.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    pagina: Option<usize>,
    exemplar: Option<i64>,
    politica: String,
    localizacao: String,
    colecao: String,
}

impl Asked {
    fn page(&self) -> usize {
        self.pagina.unwrap_or(1).max(1)
    }

    fn change(&self) -> CourseChange {
        change((&self.politica, &self.localizacao, &self.colecao))
    }
}

/// The rule three fields choose; an empty one leaves the Item's own value.
fn change((policy, location, collection): (&str, &str, &str)) -> CourseChange {
    CourseChange {
        policy: policy.parse().ok().map(PolicyId),
        location: location.parse().ok().map(SublocationId),
        collection: collection.parse().ok().map(CollectionId),
    }
}

fn choices(codes: &CodeLists, chosen: CourseChange) -> CourseChoices {
    CourseChoices {
        policies: codes
            .policies
            .iter()
            .map(|one| CourseChoice {
                id: one.id.0,
                name: one.name.clone(),
                selected: Some(one.id) == chosen.policy,
            })
            .collect(),
        locations: by_branch(codes, &codes.locations, |id| {
            (id.0, Some(*id) == chosen.location)
        }),
        collections: by_branch(codes, &codes.collections, |id| {
            (id.0, Some(*id) == chosen.collection)
        }),
    }
}

/// The places of a list, under the name of their branch.
fn by_branch<Id>(
    codes: &CodeLists,
    places: &[Place<Id>],
    choice: impl Fn(&Id) -> (i64, bool),
) -> Vec<(String, Vec<CourseChoice>)> {
    codes
        .branches
        .iter()
        .map(|branch| {
            let of_branch = |one: &&Place<Id>| one.branch == branch.id;
            let of_branch = places.iter().filter(of_branch).map(|one| {
                let (id, selected) = choice(&one.id);
                CourseChoice {
                    id,
                    name: one.name.clone(),
                    selected,
                }
            });
            (branch.name.clone(), of_branch.collect::<Vec<_>>())
        })
        .filter(|(_, places)| !places.is_empty())
        .collect()
}

/// `GET /equipe/circulacao/cursos/ofertas/{offering}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, None) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = OfferingId(number);
    let notice = notice(&state, &headers, &session, &offering_address(id));
    page(&state, (&session, &port), id, &asked, notice).await
}

/// The course's name, the period, and what is on the page asked for.
type Read = (String, Offering, elzevir_app::courses::AsidePage);

async fn read(port: &Port, id: OfferingId, offset: usize) -> Result<Read, Box<Response>> {
    let read = with(port, move |port| {
        let Some(offering) = port.offering(id)? else {
            return Ok(None);
        };
        let course = port.course(offering.course)?;
        let items = port.aside(id, offset)?;
        Ok(course.map(|course| (course.details.title(), offering, items)))
    });
    there(read.await)
}

/// The records the reading list of the period asks for, for who keeps it. None for the
/// others, and when it cannot be read: the page is about the Items.
async fn listed(
    state: &AppState,
    session: &ActiveSession,
    offering: OfferingId,
) -> Option<HashSet<InstanceId>> {
    let lists = state.modules.reading_lists().cloned()?;
    if !keeps(state, session) {
        return None;
    }
    let entries = tokio::task::spawn_blocking(move || lists.entries(offering))
        .await
        .ok()?
        .ok()?;
    Some(
        entries
            .into_iter()
            .flat_map(|entry| entry.editions)
            .collect(),
    )
}

async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    id: OfferingId,
    asked: &Asked,
    notice: Option<Notice>,
) -> Response {
    let page = asked.page();
    let offset = (page - 1).saturating_mul(ITEMS_PAGE_SIZE);
    let (course, offering, items) = match read(port, id, offset).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let catalog = std::sync::Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(codes)) = tokio::task::spawn_blocking(move || catalog.codes()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let listed = listed(state, session, id).await;
    let t = &state.inner.i18n;
    let sets_aside = session.identity.can(Permission::CourseItemsAdd);
    let refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let url = offering_address(id);
    let changing = asked
        .exemplar
        .filter(|_| sets_aside)
        .and_then(|item| items.items.iter().find(|one| one.item.0 == item))
        .map(|one| ChangingItem {
            id: one.item.0,
            label: format!("{} · {}", label(one), one.title),
            // What was typed, when it came back refused, or what the period says now.
            choices: choices(&codes, if refused { asked.change() } else { one.change }),
        });
    let (previous, next) = around((page, ITEMS_PAGE_SIZE, items.total), |page| {
        format!("{url}?pagina={page}")
    });
    let page = OfferingPage {
        t,
        csrf: &session.csrf,
        title: format!("{course} · {}", period(t, &offering.details)),
        course_url: course_address(offering.course),
        notice,
        facts: facts(t, &offering, crate::patrons::today(state)),
        keeps: keeps(state, session),
        sets_aside,
        takes_out: session.identity.can(Permission::CourseItemsRemove),
        choices: choices(&codes, asked.change()),
        changing,
        total: counted(t, "courses-items-total", items.total),
        rows: items
            .items
            .iter()
            .map(|one| AsideRow {
                unlisted: listed
                    .as_ref()
                    .filter(|listed| !listed.contains(&one.instance))
                    .map(|_| one.instance.0),
                ..row(t, &codes, one, (&url, page))
            })
            .collect(),
        page,
        previous,
        next,
        url,
    };
    answered(&page, refused)
}

fn facts(t: &I18n, offering: &Offering, today: jiff::civil::Date) -> Vec<CashFact> {
    let details = &offering.details;
    let places = details.places.map(|n| n.to_string()).unwrap_or_default();
    [
        ("courses-state", state_text(t, offering, today)),
        ("courses-days", days(t, details.first, details.last)),
        ("courses-instructors", details.instructors.join(", ")),
        ("courses-places", places),
        ("courses-public-note", details.public_note.clone()),
        ("courses-staff-note", details.staff_note.clone()),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .map(|(key, value)| CashFact {
        label: t.get(key),
        value,
    })
    .collect()
}

/// The Item by its barcode, or by its number when it has none.
fn label(one: &ItemAside) -> String {
    one.barcode
        .clone()
        .unwrap_or_else(|| one.item.0.to_string())
}

fn row(t: &I18n, codes: &CodeLists, one: &ItemAside, (url, page): (&str, usize)) -> AsideRow {
    let none = || t.get("courses-item-no-value");
    let location =
        |id: Option<SublocationId>| id.map_or_else(none, |id| codes.location(id).to_owned());
    let collection =
        |id: Option<CollectionId>| id.map_or_else(none, |id| codes.collection(id).to_owned());
    let mut changes = Vec::new();
    if let Some(policy) = one.change.policy {
        changes.push((
            t.get("courses-policy"),
            codes.policy(one.own.policy).to_owned(),
            codes.policy(policy).to_owned(),
        ));
    }
    if one.change.location.is_some() {
        changes.push((
            t.get("courses-location"),
            location(one.own.location),
            location(one.change.location),
        ));
    }
    if one.change.collection.is_some() {
        changes.push((
            t.get("courses-collection"),
            collection(one.own.collection),
            collection(one.change.collection),
        ));
    }
    let barcode = label(one);
    AsideRow {
        id: one.item.0,
        href: format!(
            "/equipe/circulacao/exemplar?codigo={}",
            url_encode(&barcode)
        ),
        barcode,
        title: one.title.clone(),
        call_number: one.call_number.clone().unwrap_or_default(),
        branch: codes.branch(BranchId(one.home.0)).to_owned(),
        changes,
        edit: format!("{url}?pagina={page}&exemplar={}", one.item.0),
        unlisted: None,
    }
}

/// What a person sent.
#[derive(Debug, Deserialize)]
pub(super) struct Typed {
    csrf: String,
    /// `separar`, `mudar` or `tirar`.
    acao: String,
    #[serde(default)]
    codigo: String,
    #[serde(default)]
    exemplar: Option<i64>,
    #[serde(default)]
    pagina: Option<usize>,
    #[serde(default)]
    politica: String,
    #[serde(default)]
    localizacao: String,
    #[serde(default)]
    colecao: String,
}

/// `POST /equipe/circulacao/cursos/ofertas/{offering}`.
pub(super) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    let offering = OfferingId(number);
    let change = change((&typed.politica, &typed.localizacao, &typed.colecao));
    let item = typed.exemplar.map(ItemId);
    let command = match (typed.acao.as_str(), item) {
        ("separar", _) => CourseCommand::SetAside {
            offering,
            barcode: typed.codigo.clone(),
            change,
        },
        ("mudar", Some(item)) => CourseCommand::ChangeRule {
            offering,
            item,
            change,
        },
        ("tirar", Some(item)) => CourseCommand::TakeOut { offering, item },
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let needed = command.permission();
    let (session, port) = match opened(&state, &headers, Some(needed)) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let url = offering_address(offering);
    let page_now = typed.pagina.unwrap_or(1).max(1);
    let done = match &command {
        CourseCommand::SetAside { barcode, .. } => (
            t.get_with("courses-item-aside", "barcode", barcode.trim()),
            // The next one starts with what this one had.
            format!(
                "{url}?politica={}&localizacao={}&colecao={}",
                url_encode(&typed.politica),
                url_encode(&typed.localizacao),
                url_encode(&typed.colecao)
            ),
        ),
        CourseCommand::TakeOut { .. } => (
            t.get("courses-item-taken-out"),
            format!("{url}?pagina={page_now}"),
        ),
        _ => (
            t.get("courses-item-saved"),
            format!("{url}?pagina={page_now}"),
        ),
    };
    let changes_rule = matches!(command, CourseCommand::ChangeRule { .. });
    let actor = session.identity.id;
    match with(&port, move |port| port.change_course(actor, command)).await {
        Ok(_) => go(&state, (&headers, &session), &done.1, ok(done.0)),
        Err(CourseError::Refused(refusal)) => {
            let notice = said(t, &refusal);
            if is_gone(&refusal) {
                return go(&state, (&headers, &session), PATH, notice);
            }
            let asked = Asked {
                pagina: typed.pagina,
                exemplar: typed.exemplar.filter(|_| changes_rule),
                politica: typed.politica,
                localizacao: typed.localizacao,
                colecao: typed.colecao,
            };
            page(&state, (&session, &port), offering, &asked, Some(notice)).await
        }
        Err(error) => failed(&error, &[needed]),
    }
}
