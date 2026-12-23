// SPDX-License-Identifier: GPL-3.0-or-later
//! The proposal to renew a patron's loans (docs/specs/interface/assistant.md, sections 5.9
//! and 7): its card, and the only two routes that settle it. Nothing the model writes and
//! nothing typed in the conversation reaches them.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use elzevir_app::assistant::proposal::{Standing, VALID_FOR};
use elzevir_app::assistant::{RenewalShown, Shown, ToolsFailure};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_web_templates::{AssistantRenewal, AssistantRenewalCard, AssistantRenewalRow};
use jiff::{Timestamp, Zoned};

use super::answering::{Asker, still_may};
use super::patron::check;
use super::talk::Talk;
use super::{gone, open};
use crate::circulation::{due_text, money, now, refused};
use crate::patron_loans::{Batch, NotRenewed, lines, reasons, renew_all};
use crate::patrons::{full_name, shown as shown_day};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The renewals a turn prepared, the last one of each patron.
pub(super) fn prepared(shown: &[Shown]) -> Vec<RenewalShown> {
    let mut renewals: Vec<RenewalShown> = Vec::new();
    for one in shown {
        if let Shown::Renewal(renewal) = one {
            renewals.retain(|other| other.patron != renewal.patron);
            renewals.push((**renewal).clone());
        }
    }
    renewals
}

/// The card as it was prepared. What became of it is added each time it is shown.
pub(super) async fn draw(
    state: &AppState,
    session: &ActiveSession,
    shown: &RenewalShown,
) -> AssistantRenewalCard {
    let t = &state.inner.i18n;
    let (mut rows, mut not_renewed) = (Vec::new(), Vec::new());
    for one in &shown.loans {
        match &one.outcome {
            Ok(renewal) => rows.push(AssistantRenewalRow {
                title: one.title.clone(),
                barcode: one.barcode.clone(),
                before: due_text(t, &one.before),
                after: shown_day(t, renewal.after),
                fine: renewal.fine.map(|fine| money(t, fine)),
                still_overdue: renewal.after < shown.read_at.date(),
            }),
            Err(refusal) => not_renewed.push(NotRenewed {
                barcode: one.barcode.clone(),
                title: one.title.clone(),
                refusal: CirculationRefusal::Renew(refusal.clone()),
            }),
        }
    }
    let until = shown.read_at.checked_add(VALID_FOR);
    AssistantRenewalCard {
        href: format!("/equipe/leitores/{}", shown.patron.0),
        name: full_name(&shown.surname, shown.first_name.as_deref()),
        cardnumber: shown.cardnumber.clone(),
        rows,
        not_renewed: reasons(state, session, not_renewed).await,
        until: until.map_or_else(
            |_| String::new(),
            |until| until.strftime("%H:%M").to_string(),
        ),
    }
}

/// `GET /equipe/ia/assistente/proposta/{n}`: the card, as it stands now.
pub(super) async fn card(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<u64>,
) -> Response {
    match opened(&state, &headers) {
        Ok((_, talk)) => page(&state, &talk, number),
        Err(response) => *response,
    }
}

/// `POST /equipe/ia/assistente/proposta/{n}/descartar`: gives it up.
pub(super) async fn discard(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<u64>,
) -> Response {
    match opened(&state, &headers) {
        Ok((_, talk)) => {
            talk.discard(number, Timestamp::now());
            page(&state, &talk, number)
        }
        Err(response) => *response,
    }
}

/// `POST /equipe/ia/assistente/proposta/{n}`: does what the card shows, once. Sent again,
/// it says what the first one did.
pub(super) async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<u64>,
) -> Response {
    let (asker, talk) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    // The stored account too, which may have lost the permission since the sign-in.
    let (checked, who) = (state.clone(), asker.clone());
    let allowed = tokio::task::spawn_blocking(move || {
        still_may(
            &checked,
            &who,
            &[Permission::Assistant, Permission::OperateDesk],
        )
    })
    .await
    .unwrap_or(Err(ToolsFailure::Unavailable));
    let (status, key) = match allowed {
        Ok(_) => {
            if let Some(shown) = talk.confirm(number, Timestamp::now()) {
                let running = carry_out(state.clone(), asker, Arc::clone(&talk), (number, shown));
                // Apart from this request, so that one dropped halfway still ends the
                // proposal. A task that broke leaves it as being done, which nobody can
                // confirm again.
                tokio::spawn(running).await.ok();
            }
            return page(&state, &talk, number);
        }
        Err(ToolsFailure::NotPermitted(Permission::OperateDesk)) => {
            (StatusCode::FORBIDDEN, "assistant-failed-patrons")
        }
        Err(ToolsFailure::NotPermitted(_)) => {
            (StatusCode::FORBIDDEN, "assistant-failed-permission")
        }
        Err(ToolsFailure::Unavailable) => {
            (StatusCode::SERVICE_UNAVAILABLE, "assistant-failed-server")
        }
    };
    gone(&state, status, key)
}

