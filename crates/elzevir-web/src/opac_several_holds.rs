// SPDX-License-Identifier: GPL-3.0-or-later
//! Holds on several titles in one step, from the OPAC's results or a list
//! (docs/specs/opac/patron-account.md, item 23b). Each title is held by itself, under the
//! same rules as the hold page of one title; the ones refused stay on the page with why.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use elzevir_app::holds::{HoldLevel, HoldRefused, HoldRequest};
use elzevir_app::opac;
use elzevir_app::patron_account::PatronIdentity;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::hold_days::HoldDaysRules;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::HoldPlacer;
use elzevir_web_templates::{HoldDayField, HoldTitle, OpacSeveralHolds, PickupChoice};

use crate::circulation::now;
use crate::hold_fee_texts::{self, Reader};
use crate::opac_holds::{LibraryPickup, Typed, own_branch, read_pickup, refusal_key};
use crate::opac_rules::{Viewer, viewer};
use crate::own_list_adding::{Records, records};
use crate::patron_login::{current_patron, no_store, sign_in_then};
use crate::security::{sending, tokens_match};
use crate::session::Live;
use crate::{AppState, render};

/// Where several titles are held.
const HOLDING: &str = "/conta/reservar";

/// The page of holds on several titles.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(HOLDING, get(form).post(place))
}

/// Whether the pages of titles offer it: patrons sign in, the server lends, and the
/// library did not choose otherwise. A choice that cannot be read offers nothing.
pub(crate) async fn offered(state: &AppState) -> bool {
    state.takes_holds()
        && crate::policy_in_force::read(state)
            .await
            .is_ok_and(|policy| policy.several_titles().value)
}

/// What the library lets and makes the patron say of a hold.
#[derive(Clone, Copy)]
struct Asks {
    days: HoldDaysRules,
    notes: bool,
    /// Whether the patron says where the holds are picked up.
    pickup: bool,
}

/// A title asked for: its Instance, its title and the barcode its holds are placed through.
struct AskedTitle {
    instance: InstanceId,
    title: String,
    /// What a hold on it costs, when it does.
    fee: Option<String>,
    barcode: Option<String>,
}

/// The library's answer to the request before any title is read: 404 while the library
/// does not offer it.
async fn asks(state: &AppState) -> Result<Asks, StatusCode> {
    let policy = crate::policy_in_force::read(state).await?;
    if !policy.several_titles().value || state.loans.is_none() || state.accounts.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Asks {
        days: policy.hold_days(HoldPlacer::Patron),
        notes: policy.patron_hold_notes().value,
        pickup: policy.patrons_choose_pickup().value,
    })
}

/// Where the holds may be picked up.
enum Pickups {
    /// The branches the patron chooses from, their own chosen.
    Offered(Vec<PickupChoice>),
    /// The library chooses: the patron's own branch.
    Library(LibraryPickup),
}

/// The titles of `asked` and where the holds may be picked up, or 404 when one of the records
/// is unknown or hidden from the OPAC.
async fn read(
    state: &AppState,
    patron: PatronId,
    viewer: Viewer,
    asks: Asks,
    asked: Vec<InstanceId>,
) -> Result<(Vec<AskedTitle>, Pickups), StatusCode> {
    let worker = state.clone();
    tokio::task::spawn_blocking(move || {
        let catalog = &*worker.inner.opac.catalog;
        let sight = crate::opac_rules::sight_of(&worker, viewer);
        let mut titles = Vec::with_capacity(asked.len());
        let fees = match &worker.loans {
            Some(desk) => {
                let who = (Reader::Patron, patron, now(&worker).date());
                hold_fee_texts::of_titles(&worker.inner.i18n, &**desk, who, &asked)
            }
            None => vec![None; asked.len()],
        };
        for (instance, fee) in asked.into_iter().zip(fees) {
            let page = opac::record(catalog, instance, sight)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
                .ok_or(StatusCode::NOT_FOUND)?;
            titles.push(AskedTitle {
                instance,
                title: page.instance.title,
                fee,
                barcode: page.items.into_iter().find_map(|item| item.barcode),
            });
        }
        if !asks.pickup {
            let own = own_branch(&worker, patron).map_err(|()| StatusCode::SERVICE_UNAVAILABLE)?;
            return Ok((titles, Pickups::Library(own)));
        }
        let home = worker
            .accounts
            .as_ref()
            .and_then(|accounts| accounts.account(patron).ok().flatten())
            .map(|account| account.branch_name);
        let codes = catalog
            .codes()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let pickups = codes
            .pickup_branches()
            .map(|branch| PickupChoice {
                selected: home.as_deref() == Some(branch.name.as_str()),
                closed: false,
                id: branch.id.0,
                name: branch.name.clone(),
            })
            .collect();
        Ok((titles, Pickups::Offered(pickups)))
    })
    .await
    .unwrap_or(Err(StatusCode::SERVICE_UNAVAILABLE))
}

