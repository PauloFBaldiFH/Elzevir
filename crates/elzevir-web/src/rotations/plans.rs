// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/rodizios`: the rotations, their stages and their Items
//! (docs/specs/circulation/rotation.md, items 2 to 5, 14 and 15).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::rotations::{
    ROTATION_PAGE_SIZE, RotatingItem, Rotation, RotationCommand, RotationError, RotationId,
    RotationOutput, RotationRefusal,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    I18n, Notice, RotatingRow, RotationFields, RotationKept, RotationPage, RotationRow,
    RotationsPage,
};
use serde::Deserialize;

use super::form::{NoCommand, Typed, fields, stages};
use super::words::{done, said};
use super::{OPEN, PLANS, Port, address, failed, item_address, opened, with};
use crate::cash::{answered, counted, go, notice};
use crate::patron_trail::TrailQuery;
use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const PLANNING: [Permission; 1] = [Permission::RotationPlans];

/// `GET /equipe/admin/rodizios`.
pub(super) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match opened(&state, &headers, &OPEN) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let rotations = match with(&port, |port| port.rotations()).await {
        Ok(rotations) => rotations,
        Err(error) => return failed(&error, &OPEN),
    };
    let t = &state.inner.i18n;
    render(&RotationsPage {
        t,
        notice: notice(&state, &headers, &session, PLANS),
        total: counted(t, "rotation-count", rotations.len()),
        rows: rotations.iter().map(row).collect(),
        plans: session.identity.can(Permission::RotationPlans),
    })
}

fn row(rotation: &Rotation) -> RotationRow {
    let stages = rotation.stages.iter();
    let stages: Vec<&str> = stages.map(|seen| seen.branch_name.as_str()).collect();
    RotationRow {
        href: address(rotation.id),
        name: rotation.details.name.clone(),
        stages: stages.join(", "),
        items: rotation.items(),
        on: rotation.on,
    }
}

/// What the address asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    pagina: Option<usize>,
}

/// The page over `kept`, or to add one, with what was typed and refused.
async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    kept: Option<&Rotation>,
    asked: Option<usize>,
    (notice, typed): (Option<Notice>, Option<Typed>),
) -> Response {
    let t = &state.inner.i18n;
    let can = |permission| session.identity.can(permission);
    let typed_fields = typed.as_ref().and_then(Typed::fields);
    let fields = typed_fields
        .unwrap_or_else(|| kept.map_or_else(RotationFields::default, |kept| fields(&kept.details)));
    let shown = match kept {
        Some(rotation) => match of_kept(state, port, rotation, (asked, typed.as_ref())).await {
            Ok(shown) => Some(shown),
            Err(response) => return response,
        },
        None => None,
    };
    let page = RotationPage {
        t,
        csrf: &session.csrf,
        heading: kept.map_or_else(|| t.get("rotation-new"), |kept| kept.details.name.clone()),
        action: kept.map_or_else(|| format!("{PLANS}/novo"), |kept| address(kept.id)),
        notice,
        plans: can(Permission::RotationPlans),
        moves: can(Permission::RotationItems),
        fields,
        kept: shown,
        warns: typed.is_some(),
    };
    answered(&page, typed.is_some())
}

/// The stages and the Items of a rotation.
async fn of_kept(
    state: &AppState,
    port: &Port,
    rotation: &Rotation,
    (asked, typed): (Option<usize>, Option<&Typed>),
) -> Result<RotationKept, Response> {
    let t = &state.inner.i18n;
    let page = asked.unwrap_or(1).max(1);
    let offset = (page - 1).saturating_mul(ROTATION_PAGE_SIZE);
    let id = rotation.id;
    let read = with(port, move |port| port.rotating(id, offset)).await;
    let read = read.map_err(|error| failed(&error, &OPEN))?;
    let names = crate::active_branch::institution_branches(state).await;
    let mut branches: Vec<(i64, String)> = names.into_iter().collect();
    branches.sort_by(|one, other| elzevir_domain::names::compare(&one.1, &other.1));
    let url = address(id);
    let to = |page: usize| format!("{url}?pagina={page}");
    let typed_stages = typed.and_then(|typed| typed.stages(rotation, &branches));
    Ok(RotationKept {
        row_version: rotation.row_version,
        on: rotation.on,
        stage_total: counted(t, "rotation-stage-count", rotation.stages.len()),
        stages: typed_stages.unwrap_or_else(|| stages(rotation, &branches)),
        barcodes: typed.and_then(Typed::barcodes).unwrap_or_default(),
        total: counted(t, "rotation-items-count", read.total),
        removing: counted(t, "rotation-removing", read.total),
        rows: (read.rows.iter())
            .map(|item| rotating(t, rotation, item))
            .collect(),
        page,
        previous: (page > 1).then(|| to(page - 1)),
        next: (offset.saturating_add(ROTATION_PAGE_SIZE) < read.total).then(|| to(page + 1)),
    })
}

