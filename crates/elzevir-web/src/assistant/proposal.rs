// SPDX-License-Identifier: GPL-3.0-or-later
//! The proposals of a conversation (docs/specs/interface/assistant.md, section 7): what
//! the panel keeps of each one, and the only two routes that settle it. Nothing the model
//! writes and nothing typed in the conversation reaches them.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use elzevir_app::assistant::proposal::{Standing, VALID_FOR};
use elzevir_app::assistant::{DepositShown, EditShown, NameShown, RenewalShown, ToolsFailure};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    AssistantDeposit, AssistantDepositCard, AssistantEdit, AssistantEditCard, AssistantName,
    AssistantNameCard, AssistantRenewal, AssistantRenewalCard, I18n, Notice,
};
use jiff::{Timestamp, Zoned};

use super::answering::{Asker, still_may};
use super::talk::Talk;
use super::{deposit, edit, gone, name, open, patron, renewal};
use crate::circulation::refused;
use crate::{AppState, render};

/// What a proposal would do.
#[derive(Clone)]
pub(super) enum Content {
    /// Renews the loans of a patron.
    Renewal(Box<RenewalShown>),
    /// Edits a record.
    Edit(Box<EditShown>),
    /// Corrects the name of an authority.
    Name(Box<NameShown>),
    /// Starts or publishes the deposit of a record.
    Deposit(Box<DepositShown>),
}

impl Content {
    /// What the account needs to see it and to confirm it.
    pub(super) const fn permission(&self) -> Permission {
        match self {
            Self::Renewal(_) => Permission::OperateDesk,
            Self::Edit(_) | Self::Name(_) | Self::Deposit(_) => Permission::Cataloguing,
        }
    }
}

/// What it shows, as it was prepared.
#[derive(Clone)]
pub(super) enum Card {
    /// Of a renewal.
    Renewal(AssistantRenewalCard),
    /// Of an edit.
    Edit(AssistantEditCard),
    /// Of the correction of a name.
    Name(AssistantNameCard),
    /// Of a deposit.
    Deposit(AssistantDepositCard),
}

/// What came of it.
#[derive(Clone, Default)]
pub(super) struct Outcome {
    /// In words.
    pub(super) notices: Vec<Notice>,
    /// The page that undoes it.
    pub(super) undo: Option<String>,
}

impl Outcome {
    /// Nothing was done, and why.
    pub(super) fn refused(t: &I18n, key: &str) -> Self {
        Self {
            notices: vec![refused(t.get(key))],
            undo: None,
        }
    }
}

/// The hour until which what was read at `made` may be confirmed.
pub(super) fn until(t: &I18n, made: &Zoned) -> String {
    made.checked_add(VALID_FOR).map_or_else(
        |_| String::new(),
        |until| crate::patrons::clock(t, until.time()),
    )
}

/// `GET /equipe/ia/assistente/proposta/{n}`: the card, as it stands now.
pub(super) async fn card(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<u64>,
) -> Response {
    match opened(&state, &headers, number) {
        Ok((_, talk, _)) => page(&state, &talk, number),
        Err(response) => *response,
    }
}