/// The page with nothing to hold, for a reader who selected no title.
fn nothing_selected(state: &AppState) -> Response {
    let t = &state.inner.i18n;
    let mut page = render(&OpacSeveralHolds {
        t,
        csrf: "",
        send: String::new(),
        titles: Vec::new(),
        placed: None,
        error: Some(t.get("opac-holds-none-picked")),
        library_pickup: None,
        pickups: Vec::new(),
        today: String::new(),
        first_day: None,
        last_day: HoldDayField {
            required: false,
            typed: String::new(),
        },
        note: None,
    });
    *page.status_mut() = StatusCode::BAD_REQUEST;
    no_store(page)
}

/// The page for `titles`, with what the patron typed.
fn page(
    state: &AppState,
    session: &Live<PatronIdentity>,
    asks: Asks,
    (titles, pickups): (Vec<HoldTitle>, Pickups),
    (typed, placed): (Typed, Option<String>),
) -> Response {
    let (library_pickup, pickups) = match pickups {
        Pickups::Offered(pickups) => (None, pickups),
        Pickups::Library(own) => (Some(own.name), Vec::new()),
    };
    no_store(render(&OpacSeveralHolds {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        send: sending(&typed.send),
        titles,
        placed,
        error: None,
        library_pickup,
        pickups,
        today: now(state).date().to_string(),
        first_day: asks.days.may_start_later.then_some(HoldDayField {
            required: asks.days.start_required,
            typed: typed.first,
        }),
        last_day: HoldDayField {
            required: asks.days.end_required,
            typed: typed.last,
        },
        note: asks.notes.then_some(typed.note),
    }))
}

/// This page for `asked`, where the sign-in leads back to.
fn address(asked: &[InstanceId]) -> String {
    let pairs: Vec<(&str, i64)> = asked.iter().map(|record| ("registro", record.0)).collect();
    let query = serde_urlencoded::to_string(pairs).unwrap_or_default();
    format!("{HOLDING}?{query}")
}

/// `GET /conta/reservar?registro=...`: the titles selected and what the holds ask for.
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let asks = match asks(&state).await {
        Ok(asks) => asks,
        Err(status) => return status.into_response(),
    };
    let asked = match records(&pairs) {
        Records::Asked(asked) => asked,
        Records::Nothing => return nothing_selected(&state),
        Records::Malformed => return StatusCode::BAD_REQUEST.into_response(),
    };
    let Some(session) = current_patron(&state, &headers) else {
        return sign_in_then(&address(&asked));
    };
    match read(
        &state,
        session.identity.id,
        viewer(&state, &headers),
        asks,
        asked,
    )
    .await
    {
        Ok((titles, pickups)) => {
            let titles = titles.into_iter().map(|title| shown(title, None)).collect();
            page(
                &state,
                &session,
                asks,
                (titles, pickups),
                (Typed::default(), None),
            )
        }
        Err(status) => status.into_response(),
    }
}

fn shown(title: AskedTitle, why: Option<String>) -> HoldTitle {
    HoldTitle {
        instance: title.instance.0,
        title: title.title,
        fee: title.fee,
        why,
    }
}

/// What the patron asked of every title: the pickup branch, none where the library chooses
/// it, the days and the note.
struct Wanted {
    pickup: Option<BranchId>,
    typed: Typed,
}

/// Reads the posted form but its titles; `None` for one no page sends.
fn wanted(pairs: &[(String, String)]) -> Option<Wanted> {
    let field = |wanted: &str| {
        pairs
            .iter()
            .find(|(name, _)| name == wanted)
            .map_or("", |(_, value)| value.as_str())
    };
    Some(Wanted {
        pickup: read_pickup(field("pickup")).ok()?,
        typed: Typed::new(
            field("first_day"),
            field("last_day"),
            (field("note").to_owned(), field("send").to_owned()),
        ),
    })
}