fn rotating(t: &I18n, rotation: &Rotation, item: &RotatingItem) -> RotatingRow {
    let barcode = item
        .barcode
        .clone()
        .unwrap_or_else(|| item.item.0.to_string());
    let stage = (rotation.stages.iter()).find(|seen| seen.stage.id == item.stage);
    let stage = stage
        .map(|seen| seen.branch_name.clone())
        .unwrap_or_default();
    let place = if item.on_loan {
        Some(t.get("rotation-item-on-loan"))
    } else if item.travels {
        Some(t.get("rotation-item-travels"))
    } else if item.stands_at == stage {
        None
    } else {
        Some(t.get_with("rotation-item-elsewhere", "branch", &item.stands_at))
    };
    RotatingRow {
        id: item.item.0,
        href: item_address(&barcode),
        barcode,
        title: item.title.clone(),
        call_number: item.call_number.clone().unwrap_or_default(),
        stage,
        place,
        leaves: item
            .leaves_on
            .map_or_else(|| t.get("rotation-not-arrived"), |day| shown(t, day)),
        longer: item.longer,
    }
}

/// `GET /equipe/admin/rodizios/novo`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match opened(&state, &headers, &PLANNING) {
        Ok((session, port)) => page(&state, (&session, &port), None, None, (None, None)).await,
        Err(response) => *response,
    }
}

/// The rotation `number`.
async fn found(port: &Port, number: i64) -> Result<Rotation, Response> {
    let all = with(port, |port| port.rotations()).await;
    let all = all.map_err(|error| failed(&error, &OPEN))?;
    (all.into_iter().find(|one| one.id.0 == number))
        .ok_or_else(|| StatusCode::NOT_FOUND.into_response())
}

/// `GET /equipe/admin/rodizios/{rotation}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &OPEN) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let rotation = match found(&port, number).await {
        Ok(rotation) => rotation,
        Err(response) => return response,
    };
    let said = notice(&state, &headers, &session, &address(rotation.id));
    let with = (&session, &port);
    page(&state, with, Some(&rotation), asked.pagina, (said, None)).await
}

/// Where a command leaves the person.
fn after(output: &RotationOutput, kept: Option<&Rotation>, removed: bool, at: usize) -> String {
    match (output, kept) {
        (RotationOutput::Rotation(_), Some(_)) if removed => PLANS.to_owned(),
        (RotationOutput::Rotation(rotation), _) => address(*rotation),
        (_, Some(kept)) if at > 1 => format!("{}?pagina={at}", address(kept.id)),
        (_, kept) => kept.map_or_else(|| PLANS.to_owned(), |kept| address(kept.id)),
    }
}

/// Does what the form asks over `kept`, or adds a rotation.
async fn save(
    (state, headers): (&AppState, &HeaderMap),
    (session, port): (&ActiveSession, &Port),
    kept: Option<&Rotation>,
    typed: Typed,
) -> Response {
    let t = &state.inner.i18n;
    let at = typed.page;
    let notice = match typed.command(kept.map(|kept| kept.id), today(state)) {
        Err(NoCommand::Unknown) => {
            return (StatusCode::BAD_REQUEST, "unknown action").into_response();
        }
        Err(NoCommand::NotANumber) => said(t, &RotationRefusal::BadDays),
        Ok(command) => {
            let (actor, needed) = (session.identity.id, [command.permission()]);
            let removed = matches!(command, RotationCommand::Remove { .. });
            match with(port, move |port| port.change_rotations(actor, command)).await {
                Ok(output) => {
                    let to = after(&output, kept, removed, at.unwrap_or(1));
                    return go(state, (headers, session), &to, done(t, &output, removed));
                }
                Err(RotationError::Refused(refusal)) => said(t, &refusal),
                Err(error) => return failed(&error, &needed),
            }
        }
    };
    page(
        state,
        (session, port),
        kept,
        at,
        (Some(notice), Some(typed)),
    )
    .await
}

/// `POST /equipe/admin/rodizios/novo`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &PLANNING) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::read(sent) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    save((&state, &headers), (&session, &port), None, typed).await
}

/// `POST /equipe/admin/rodizios/{rotation}`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(sent): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &OPEN) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::read(sent) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match found(&port, number).await {
        Ok(rotation) => {
            let with = (&session, &port);
            save((&state, &headers), with, Some(&rotation), typed).await
        }
        Err(response) => response,
    }
}

/// `GET /equipe/admin/rodizios/{rotation}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    if let Err(response) = opened(&state, &headers, &OPEN) {
        return *response;
    }
    crate::entity_trail::of_rotation(&state, &headers, RotationId(number), &query).await
}
