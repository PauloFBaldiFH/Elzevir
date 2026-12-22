// SPDX-License-Identifier: GPL-3.0-or-later
//! `POST /equipe/circulacao/filas/{instance}`: moves the hold chosen to another position of
//! the queue, with a reason, and shows the queue again
//! (docs/specs/circulation/holds.md, items 55 to 58).

use std::sync::Arc;

use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::hold_queue::{HoldMove, MAX_REASON_CHARS, MoveReasonRefusal};
use elzevir_app::holds::HoldRefused;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::hold::HoldId;
use elzevir_domain::hold_queue::QueueMoveRefusal;
use elzevir_web_templates::I18n;
use serde::Deserialize;

use super::{Answer, Place, branch, number, page_number, show};
use crate::AppState;
use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::waiting_holds::sees_waiting_holds;

/// The posted form.
#[derive(Deserialize)]
pub(crate) struct MoveFields {
    csrf: String,
    /// The hold chosen and the position the screen showed, as `12:3`; absent when none was
    /// chosen.
    reserva: Option<String>,
    #[serde(default)]
    posicao: String,
    #[serde(default)]
    motivo: String,
    retirada: Option<String>,
    pagina: Option<String>,
}

/// The hold and its position on the screen.
fn chosen(text: &str) -> Option<(HoldId, u32)> {
    let (hold, position) = text.split_once(':')?;
    Some((HoldId(hold.parse().ok()?), position.parse().ok()?))
}

/// `POST /equipe/circulacao/filas/{instance}`.
///
/// Koha: `reserve/request.pl` (`cud-move`)
pub(crate) async fn move_hold(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(instance): Path<i64>,
    Form(fields): Form<MoveFields>,
) -> Response {
    let (session, patrons) = match crate::patrons::open(&state, &headers, sees_waiting_holds) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !session.identity.can(Permission::ReorderHolds) {
        return crate::refusal::lacks(&[Permission::ReorderHolds]);
    }
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let hold = match fields.reserva.as_deref().map(chosen) {
        Some(Some(hold)) => Some(hold),
        Some(None) => return (StatusCode::BAD_REQUEST, "bad hold").into_response(),
        None => None,
    };
    let Ok(pickup) = branch(fields.retirada.as_deref()) else {
        return (StatusCode::BAD_REQUEST, "bad branch").into_response();
    };
    let place = Place {
        instance: InstanceId(instance),
        pickup,
        page: page_number(fields.pagina.as_deref()),
    };
    let t = &state.inner.i18n;
    let notice = match (hold, fields.posicao.trim().parse::<u32>()) {
        (None, _) => Err(t.get("queue-error-none-chosen")),
        (_, Err(_)) => Err(t.get("queue-error-bad-position")),
        (Some((hold, from)), Ok(to)) => {
            let command = CirculationCommand::MoveHold(HoldMove {
                hold,
                from,
                to,
                reason: fields.motivo.trim().to_owned(),
            });
            let actor = session.identity.id;
            let writer = Arc::clone(&loans);
            match tokio::task::spawn_blocking(move || writer.circulate(actor, command)).await {
                Ok(Ok(CirculationOutput::HoldMoved(_))) => Ok(t.get_numbers(
                    "queue-moved",
                    &[("from", u64::from(from)), ("to", u64::from(to))],
                )),
                Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal)))) => {
                    Err(refusal_text(t, &refusal))
                }
                Ok(Err(CirculationDeskError::Busy)) => Err(t.get("circulation-busy")),
                Ok(Ok(_) | Err(_)) | Err(_) => {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            }
        }
    };
    let hold = hold.map(|(hold, _)| hold);
    let answer = match notice {
        Ok(text) => Answer {
            notice: Some(ok(text)),
            hold,
            ..Answer::default()
        },
        // What was typed stays for the next try.
        Err(text) => Answer {
            notice: Some(refused(text)),
            hold,
            position: fields.posicao,
            reason: fields.motivo,
        },
    };
    show(&state, &session, patrons, place, answer).await
}

/// The refusal with the value it depends on and the next step (item 57).
fn refusal_text(t: &I18n, refusal: &HoldRefused) -> String {
    let key = refusal.message_key();
    let value = match refusal {
        HoldRefused::Move(
            QueueMoveRefusal::Elsewhere { now: position }
            | QueueMoveRefusal::SamePosition { position }
            | QueueMoveRefusal::NoSuchPosition { last: position },
        ) => u64::from(*position),
        HoldRefused::MoveReason(MoveReasonRefusal::TooLong) => number(MAX_REASON_CHARS),
        _ => return t.get(key),
    };
    t.get_numbers(key, &[("value", value)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hold_comes_with_the_position_the_screen_showed() {
        assert_eq!(chosen("12:3"), Some((HoldId(12), 3)));
        for bad in ["", "12", "12:", ":3", "12:-1", "x:1"] {
            assert_eq!(chosen(bad), None, "{bad}");
        }
    }
}
