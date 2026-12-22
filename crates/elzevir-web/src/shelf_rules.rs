// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item is kept once it passes the desk: its rules, on the page of the status
//! names, and what the check-in says of it (docs/specs/circulation/lost-items.md, item 2b).

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{CodeLists, Place};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError};
use elzevir_app::desk_statuses::DeskMoment;
use elzevir_app::shelf_rules::{PlaceGiven, PlaceHad, ShelfMove, ShelfRule, ShelfRuleChange};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, SublocationId};
use elzevir_web_templates::{
    ChoiceGroup, ContentChoice, I18n, Notice, ShelfRuleLine, ShelfRulePart,
};
use serde::Deserialize;

use crate::AppState;
use crate::circulation::{ok, refusal_notices, refused};
use crate::circulation_rules::Names;
use crate::desk_statuses::{code, moment, moment_key};
use crate::item_status::{Typed, names_page, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;

const ANY: &str = "todos";
const NOWHERE: &str = "sem";
const OWN: &str = "proprio";

/// A rule written or taken out.
#[derive(Deserialize)]
pub(crate) struct ShelfForm {
    csrf: String,
    /// `devolucao` or `emprestimo`.
    momento: String,
    /// The branch and the Items, such as `2:todos`, `2:sem` or `2:15`.
    de: String,
    /// `proprio`, `sem` or the location.
    #[serde(default)]
    para: String,
    /// Whether the Items keep their own location.
    #[serde(default)]
    passagem: Option<String>,
    #[serde(default)]
    remove: Option<String>,
}

impl ShelfForm {
    fn items(&self) -> Option<(BranchId, PlaceHad)> {
        let (branch, items) = self.de.split_once(':')?;
        let items = match items {
            ANY => PlaceHad::Any,
            NOWHERE => PlaceHad::Nowhere,
            place => PlaceHad::At(SublocationId(place.parse().ok()?)),
        };
        Some((BranchId(branch.parse().ok()?), items))
    }

    fn change(&self) -> Option<ShelfRuleChange> {
        let moment = moment(&self.momento)?;
        let (branch, from) = self.items()?;
        if self.remove.is_some() {
            return Some(ShelfRuleChange::Remove {
                moment,
                branch,
                from,
            });
        }
        let to = match self.para.as_str() {
            OWN => PlaceGiven::Own,
            NOWHERE => PlaceGiven::Nowhere,
            place => {
                let place = SublocationId(place.parse().ok()?);
                if self.passagem.is_some() {
                    PlaceGiven::Passing(place)
                } else {
                    PlaceGiven::At(place)
                }
            }
        };
        Some(ShelfRuleChange::Set(ShelfRule {
            moment,
            branch,
            from,
            to,
        }))
    }
}

/// The value of the Items a rule is about, as the form sends it.
fn items_value(branch: BranchId, from: PlaceHad) -> String {
    match from {
        PlaceHad::Any => format!("{}:{ANY}", branch.0),
        PlaceHad::Nowhere => format!("{}:{NOWHERE}", branch.0),
        PlaceHad::At(place) => format!("{}:{}", branch.0, place.0),
    }
}

fn name_of(places: &[Place<SublocationId>], id: SublocationId) -> String {
    places
        .iter()
        .find(|place| place.id == id)
        .map(|place| place.name.clone())
        .unwrap_or_default()
}

fn items_name(t: &I18n, names: &Names, from: PlaceHad) -> String {
    match from {
        PlaceHad::Any => t.get("shelf-rule-any"),
        PlaceHad::Nowhere => t.get("shelf-rule-nowhere"),
        PlaceHad::At(place) => name_of(&names.locations, place),
    }
}

fn line(t: &I18n, names: &Names, rule: &ShelfRule) -> ShelfRuleLine {
    ShelfRuleLine {
        moment: code(rule.moment),
        moment_name: t.get(moment_key(rule.moment)),
        branch_name: names.branch(t, Some(rule.branch)),
        items: items_value(rule.branch, rule.from),
        items_name: items_name(t, names, rule.from),
        to_name: match rule.to {
            PlaceGiven::Nowhere => t.get("shelf-rule-no-location"),
            PlaceGiven::Own => t.get("shelf-rule-own"),
            PlaceGiven::At(place) => name_of(&names.locations, place),
            PlaceGiven::Passing(place) => t.get_with(
                "shelf-rule-in-passing",
                "place",
                &name_of(&names.locations, place),
            ),
        },
    }
}

/// The locations of each branch, under its name, after the choices of `first`.
fn groups(
    names: &Names,
    chosen: &str,
    first: impl Fn(BranchId) -> Vec<(String, String)>,
    value: impl Fn(BranchId, SublocationId) -> String,
) -> Vec<ChoiceGroup> {
    names
        .branches
        .iter()
        .map(|branch| {
            let places = names
                .locations
                .iter()
                .filter(|place| place.branch == branch.id)
                .map(|place| (value(branch.id, place.id), place.name.clone()));
            ChoiceGroup {
                label: branch.name.clone(),
                choices: first(branch.id)
                    .into_iter()
                    .chain(places)
                    .map(|(value, label)| ContentChoice {
                        selected: value == chosen,
                        value,
                        label,
                    })
                    .collect(),
            }
        })
        .filter(|group| !group.choices.is_empty())
        .collect()
}

/// The section of the rules, with what was typed after a refusal.
pub(crate) fn part(
    t: &I18n,
    session: &ActiveSession,
    names: &Names,
    rules: &[ShelfRule],
    typed: Option<&ShelfForm>,
) -> ShelfRulePart {
    let (from, to) = typed.map_or(("", ""), |form| (form.de.as_str(), form.para.as_str()));
    ShelfRulePart {
        lines: rules.iter().map(|rule| line(t, names, rule)).collect(),
        lending: typed.is_some_and(|form| moment(&form.momento) == Some(DeskMoment::CheckOut)),
        from: groups(
            names,
            from,
            |branch| {
                [PlaceHad::Any, PlaceHad::Nowhere]
                    .map(|items| (items_value(branch, items), items_name(t, names, items)))
                    .into()
            },
            |branch, place| items_value(branch, PlaceHad::At(place)),
        ),
        to: groups(names, to, |_| Vec::new(), |_, place| place.0.to_string()),
        anywhere: [(OWN, "shelf-rule-own"), (NOWHERE, "shelf-rule-no-location")]
            .map(|(value, name)| ContentChoice {
                value: value.to_owned(),
                label: t.get(name),
                selected: to == value,
            })
            .into(),
        passing: typed.is_some_and(|form| form.passagem.is_some()),
        refused: typed.is_some(),
        locked: crate::staff_bar::locked(t, session, Permission::CirculationPolicy),
    }
}

/// `POST /equipe/circulacao/situacoes/lugares`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ShelfForm>,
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
    let Some(change) = form.change() else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let actor = session.identity.id;
    let command = CirculationCommand::ChangeShelfRule(change);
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
    names_page(&state, &session, statuses, (notices, Typed::Shelf(form))).await
}

/// Where the check-in sends the Item, for the desk.
pub(crate) async fn moved_notice(state: &AppState, moved: Option<ShelfMove>) -> Option<Notice> {
    let moved = moved?;
    let catalog = std::sync::Arc::clone(&state.inner.opac.catalog);
    let codes: CodeLists = tokio::task::spawn_blocking(move || catalog.codes())
        .await
        .ok()?
        .ok()?;
    let t = &state.inner.i18n;
    let named = |place: Option<SublocationId>| {
        place.map_or_else(
            || t.get("shelf-rule-no-location"),
            |place| codes.location(place).to_owned(),
        )
    };
    Some(ok(t.get_texts(
        "checkin-place-moved",
        &[("from", &named(moved.from)), ("to", &named(moved.to))],
    )))
}
