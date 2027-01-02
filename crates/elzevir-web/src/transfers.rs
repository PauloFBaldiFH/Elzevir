// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/transferencias`: sending an Item to another branch by hand, the
//! transfers on their way to the desk's branch, and cancelling one
//! (docs/specs/circulation/transfers.md).

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use elzevir_app::holds::CheckinHold;
use elzevir_app::holds_to_pull::PullBy;
use elzevir_app::staff::Permission;
use elzevir_app::transfers::{
    BranchWork, IncomingTransfer, TransferId, TransferOutcome, TransferRequest, TransferWhy,
    Transferred, is_late,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::HoldMatch;
use elzevir_web_templates::{DeskOption, I18n, IncomingRow, NetworkRow, Notice, StaffTransfers};
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::{Opened, back_office, desks, now, ok, refused};
use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Query string of the page: the branch of the desk.
#[derive(Deserialize)]
pub(crate) struct TransfersParams {
    biblioteca: Option<i64>,
}

/// The send and cancel buttons.
#[derive(Deserialize)]
pub(crate) struct TransferForm {
    csrf: String,
    desk: i64,
    op: String,
    #[serde(default)]
    barcode: String,
    to: Option<i64>,
}

/// What the page shows besides the lists.
#[derive(Default)]
struct View {
    notices: Vec<Notice>,
    refused: Option<String>,
    anyway: Option<String>,
    to: Option<BranchId>,
}

fn branch_name(branches: &[DeskOption], id: BranchId) -> String {
    branches
        .iter()
        .find(|branch| branch.id == id.0)
        .map(|branch| branch.name.clone())
        .unwrap_or_default()
}

/// The reason as shown; one the interface does not know shows as stored.
pub(crate) fn reason_text(t: &I18n, reason: &str) -> String {
    TransferWhy::from_stored(reason).map_or_else(|| reason.to_owned(), |why| t.get(why_key(why)))
}

/// The message that names why an Item travels.
pub(crate) const fn why_key(why: TransferWhy) -> &'static str {
    match why {
        TransferWhy::Manual => "transfer-reason-manual",
        TransferWhy::ToHome => "transfer-reason-return-to-home",
        TransferWhy::ToHolding => "transfer-reason-return-to-holding",
        TransferWhy::ForHold => "transfer-reason-reserve",
        TransferWhy::HoldCancelled => "transfer-reason-cancel-reserve",
        TransferWhy::NextStage => "transfer-reason-next-stage",
        TransferWhy::ToStage => "transfer-reason-to-stage",
        TransferWhy::ItemLimit => "transfer-reason-item-limit",
    }
}

fn incoming_row(
    t: &I18n,
    transfer: IncomingTransfer,
    (late_after, today): (u32, Date),
) -> IncomingRow {
    IncomingRow {
        id: transfer.id.0,
        barcode: transfer.barcode.unwrap_or_else(|| "—".to_owned()),
        title: transfer.title,
        call_number: transfer.call_number.unwrap_or_else(|| "—".to_owned()),
        from: transfer.from,
        late: is_late(&transfer.sent_at, late_after, today),
        sent: shown(t, transfer.sent_at.date()),
        reason: reason_text(t, &transfer.reason),
    }
}

/// What waits at each branch, where there is more than one (item 25).
fn network_rows(
    work: Vec<BranchWork>,
    rotating: Option<Vec<usize>>,
    (late_after, today): (u32, Date),
) -> Vec<NetworkRow> {
    if work.len() < 2 {
        return Vec::new();
    }
    let late = |one: &BranchWork| {
        let sent = one.coming.iter();
        sent.filter(|sent| is_late(sent, late_after, today)).count()
    };
    let mut rotating = rotating.into_iter().flatten();
    work.into_iter()
        .map(|one| NetworkRow {
            rotating: rotating.next(),
            late: late(&one),
            coming: one.coming.len(),
            branch: one.branch.0,
            name: one.name,
            to_pull: one.to_pull,
            unlisted: one.unlisted,
        })
        .collect()
}

