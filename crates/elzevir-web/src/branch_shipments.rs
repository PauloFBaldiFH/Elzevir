// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/remessas`: what leaves a branch for another together, with its list on
//! paper, and what of it was read on arrival (docs/specs/circulation/transfers.md, items 18
//! to 24).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use elzevir_app::shipments::{
    ShipmentCommand, ShipmentDone, ShipmentId, ShipmentItemState, ShipmentSummary, ToShip,
    TravellingItem,
};
use elzevir_app::staff::Permission;
use elzevir_app::transfers::TransferId;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    I18n, Notice, ShipmentItemView, ShipmentLineView, ShipmentView, ShipmentsTo,
    StaffBranchShipment, StaffBranchShipments,
};
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{Opened, back_office, desk_at, desks, now, ok, refusal_notices, refused};
use crate::holds_to_pull::answered;
use crate::security::tokens_match;
use crate::transfers::reason_text;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/remessas";

/// The branch the page is of.
#[derive(Default, Deserialize)]
pub(crate) struct ShipmentsParams {
    biblioteca: Option<i64>,
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

fn list_of(branch: BranchId) -> String {
    format!("{PATH}?biblioteca={}", branch.0)
}

fn page_of(shipment: ShipmentId) -> String {
    format!("{PATH}/{}", shipment.0)
}

fn item_view(t: &I18n, item: TravellingItem) -> ShipmentItemView {
    ShipmentItemView {
        barcode: item.barcode.unwrap_or_else(|| "—".to_owned()),
        title: item.title,
        call_number: item.call_number.unwrap_or_else(|| "—".to_owned()),
        reason: item
            .reason
            .map_or_else(|| "—".to_owned(), |reason| reason_text(t, &reason)),
    }
}

fn view(t: &I18n, shipment: &ShipmentSummary) -> ShipmentView {
    let when = crate::patrons::moment_text(t, shipment.sent_at.datetime());
    ShipmentView {
        id: shipment.id.0,
        url: page_of(shipment.id),
        name: t.get_with("shipment-name", "number", &shipment.id.0.to_string()),
        way: t.get_texts(
            "shipment-way",
            &[("from", &shipment.from_name), ("to", &shipment.to_name)],
        ),
        sent: match &shipment.sent_by {
            Some(who) => t.get_texts("shipment-sent-by", &[("when", &when), ("who", who)]),
            None => t.get_with("shipment-sent", "when", &when),
        },
        progress: t.get_numbers(
            "shipment-progress",
            &[
                ("arrived", u64::from(shipment.arrived)),
                ("items", u64::from(shipment.items)),
            ],
        ),
        missing: (shipment.closed && shipment.on_the_way > 0).then(|| {
            t.get_numbers(
                "shipment-missing",
                &[("count", u64::from(shipment.on_the_way))],
            )
        }),
    }
}

/// What is to leave, in one group for each destination; it comes in their order.
fn groups(t: &I18n, to_ship: Vec<ToShip>) -> Vec<ShipmentsTo> {
    let mut groups: Vec<ShipmentsTo> = Vec::new();
    for one in to_ship {
        let row = (one.transfer.0, item_view(t, one.item));
        match groups.last_mut().filter(|group| group.to == one.to.0) {
            Some(group) => group.items.push(row),
            None => groups.push(ShipmentsTo {
                to: one.to.0,
                heading: t.get_with("shipment-to", "branch", &one.to_name),
                items: vec![row],
            }),
        }
    }
    groups
}

/// What the last form answered, kept for the page it leads to.
fn kept(state: &AppState, headers: &HeaderMap, opened: &Opened, address: &str) -> Vec<Notice> {
    match after_post::take(state, headers, &opened.0, address) {
        Some(Kept::Notices(notices)) => notices,
        _ => Vec::new(),
    }
}

/// The shipments of a branch.
async fn list(
    state: &AppState,
    (session, _, loans): Opened,
    named: Option<BranchId>,
    notices: Vec<Notice>,
) -> Response {
    let desk = desk_at(state, &session, named).await;
    let desks = match desks(state, desk).await {
        Ok(desks) => desks,
        Err(response) => return response,
    };
    let at = desks.iter().find(|desk| desk.selected);
    let Some(at) = at.map(|desk| BranchId(desk.id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let read = tokio::task::spawn_blocking(move || loans.shipments(at)).await;
    let Ok(Ok(found)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let all = |shipments: &[ShipmentSummary]| shipments.iter().map(|one| view(t, one)).collect();
    let refusal = notices.iter().any(|notice| notice.refused);
    let page = render(&StaffBranchShipments {
        t,
        csrf: &session.csrf,
        notices,
        desks,
        branch: at.0,
        to_ship_total: t.get_numbers(
            "shipment-to-ship-total",
            &[("count", number(found.to_ship.len()))],
        ),
        to_ship: groups(t, found.to_ship),
        coming: all(&found.coming),
        leaving: all(&found.leaving),
        finished: all(&found.finished),
    });
    answered(page, refusal)
}

/// A shipment, with its list.
async fn one(
    state: &AppState,
    (session, _, loans): Opened,
    shipment: ShipmentId,
    notices: Vec<Notice>,
) -> Response {
    let read = tokio::task::spawn_blocking(move || loans.shipment(shipment)).await;
    let found = match read {
        Ok(Ok(Some(found))) => found,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let refusal = notices.iter().any(|notice| notice.refused);
    let page = render(&StaffBranchShipment {
        t,
        csrf: &session.csrf,
        notices,
        back_url: list_of(found.summary.to),
        checkin_url: after_post::CHECKIN_DESK,
        may_undo: !found.summary.closed && found.summary.arrived == 0,
        may_close: !found.summary.closed && found.summary.on_the_way > 0,
        shipment: view(t, &found.summary),
        lines: found
            .lines
            .into_iter()
            .map(|line| ShipmentLineView {
                item: item_view(t, line.item),
                arrived: line.state == ShipmentItemState::Arrived,
                state: t.get(match (line.state, found.summary.closed) {
                    (ShipmentItemState::Arrived, _) => "shipment-state-arrived",
                    (ShipmentItemState::Left, _) => "shipment-state-left",
                    (ShipmentItemState::OnTheWay, true) => "shipment-state-missing",
                    (ShipmentItemState::OnTheWay, false) => "shipment-state-on-the-way",
                }),
            })
            .collect(),
        unlisted: found
            .unlisted
            .into_iter()
            .map(|item| item_view(t, item))
            .collect(),
    });
    answered(page, refusal)
}

/// `GET /equipe/circulacao/remessas`.
pub(crate) async fn show_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ShipmentsParams>,
) -> Response {
    let opened = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let named = params.biblioteca.map(BranchId);
    let address = named.map_or_else(|| PATH.to_owned(), list_of);
    let notices = kept(&state, &headers, &opened, &address);
    list(&state, opened, named, notices).await
}

/// `GET /equipe/circulacao/remessas/{id}`.
pub(crate) async fn show_one(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let opened = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let shipment = ShipmentId(id);
    let notices = kept(&state, &headers, &opened, &page_of(shipment));
    one(&state, opened, shipment, notices).await
}

/// The button pressed, and where it was.
struct Asked {
    /// The branch whose work it is: the one it leaves from, or the destination that closes.
    branch: BranchId,
    /// The shipment, but for one being formed.
    shipment: Option<ShipmentId>,
    command: ShipmentCommand,
}

/// The token and what the form asks; `None` when it is malformed.
fn read_form(fields: &[(String, String)], at: jiff::Zoned) -> Option<(String, Asked)> {
    let field = |name: &str| {
        let found = fields.iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value.as_str())
    };
    let id = |name: &str| field(name).and_then(|value| value.parse::<i64>().ok());
    let branch = BranchId(id("branch")?);
    let shipment = id("shipment").map(ShipmentId);
    let command = match field("op")? {
        "form" => {
            let chosen = fields.iter().filter(|(key, _)| key == "transfer");
            let transfers = chosen
                .map(|(_, value)| value.parse().map(TransferId))
                .collect::<Result<_, _>>()
                .ok()?;
            ShipmentCommand::Form {
                from: branch,
                to: BranchId(id("to")?),
                transfers,
                at,
            }
        }
        "undo" => ShipmentCommand::Undo(shipment?),
        "close" => ShipmentCommand::Close {
            shipment: shipment?,
            at,
        },
        _ => return None,
    };
    let asked = Asked {
        branch,
        shipment,
        command,
    };
    Some((field("csrf")?.to_owned(), asked))
}

/// The branch a shipment's button belongs to, as stored and not as sent.
async fn branch_of(opened: &Opened, asked: &Asked) -> Result<BranchId, Response> {
    let Some(shipment) = asked.shipment else {
        return Ok(asked.branch);
    };
    let loans = Arc::clone(&opened.2);
    match tokio::task::spawn_blocking(move || loans.shipment(shipment)).await {
        Ok(Ok(Some(found))) => Ok(match asked.command {
            ShipmentCommand::Close { .. } => found.summary.to,
            _ => found.summary.from,
        }),
        // The command says that there is no such shipment.
        Ok(Ok(None)) => Ok(asked.branch),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// What the page says was done, and where it leads.
fn done(t: &I18n, asked: &Asked, done: ShipmentDone) -> (String, Notice) {
    match done {
        ShipmentDone::Formed(shipment) => (page_of(shipment), ok(t.get("shipment-formed"))),
        ShipmentDone::Undone => (list_of(asked.branch), ok(t.get("shipment-undone"))),
        ShipmentDone::Closed { missing } => (
            asked.shipment.map_or_else(|| PATH.to_owned(), page_of),
            ok(t.get_numbers("shipment-closed", &[("missing", u64::from(missing))])),
        ),
    }
}

/// `POST /equipe/circulacao/remessas`: forms a shipment, undoes it or closes it.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some((csrf, mut asked)) = read_form(&fields, now(&state)) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&opened.0.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    asked.branch = match branch_of(&opened, &asked).await {
        Ok(branch) => branch,
        Err(response) => return response,
    };
    let needed = Permission::CirculationBackOffice;
    let within = crate::active_branch::within_reach(&state, &opened.0, asked.branch, needed).await;
    if let Err(refusal) = within {
        return refusal;
    }
    let (writer, actor) = (Arc::clone(&opened.2), opened.0.identity.id);
    let command = CirculationCommand::Shipment(asked.command.clone());
    let sent = tokio::task::spawn_blocking(move || writer.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let notices = match sent {
        Ok(Ok(CirculationOutput::Shipment { done: answer, .. })) => {
            let (address, notice) = done(t, &asked, answer);
            let kept = Kept::Notices(vec![notice]);
            let to = (address.as_str(), address.as_str());
            match after_post::see_other(&state, (&headers, &opened.0), to, kept) {
                Ok(response) => return response,
                Err(Kept::Notices(notices)) => notices,
                Err(_) => Vec::new(),
            }
        }
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_notices(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    list(&state, opened, Some(asked.branch), notices).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_takes_every_box_and_refuses_what_it_does_not_know() {
        let at: jiff::Zoned = "2026-11-20T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap();
        let read = |pairs: &[(&str, &str)]| {
            let fields: Vec<(String, String)> = pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect();
            read_form(&fields, at.clone()).map(|(_, asked)| asked.command)
        };
        let base = [("csrf", "x"), ("branch", "1"), ("to", "2")];
        let with = |more: &[(&str, &str)]| read(&[&base[..], more].concat());
        let formed = with(&[("op", "form"), ("transfer", "5"), ("transfer", "7")]);
        let Some(ShipmentCommand::Form { transfers, .. }) = formed else {
            panic!("{formed:?}");
        };
        assert_eq!(transfers, [TransferId(5), TransferId(7)]);
        assert!(with(&[("op", "form"), ("transfer", "x")]).is_none());
        assert!(with(&[("op", "undo")]).is_none());
        assert!(with(&[("op", "burn"), ("shipment", "1")]).is_none());
    }
}