/// The conversation of this session, for a person who may see patrons now.
fn opened(state: &AppState, headers: &HeaderMap) -> Result<(Asker, Arc<Talk>), Box<Response>> {
    let opened = open(state, headers)?;
    check(state, &opened)?;
    let (talk, _) = opened.talk(state)?;
    let talk = talk.ok_or_else(|| {
        Box::new(gone(
            state,
            StatusCode::NOT_FOUND,
            "assistant-proposal-gone",
        ))
    })?;
    Ok((opened.asker, talk))
}

fn page(state: &AppState, talk: &Talk, number: u64) -> Response {
    let t = &state.inner.i18n;
    match talk.proposal(number, Timestamp::now()) {
        Some((card, standing, outcome)) => render(&AssistantRenewal {
            t,
            number,
            standing: standing_name(standing).map(|key| t.get(key)),
            card: &card,
            outcome: &outcome,
        }),
        None => gone(state, StatusCode::NOT_FOUND, "assistant-proposal-gone"),
    }
}

/// The message that says where a proposal is. One that waits has its buttons instead, and
/// one that was done has its outcome.
const fn standing_name(standing: Standing) -> Option<&'static str> {
    match standing {
        Standing::Waiting => None,
        Standing::Expired => Some("assistant-proposal-expired"),
        Standing::Discarded => Some("assistant-proposal-discarded"),
        Standing::Running => Some("assistant-proposal-running"),
        Standing::Done => Some("assistant-proposal-done"),
    }
}

/// How the renewals ended.
enum Ended {
    /// Each loan had its own answer.
    Each(Batch),
    /// The loans are not as they were shown, so none was renewed.
    Changed,
    /// The writer had no room, so none was tried.
    Busy,
}

async fn carry_out(
    state: AppState,
    asker: Asker,
    talk: Arc<Talk>,
    (number, shown): (u64, RenewalShown),
) {
    let (loans, at, actor) = (state.loans.clone(), now(&state), asker.identity.id);
    let ended = match loans {
        Some(loans) => {
            tokio::task::spawn_blocking(move || renew(&*loans, actor, &shown, &at)).await
        }
        None => Ok(Err(CirculationDeskError::Busy)),
    };
    let t = &state.inner.i18n;
    let none = |key| vec![refused(t.get(key))];
    let outcome = match ended {
        Ok(Ok(Ended::Each(batch))) => {
            let session = asker.session_of(asker.identity.clone());
            lines(&state, &session, batch).await
        }
        Ok(Ok(Ended::Changed)) => none("assistant-renewal-changed"),
        Ok(Ok(Ended::Busy) | Err(CirculationDeskError::Busy)) => none("assistant-renewal-busy"),
        // It may have failed after some of them.
        Ok(Err(_)) | Err(_) => none("assistant-renewal-unsure"),
    };
    talk.finish(number, outcome);
}

/// Renews what the card shows, if a second rehearsal still gives the same. Each command
/// also refuses by itself what is not as shown, whatever happens after the rehearsal
/// (docs/specs/circulation/renewal.md, items 24 and 25).
fn renew(
    loans: &dyn LoanDesk,
    actor: StaffId,
    shown: &RenewalShown,
    at: &Zoned,
) -> Result<Ended, CirculationDeskError> {
    let rehearsal = CirculationCommand::RehearseRenewals(shown.rehearsal(at.clone()));
    match loans.circulate(actor, rehearsal) {
        Ok(CirculationOutput::RenewalsRehearsed(again)) if again == shown.loans => {}
        Ok(_) | Err(CirculationDeskError::Refused(_)) => return Ok(Ended::Changed),
        Err(CirculationDeskError::Busy) => return Ok(Ended::Busy),
        Err(error) => return Err(error),
    }
    let requests = shown.loans.iter().filter_map(|one| {
        let request = one.renewal(shown.desk, at)?;
        Some((one.title.clone(), request))
    });
    renew_all(loans, actor, requests.collect()).map(Ended::Each)
}