/// The notices of a transfer.
fn sent_notices(
    t: &I18n,
    barcode: &str,
    done: &Transferred,
    to: BranchId,
    branches: &[DeskOption],
) -> Vec<Notice> {
    let mut notices = Vec::new();
    if done.returned_from.is_some() {
        notices.push(ok(t.get("transfer-returned-first")));
    }
    notices.push(match done.outcome {
        TransferOutcome::Sent { .. } => ok(t.get_texts(
            "transfer-sent",
            &[("barcode", barcode), ("branch", &branch_name(branches, to))],
        )),
        TransferOutcome::HoldFound(CheckinHold {
            found: HoldMatch::Waiting(_),
            ..
        }) => refused(t.get("transfer-hold-waiting")),
        TransferOutcome::HoldFound(CheckinHold { pickup, .. }) => refused(t.get_with(
            "transfer-hold-found",
            "branch",
            &branch_name(branches, pickup),
        )),
    });
    if done.hold_back {
        notices.push(ok(t.get("hold-back-in-queue")));
    }
    notices
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    loans: Opened,
    desk: Option<BranchId>,
    view: View,
) -> Response {
    let desk = crate::circulation::desk_at(state, session, desk).await;
    let desks = match desks(state, desk).await {
        Ok(desks) => desks,
        Err(response) => return response,
    };
    let Some(at) = desks
        .iter()
        .find(|desk| desk.selected)
        .map(|desk| BranchId(desk.id))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (_, _, loans) = loans;
    let policy = match crate::policy_in_force::read(state).await {
        Ok(policy) => policy,
        Err(status) => return status.into_response(),
    };
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, CirculationDeskError>((loans.transfers_to_receive(at)?, loans.network_work()?))
    })
    .await;
    let Ok(Ok((incoming, work))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let days = (policy.transfer_late_after_days().value, today(state));
    // The last destination stays chosen; else the first branch the desk is not at.
    let to = view.to.filter(|to| *to != at).or_else(|| {
        desks
            .iter()
            .map(|desk| BranchId(desk.id))
            .find(|id| *id != at)
    });
    let destinations = desks
        .iter()
        .filter(|desk| desk.id != at.0)
        .map(|desk| DeskOption {
            id: desk.id,
            name: desk.name.clone(),
            selected: Some(BranchId(desk.id)) == to,
        })
        .collect();
    let branches = work.iter().map(|one| one.branch).collect();
    let rotating = crate::rotations::to_send(state, branches, days.1).await;
    let refused = view.notices.iter().any(|notice| notice.refused) && view.anyway.is_none();
    let mut response = render(&StaffTransfers {
        t,
        csrf: &session.csrf,
        desks,
        destinations,
        notices: view.notices,
        refused: view.refused,
        anyway: view.anyway,
        incoming: incoming
            .into_iter()
            .map(|transfer| incoming_row(t, transfer, days))
            .collect(),
        network: network_rows(work, rotating, days),
        sends_on_rotation: crate::rotations::sends(state, session),
        one_pulls: policy.pull_by().value == PullBy::OneBranch,
    });
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/circulacao/transferencias`: the page, at the chosen desk.
pub(crate) async fn transfers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<TransfersParams>,
) -> Response {
    match back_office(&state, &headers) {
        Ok(opened) => {
            let session = opened.0.clone();
            let desk = params.biblioteca.map(BranchId);
            page(&state, &session, opened, desk, View::default()).await
        }
        Err(response) => *response,
    }
}

/// `POST /equipe/circulacao/transferencias`: sends an Item, sends it although a hold wants
/// it, or cancels an open transfer; then shows the page at the same desk.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<TransferForm>,
) -> Response {
    let opened = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let session = opened.0.clone();
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let desk = BranchId(form.desk);
    if let Err(refusal) = crate::active_branch::within_reach(
        &state,
        &session,
        desk,
        Permission::CirculationBackOffice,
    )
    .await
    {
        return refusal;
    }
    let barcode = form.barcode.trim().to_owned();
    let to = form.to.map(BranchId);
    let command = match (form.op.as_str(), to) {
        ("send" | "send-anyway", Some(to)) => CirculationCommand::Transfer(TransferRequest {
            barcode: barcode.clone(),
            from: desk,
            to,
            ignore_hold: form.op == "send-anyway",
            at: now(&state),
        }),
        (op, _) => match op.strip_prefix("cancel:").and_then(|id| id.parse().ok()) {
            Some(id) => CirculationCommand::CancelTransfer(TransferId(id)),
            None => return StatusCode::BAD_REQUEST.into_response(),
        },
    };
    let loans = Clone::clone(&opened.2);
    let actor = session.identity.id;
    let done = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let mut view = View {
        to,
        ..View::default()
    };
    match done {
        Ok(Ok(CirculationOutput::Transferred(sent))) => {
            let names = match desks(&state, None).await {
                Ok(names) => names,
                Err(response) => return response,
            };
            if matches!(sent.outcome, TransferOutcome::HoldFound(_)) {
                view.anyway = Some(barcode.clone());
            }
            view.notices = sent_notices(t, &barcode, &sent, to.unwrap_or(desk), &names);
        }
        Ok(Ok(CirculationOutput::TransferCancelled { hold_back })) => {
            view.notices = vec![ok(t.get("transfer-cancelled"))];
            if hold_back {
                view.notices.push(ok(t.get("hold-back-in-queue")));
            }
        }
        Ok(Ok(_)) => {}
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            view.refused = Some(barcode).filter(|code| !code.is_empty());
            view.notices = crate::loan_refusals::explained(&state, &session, &refusal).await;
        }
        Ok(Err(CirculationDeskError::Busy)) => {
            view.notices = vec![refused(t.get("circulation-busy"))];
        }
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    }
    page(&state, &session, opened, Some(desk), view).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_the_interface_does_not_know_shows_as_stored() {
        let english = I18n::english().unwrap();
        assert_eq!(reason_text(&english, "Manual"), "Sent by hand");
        assert_eq!(reason_text(&english, "Reserve"), "For a hold");
        assert_eq!(
            reason_text(&english, "RotatingCollection"),
            "RotatingCollection"
        );
    }
}
