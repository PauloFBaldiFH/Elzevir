// SPDX-License-Identifier: GPL-3.0-or-later
//! Requests for any edition of a Work in the REST API (docs/specs/opac/api.md, item 16c).

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::hold_requests::{
    AnyEditionHeld, AnyEditionHold, AnyEditionRefusal, EditionRemoval,
};
use elzevir_app::holds::{HoldId, HoldRefused};
use elzevir_app::opac;
use elzevir_domain::catalog::{BranchId, InstanceId};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::patron::{
    PlacedFee, bad_request, bearer, hold_reason, no_content, not_found, private, refused,
    unauthorized,
};
use super::{error, unavailable};
use crate::AppState;
use crate::circulation::now;

/// Body of a request.
#[derive(Deserialize)]
pub(super) struct Body {
    /// Any edition of the Work.
    instance: i64,
    /// The pickup branch; not read where the library chooses it (holds.md, item 5a).
    #[serde(default)]
    pickup: Option<i64>,
    /// The day it enters the queues (holds.md, item 3b).
    #[serde(default)]
    first_day: Option<Date>,
    /// The last day the patron still wants it (holds.md, item 9a).
    #[serde(default)]
    last_day: Option<Date>,
    /// What the patron wrote for the library (holds.md, item 7a).
    #[serde(default)]
    note: Option<String>,
    /// The editions the patron does not want.
    #[serde(default)]
    without: Vec<i64>,
}

#[derive(Serialize)]
struct Requested {
    request: i64,
    holds: Vec<EditionJson>,
    left_out: Vec<LeftOut>,
    /// What the whole request costs; absent when it has no fee.
    #[serde(skip_serializing_if = "Option::is_none")]
    fee: Option<PlacedFee>,
}

#[derive(Serialize)]
struct EditionJson {
    hold: i64,
    instance: i64,
    position: u32,
}

#[derive(Serialize)]
struct LeftOut {
    instance: i64,
    reason: &'static str,
}

fn requested(held: AnyEditionHeld) -> Requested {
    Requested {
        request: held.request.0,
        holds: held
            .holds
            .into_iter()
            .map(|edition| EditionJson {
                hold: edition.hold.0,
                instance: edition.instance.0,
                position: edition.priority,
            })
            .collect(),
        left_out: held
            .left_out
            .into_iter()
            .map(|(instance, why)| LeftOut {
                instance: instance.0,
                reason: hold_reason(&HoldRefused::Rules(why)),
            })
            .collect(),
        fee: held.fee.map(PlacedFee::from),
    }
}

/// `POST /api/v1/patron/hold-requests`: the patron asks for any edition of the Work of a
/// record they see.
pub(super) async fn place(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<Body>, JsonRejection>,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return not_found();
    };
    let Some((_, patron)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    if !state.inner.i18n.portal().holds {
        return refused("not_offered");
    }
    let patron = patron.id;
    let Ok(Json(body)) = body else {
        return bad_request();
    };
    let library_chooses = match crate::policy_in_force::read(&state).await {
        Ok(policy) => !policy.patrons_choose_pickup().value,
        Err(_) => return unavailable(),
    };
    if body.pickup.is_none() && !library_chooses {
        return bad_request();
    }
    let at = now(&state);
    let placed = tokio::task::spawn_blocking(move || {
        let catalog = &*state.inner.opac.catalog;
        let sight = crate::opac_rules::sight_of(&state, crate::opac_rules::Viewer::patron(patron));
        let asked = InstanceId(body.instance);
        let Some(page) = opac::standing_record(catalog, asked, sight).map_err(drop)? else {
            return Ok(None);
        };
        let offer = desk
            .any_edition_offer(patron, page.instance.id, &at)
            .map_err(drop)?;
        let work = match offer {
            Ok(offer) => offer.work,
            // While the library does not take these requests, the address does not exist.
            Err(AnyEditionRefusal::Off) => return Ok(None),
            Err(refusal) => return Ok(Some(Err(hold_reason(&HoldRefused::AnyEdition(refusal))))),
        };
        let pickup = if library_chooses {
            crate::opac_holds::own_branch(&state, patron)?.id
        } else {
            BranchId(body.pickup.ok_or(())?)
        };
        let command = CirculationCommand::HoldAnyEdition(AnyEditionHold {
            patron,
            work,
            pickup,
            from: body.first_day,
            until: body.last_day,
            note: body.note,
            at,
            send: None,
            by_patron: true,
            without: body.without.into_iter().map(InstanceId).collect(),
        });
        Ok::<_, ()>(Some(match desk.patron_hold(command) {
            Ok(CirculationOutput::AnyEditionHeld(held)) => Ok(held),
            Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal))) => {
                Err(hold_reason(&refusal))
            }
            Ok(_) | Err(_) => return Err(()),
        }))
    })
    .await;
    match placed {
        Ok(Ok(Some(Ok(held)))) => private(StatusCode::CREATED, &requested(held)),
        Ok(Ok(Some(Err(reason)))) => refused(reason),
        Ok(Ok(None)) => error(StatusCode::NOT_FOUND, "not_found"),
        Ok(Err(())) | Err(_) => unavailable(),
    }
}

/// `DELETE /api/v1/patron/holds/{id}/request`: one edition leaves its request.
pub(super) async fn take_out(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<String>,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return not_found();
    };
    let Some((_, patron)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    let Ok(hold) = hold.parse::<i64>() else {
        return not_found();
    };
    let command = CirculationCommand::TakeEditionOut(EditionRemoval {
        patron: patron.id,
        hold: HoldId(hold),
    });
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(_)) => no_content(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(HoldRefused::SetAside)))) => {
            refused("set_aside")
        }
        // Someone else's hold, one already gone, or one of no request.
        Ok(Err(CirculationDeskError::Refused(_))) => not_found(),
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}