/// `POST /equipe/ia/assistente/proposta/{n}/descartar`: gives it up.
pub(super) async fn discard(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<u64>,
) -> Response {
    match opened(&state, &headers, number) {
        Ok((_, talk, _)) => {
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
    let (asker, talk, permission) = match opened(&state, &headers, number) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    // The stored account too, which may have lost the permission since the sign-in.
    let (checked, who) = (state.clone(), asker.clone());
    let allowed = tokio::task::spawn_blocking(move || {
        still_may(&checked, &who, &[Permission::Assistant, permission])
    })
    .await
    .unwrap_or(Err(ToolsFailure::Unavailable));
    let (status, key) = match allowed {
        Ok(_) => {
            if let Some(content) = talk.confirm(number, Timestamp::now()) {
                let running = carry_out(state.clone(), asker, Arc::clone(&talk), (number, content));
                // Apart from this request, so that one dropped halfway still ends the
                // proposal. A task that broke leaves it as being done, which nobody can
                // confirm again.
                tokio::spawn(running).await.ok();
            }
            return page(&state, &talk, number);
        }
        Err(ToolsFailure::NotPermitted(lacking)) => (StatusCode::FORBIDDEN, lacks(lacking)),
        Err(ToolsFailure::Unavailable) => {
            (StatusCode::SERVICE_UNAVAILABLE, "assistant-failed-server")
        }
    };
    gone(&state, status, key)
}

/// The message for an account without this permission.
pub(super) const fn lacks(permission: Permission) -> &'static str {
    match permission {
        Permission::OperateDesk => "assistant-failed-patrons",
        Permission::Cataloguing => "assistant-failed-cataloguing",
        Permission::ReportStudio => "assistant-failed-reports",
        _ => "assistant-failed-permission",
    }
}

async fn carry_out(
    state: AppState,
    asker: Asker,
    talk: Arc<Talk>,
    (number, content): (u64, Content),
) {
    let outcome = match content {
        Content::Renewal(shown) => renewal::carry_out(&state, &asker, *shown).await,
        Content::Edit(shown) => edit::carry_out(&state, &asker, *shown).await,
        Content::Name(shown) => name::carry_out(&state, &asker, *shown).await,
        Content::Deposit(shown) => deposit::carry_out(&state, &asker, *shown).await,
    };
    talk.finish(number, outcome);
}

/// The conversation of this session, for a person who may see this proposal now, and the
/// permission it takes.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
    number: u64,
) -> Result<(Asker, Arc<Talk>, Permission), Box<Response>> {
    let opened = open(state, headers)?;
    let (talk, _) = opened.talk(state)?;
    let kept = talk.and_then(|talk| {
        let permission = talk.permission(number)?;
        Some((talk, permission))
    });
    let (talk, permission) = kept.ok_or_else(|| {
        Box::new(gone(
            state,
            StatusCode::NOT_FOUND,
            "assistant-proposal-gone",
        ))
    })?;
    if permission == Permission::OperateDesk {
        patron::check(state, &opened)?;
    } else if !opened.asker.identity.can(permission) {
        return Err(gone(state, StatusCode::FORBIDDEN, lacks(permission)).into());
    }
    Ok((opened.asker, talk, permission))
}

fn page(state: &AppState, talk: &Talk, number: u64) -> Response {
    let t = &state.inner.i18n;
    let Some((card, standing, outcome)) = talk.proposal(number, Timestamp::now()) else {
        return gone(state, StatusCode::NOT_FOUND, "assistant-proposal-gone");
    };
    match card {
        Card::Renewal(card) => render(&AssistantRenewal {
            t,
            number,
            standing: standing_name(standing, "assistant-proposal-running").map(|key| t.get(key)),
            card: &card,
            outcome: &outcome.notices,
        }),
        Card::Edit(card) => render(&AssistantEdit {
            t,
            number,
            standing: standing_name(standing, "assistant-edit-running").map(|key| t.get(key)),
            card: &card,
            outcome: &outcome.notices,
            undo: outcome.undo.as_deref(),
        }),
        Card::Name(card) => render(&AssistantName {
            t,
            number,
            standing: standing_name(standing, "assistant-edit-running").map(|key| t.get(key)),
            card: &card,
            outcome: &outcome.notices,
            undo: outcome.undo.as_deref(),
        }),
        Card::Deposit(card) => render(&AssistantDeposit {
            t,
            number,
            standing: standing_name(standing, "assistant-deposit-running").map(|key| t.get(key)),
            card: &card,
            outcome: &outcome.notices,
        }),
    }
}

/// The message that says where a proposal is. One that waits has its buttons instead, and
/// one that was done has its outcome.
const fn standing_name(standing: Standing, running: &'static str) -> Option<&'static str> {
    match standing {
        Standing::Waiting => None,
        Standing::Expired => Some("assistant-proposal-expired"),
        Standing::Discarded => Some("assistant-proposal-discarded"),
        Standing::Running => Some(running),
        Standing::Done => Some("assistant-proposal-done"),
    }
}
