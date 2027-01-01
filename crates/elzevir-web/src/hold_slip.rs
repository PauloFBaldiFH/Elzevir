// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/reservas/{hold}/papeleta`: the slip printed for the Item set aside
//! for a hold (docs/specs/circulation/holds.md, items 47 to 51).

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::holds::HoldSlip;
use elzevir_app::patrons::PatronCommand;
use elzevir_app::staff::Permission;
use elzevir_domain::hold::{Found, HoldId};
use elzevir_web_templates::{HoldSlipView, I18n, StaffHoldSlip};

use crate::circulation::{now, unavailable};
use crate::patron_sight::Elsewhere;
use crate::patrons::{failed, full_name, shown};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Who sets Items aside for holds or works on the holds waiting (holds.md, item 51).
fn prints_slips(session: &ActiveSession) -> bool {
    session.identity.can(Permission::Holds)
        || session.identity.can(Permission::CirculationBackOffice)
}

/// The address of the slip of `hold`.
pub(crate) fn url(hold: i64) -> String {
    format!("/equipe/circulacao/reservas/{hold}/papeleta")
}

/// Whether the library has the slip printed at once when the check-in sets the Item aside
/// by itself (holds.md, item 50a). Without the answer the desk keeps the link to print.
pub(crate) async fn printed_at_once(state: &AppState) -> bool {
    crate::policy_in_force::read(state)
        .await
        .is_ok_and(|policy| policy.print_slip_when_set_aside().value)
}

/// `GET /equipe/circulacao/reservas/{hold}/papeleta`: the slip, logged as an opening of the
/// patron's record.
///
/// Koha: `circ/hold-transfer-slip.pl`
pub(crate) async fn slip(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
) -> Response {
    let (session, patrons) = match crate::patrons::open(&state, &headers, prints_slips) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        let slip = loans.hold_slip(HoldId(hold)).map_err(unavailable)?;
        let mut elsewhere = BTreeMap::new();
        if let Some(slip) = &slip {
            elsewhere = patrons.elsewhere(actor, &[slip.patron])?;
            // The opening is logged before the name leaves the server; a slip that names
            // nobody opens no record (staff-profiles.md, item 42c).
            if elsewhere.is_empty() {
                patrons.apply(actor, PatronCommand::View(slip.patron))?;
            }
        }
        Ok((slip, elsewhere))
    })
    .await;
    let (slip, elsewhere) = match read {
        Ok(Ok(read)) => read,
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let elsewhere = Elsewhere::said(&state, elsewhere).await;
    let t = state.library_texts();
    let moment = now(&state);
    let set_aside = slip.is_some();
    let mut response = render(&StaffHoldSlip {
        t,
        printed: crate::patrons::moment_text(t, moment.datetime()),
        list_url: crate::waiting_holds::PATH,
        slip: slip.map(|slip| view(t, &elsewhere, slip)),
    });
    if !set_aside && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::NOT_FOUND;
    }
    // The desk prints the slip from a frame of its own page.
    crate::contents::framed_by_own_pages(&mut response);
    response
}

fn view(t: &I18n, elsewhere: &Elsewhere, slip: HoldSlip) -> HoldSlipView {
    let heading = match slip.found {
        Found::Waiting => "hold-slip-waiting",
        Found::InTransit => "hold-slip-transit",
    };
    HoldSlipView {
        heading: t.get_with(heading, "branch", &slip.pickup),
        name: elsewhere.words(slip.patron).map_or_else(
            || full_name(&slip.surname, slip.first_name.as_deref()),
            str::to_owned,
        ),
        cardnumber: elsewhere.card(slip.patron, slip.cardnumber),
        title: crate::hold_volume_form::titled(&slip.title, slip.volume.as_deref()),
        author: slip.author,
        barcode: slip.barcode,
        call_number: slip.call_number,
        since: slip.waiting_since.map(|day| shown(t, day)),
        last_day: slip.last_day.map(|day| shown(t, day)),
    }
}
