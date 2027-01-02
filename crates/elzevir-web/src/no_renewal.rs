// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items whose loans are not renewed, on the page of the status names
//! (docs/specs/circulation/renewal.md, item 9b).

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::Place;
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError};
use elzevir_app::item_status::{StatusKind, StatusName};
use elzevir_app::no_renewal::{NoRenewal, NoRenewalChange};
use elzevir_app::order_line_items::ON_ORDER;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{CollectionId, PolicyId, SublocationId};
use elzevir_web_templates::{ChoiceGroup, ContentChoice, I18n, NoRenewalPart};
use serde::Deserialize;

use crate::AppState;
use crate::circulation::{ok, refusal_notices, refused};
use crate::circulation_rules::Names;
use crate::item_status::{Typed, generic_key, label, names_page, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;

const LOCATION: &str = "localizacao";
const COLLECTION: &str = "colecao";
const POLICY: &str = "politica";

/// Items put on the list or taken out.
#[derive(Deserialize)]
pub(crate) struct NoRenewalForm {
    csrf: String,
    /// What the Items have, such as `colecao:4`, `localizacao:` or `damaged:1`.
    itens: String,
    #[serde(default)]
    remove: Option<String>,
}

/// What the Items have, as the form sends it.
fn code(items: NoRenewal) -> String {
    let status = |kind: StatusKind, status: i64| format!("{}:{status}", kind.code());
    match items {
        NoRenewal::Location(None) => format!("{LOCATION}:"),
        NoRenewal::Location(Some(place)) => format!("{LOCATION}:{}", place.0),
        NoRenewal::Collection(None) => format!("{COLLECTION}:"),
        NoRenewal::Collection(Some(collection)) => format!("{COLLECTION}:{}", collection.0),
        NoRenewal::Policy(policy) => format!("{POLICY}:{}", policy.0),
        NoRenewal::Lost(number) => status(StatusKind::Lost, number),
        NoRenewal::Damaged(number) => status(StatusKind::Damaged, number),
        NoRenewal::Withdrawn(number) => status(StatusKind::Withdrawn, number),
        NoRenewal::NotForLoan(number) => status(StatusKind::NotForLoan, number),
    }
}

/// The condition of a status; `None` for one no rule is about.
const fn of_status(kind: StatusKind, number: i64) -> Option<NoRenewal> {
    Some(match kind {
        StatusKind::Lost => NoRenewal::Lost(number),
        StatusKind::Damaged => NoRenewal::Damaged(number),
        StatusKind::Withdrawn => NoRenewal::Withdrawn(number),
        StatusKind::NotForLoan => NoRenewal::NotForLoan(number),
        StatusKind::Restricted => return None,
    })
}

/// The condition the form asks for; `None` when it is not one of the page's.
fn asked(written: &str) -> Option<NoRenewal> {
    let (what, id) = written.split_once(':')?;
    let id: Option<i64> = if id.is_empty() {
        None
    } else {
        Some(id.parse().ok()?)
    };
    match what {
        LOCATION => Some(NoRenewal::Location(id.map(SublocationId))),
        COLLECTION => Some(NoRenewal::Collection(id.map(CollectionId))),
        POLICY => Some(NoRenewal::Policy(PolicyId(id?))),
        kind => of_status(StatusKind::from_code(kind)?, id?),
    }
}

/// The place with its branch, since two branches may have one of the same name.
fn place_name<Id: PartialEq + Copy>(names: &Names, places: &[Place<Id>], id: Id) -> String {
    let Some(place) = places.iter().find(|place| place.id == id) else {
        return String::new();
    };
    let branch = names.branches.iter().find(|row| row.id == place.branch);
    match branch {
        Some(branch) => format!("{} ({})", place.name, branch.name),
        None => place.name.clone(),
    }
}

/// Which Items a condition is about, in words.
pub(crate) fn name(t: &I18n, names: &Names, statuses: &[StatusName], items: NoRenewal) -> String {
    let marked = |kind, number| {
        t.get_with(
            "no-renewal-status",
            "status",
            &label(t, statuses, kind, number),
        )
    };
    match items {
        NoRenewal::Location(None) => t.get("no-renewal-no-location"),
        NoRenewal::Location(Some(place)) => t.get_with(
            "no-renewal-location",
            "place",
            &place_name(names, &names.locations, place),
        ),
        NoRenewal::Collection(None) => t.get("no-renewal-no-collection"),
        NoRenewal::Collection(Some(collection)) => t.get_with(
            "no-renewal-collection",
            "place",
            &place_name(names, &names.collections, collection),
        ),
        NoRenewal::Policy(policy) => t.get_with(
            "no-renewal-policy",
            "policy",
            &names.policy(t, Some(policy)),
        ),
        NoRenewal::Lost(number) => marked(StatusKind::Lost, number),
        NoRenewal::Damaged(number) => marked(StatusKind::Damaged, number),
        NoRenewal::Withdrawn(number) => marked(StatusKind::Withdrawn, number),
        NoRenewal::NotForLoan(number) => marked(StatusKind::NotForLoan, number),
    }
}

/// The section of the list, with what was chosen after a refusal.
pub(crate) fn part(
    t: &I18n,
    session: &ActiveSession,
    (statuses, names): (&[StatusName], &Names),
    listed: &[NoRenewal],
    typed: Option<&NoRenewalForm>,
) -> NoRenewalPart {
    let chosen = typed.map_or("", |form| form.itens.as_str());
    let choice = |items: NoRenewal, label: String| ContentChoice {
        selected: code(items) == chosen,
        value: code(items),
        label,
    };
    let group = |key: &str, choices: Vec<ContentChoice>| ChoiceGroup {
        label: t.get(key),
        choices,
    };
    let mut options = vec![
        group(
            "no-renewal-group-collections",
            std::iter::once(choice(
                NoRenewal::Collection(None),
                t.get("no-renewal-no-collection"),
            ))
            .chain(names.collections.iter().map(|place| {
                choice(
                    NoRenewal::Collection(Some(place.id)),
                    place_name(names, &names.collections, place.id),
                )
            }))
            .collect(),
        ),
        group(
            "no-renewal-group-locations",
            std::iter::once(choice(
                NoRenewal::Location(None),
                t.get("no-renewal-no-location"),
            ))
            .chain(names.locations.iter().map(|place| {
                choice(
                    NoRenewal::Location(Some(place.id)),
                    place_name(names, &names.locations, place.id),
                )
            }))
            .collect(),
        ),
        group(
            "no-renewal-group-policies",
            names
                .policies
                .iter()
                .map(|policy| choice(NoRenewal::Policy(policy.id), policy.name.clone()))
                .collect(),
        ),
    ];
    options.extend(StatusKind::IN_RULES.map(|kind| {
        let mut numbers = vec![1];
        if kind == StatusKind::NotForLoan {
            numbers.push(ON_ORDER);
        }
        numbers.extend(
            statuses
                .iter()
                .filter(|name| name.kind == kind)
                .map(|name| name.number),
        );
        numbers.sort_unstable();
        numbers.dedup();
        group(
            generic_key(kind),
            numbers
                .into_iter()
                .filter_map(|number| {
                    let items = of_status(kind, number)?;
                    Some(choice(items, label(t, statuses, kind, number)))
                })
                .collect(),
        )
    }));
    NoRenewalPart {
        lines: listed
            .iter()
            .map(|items| (code(*items), name(t, names, statuses, *items)))
            .collect(),
        options,
        refused: typed.is_some(),
        locked: crate::staff_bar::locked(t, session, Permission::CirculationPolicy),
    }
}

/// `POST /equipe/circulacao/situacoes/renovacao`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<NoRenewalForm>,
) -> Response {
    let (session, loans, statuses) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !session.identity.can(Permission::CirculationPolicy) {
        return crate::refusal::lacks(&[Permission::CirculationPolicy]);
    }
    let Some(items) = asked(&form.itens) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let actor = session.identity.id;
    let command = CirculationCommand::ChangeNoRenewal(NoRenewalChange {
        items,
        renews: form.remove.is_some(),
    });
    let done = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let notices = match done {
        Ok(Ok(_)) => {
            let saved = vec![ok(t.get("desk-status-saved"))];
            return names_page(&state, &session, statuses, (saved, Typed::Nothing)).await;
        }
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_notices(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    names_page(
        &state,
        &session,
        statuses,
        (notices, Typed::NoRenewal(form)),
    )
    .await
}
