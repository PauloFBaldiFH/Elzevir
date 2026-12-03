// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of a patron's ended holds (docs/specs/circulation/holds.md, item 25).

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::holds::{EndedHold, HoldEnding};
use elzevir_app::patrons::PatronCommand;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{HoldHistoryRow, I18n, StaffHoldHistory};

use crate::circulation::{open, unavailable};
use crate::patrons::{failed, full_name, shown};
use crate::{AppState, render};

fn row(t: &I18n, hold: EndedHold) -> HoldHistoryRow {
    HoldHistoryRow {
        title: hold.title,
        barcode: hold.barcode,
        pickup: hold.pickup,
        placed: shown(t, hold.placed_on),
        ended: format!(
            "{} {}",
            shown(t, hold.ended_at.date()),
            hold.ended_at.strftime("%H:%M")
        ),
        ending_key: match hold.ending {
            HoldEnding::Filled => "hold-history-filled",
            HoldEnding::Cancelled => "hold-history-cancelled",
        },
        reason: hold.reason,
    }
}

/// `GET /equipe/leitores/{id}/reservas/historico`: the patron's ended holds, logged as an
/// opening of the record.
///
/// Koha: `members/holdshistory.pl`
pub(crate) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let actor = session.identity.id;
    let id = PatronId(id);
    let read = tokio::task::spawn_blocking(move || {
        let Some(patron) = patrons.patron(id)? else {
            return Ok(None);
        };
        // The opening is logged before the data leaves the server.
        patrons.apply(actor, PatronCommand::View(id))?;
        let history = loans.hold_history(id).map_err(unavailable)?;
        Ok(Some((patron, history)))
    })
    .await;
    let (patron, history) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let shown_rows = history.holds.len();
    render(&StaffHoldHistory {
        t,
        name: full_name(&patron.fields.surname, patron.fields.first_name.as_deref()),
        cardnumber: patron.fields.cardnumber.clone(),
        record: format!("/equipe/leitores/{}", id.0),
        rows: history.holds.into_iter().map(|hold| row(t, hold)).collect(),
        more_of: (history.total > shown_rows)
            .then(|| u64::try_from(history.total).unwrap_or(u64::MAX)),
    })
}