/// `POST /conta/reservar`: one hold on each title, in the order selected. The titles held
/// leave the page; the others stay with why, to try again.
///
/// Koha: `opac/opac-reserve.pl`, `cud-place_reserve` with several titles
async fn place(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let asks = match asks(&state).await {
        Ok(asks) => asks,
        Err(status) => return status.into_response(),
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let sent = pairs.iter().find(|(name, _)| name == "csrf");
    if !sent.is_some_and(|(_, token)| tokens_match(&session.csrf, token)) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let (Records::Asked(asked), Some(Wanted { pickup, typed })) = (records(&pairs), wanted(&pairs))
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some((from, until)) = typed.read() else {
        return (StatusCode::BAD_REQUEST, "invalid date").into_response();
    };
    let (titles, mut pickups) = match read(
        &state,
        session.identity.id,
        viewer(&state, &headers),
        asks,
        asked,
    )
    .await
    {
        Ok(read) => read,
        Err(status) => return status.into_response(),
    };
    let pickup = match (&pickups, pickup) {
        (Pickups::Library(own), _) => own.id,
        (Pickups::Offered(_), Some(asked)) => asked,
        (Pickups::Offered(_), None) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let patron = session.identity.id;
    let count = titles.len();
    let who = Some((patron, now(&state).date()));
    let asked = titles.iter().map(|title| title.instance).collect();
    let in_volumes = crate::hold_volume_form::in_volumes(&state, who, asked).await;
    let mut left = Vec::new();
    for title in titles {
        if in_volumes.contains(&title.instance) {
            let why = state.inner.i18n.get("hold-volume-one-by-one");
            left.push(shown(title, Some(why)));
            continue;
        }
        let request = |barcode: String| {
            HoldRequest {
                exception: None,
                patron,
                barcode,
                level: HoldLevel::Record,
                pickup,
                from,
                until,
                note: Some(typed.note.clone()),
                at: now(&state),
                by_patron: true,
                send: None,
            }
            .sent_by(typed.sending().as_ref())
        };
        if let Err(why) = placed(&state, title.barcode.clone().map(request)).await {
            left.push(shown(title, Some(state.inner.i18n.get(why))));
        }
    }
    if left.is_empty() {
        return Redirect::to("/conta?aviso=reservas#holds-title").into_response();
    }
    if let Pickups::Offered(choices) = &mut pickups {
        for choice in choices {
            choice.selected = choice.id == pickup.0;
        }
    }
    let done = u64::try_from(count - left.len()).unwrap_or(u64::MAX);
    let said = state
        .inner
        .i18n
        .get_numbers("opac-holds-placed", &[("count", done)]);
    let mut answer = page(&state, &session, asks, (left, pickups), (typed, Some(said)));
    *answer.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    answer
}

/// Places the hold of `request`, or the text that tells the patron why not; a title
/// without an Item to name it by has none.
pub(crate) async fn placed(
    state: &AppState,
    request: Option<HoldRequest>,
) -> Result<(), &'static str> {
    let (Some(desk), Some(request)) = (state.loans.clone(), request) else {
        return Err("opac-hold-unavailable");
    };
    let command = CirculationCommand::PlaceHold(request);
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        // The same form sent twice: the hold is already there.
        Ok(
            Ok(_)
            | Err(CirculationDeskError::Refused(CirculationRefusal::Hold(HoldRefused::AlreadySent))),
        ) => Ok(()),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal)))) => {
            Err(refusal_key(&refusal))
        }
        Ok(Err(_)) | Err(_) => Err("opac-holds-not-now"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_reads_what_is_wanted_of_every_title() {
        let pairs = |fields: &[(&str, &str)]| -> Vec<(String, String)> {
            fields
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        let read = wanted(&pairs(&[
            ("pickup", "2"),
            ("last_day", " 2027-01-31 "),
            ("note", " volume 2 "),
        ]))
        .unwrap();
        assert_eq!(read.pickup, Some(BranchId(2)));
        assert_eq!(read.typed.last, "2027-01-31");
        assert_eq!(read.typed.note, " volume 2 ");
        assert!(read.typed.first.is_empty());
        let nowhere = wanted(&pairs(&[("registro", "1")])).unwrap();
        assert_eq!(nowhere.pickup, None);
        assert!(wanted(&pairs(&[("pickup", "annex")])).is_none());
        assert_eq!(
            address(&[InstanceId(3), InstanceId(1)]),
            "/conta/reservar?registro=3&registro=1"
        );
    }
}
