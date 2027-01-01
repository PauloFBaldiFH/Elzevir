// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron who enters by the institution's sign-in proves there again who they are, for an act
//! that would ask for the password (docs/specs/operations/institutional-login.md, items 36 and
//! 37).

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::sign_in_providers::{Answer, Attempt, NotConfirmed, ProviderId, SignInProvider};
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use serde::Deserialize;

use super::door::{self, Back, NotProved};
use super::patrons::{self, Going, leave_address};
use crate::AppState;
use crate::patron_login::current_patron;
use crate::session::{OpenedBy, ProvedAgain};

/// The act that waits for the patron to prove who they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Act {
    /// The download of their data.
    Baixar,
    /// The request to erase them.
    Apagar,
}

impl Act {
    const fn code(self) -> &'static str {
        match self {
            Self::Baixar => "baixar",
            Self::Apagar => "apagar",
        }
    }

    /// The part of the Privacy page that has it.
    const fn part(self) -> &'static str {
        match self {
            Self::Baixar => "privacy-download-title",
            Self::Apagar => "privacy-erase-title",
        }
    }

    const fn proved(self) -> ProvedAgain {
        match self {
            Self::Baixar => ProvedAgain::Download,
            Self::Apagar => ProvedAgain::Erasure,
        }
    }
}

/// Why nobody was proved, as the address of the Privacy page says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NotTheirs {
    /// The provider did not answer, or refused.
    Falhou,
    /// It proved somebody who is not this patron.
    Outra,
    /// It does not say when the password was typed.
    SemHora,
    /// The password was typed before.
    Antes,
}

impl NotTheirs {
    const fn code(self) -> &'static str {
        match self {
            Self::Falhou => "falhou",
            Self::Outra => "outra",
            Self::SemHora => "sem_hora",
            Self::Antes => "antes",
        }
    }

    /// The Fluent key of its words.
    pub(crate) const fn message_key(self) -> &'static str {
        match self {
            Self::Falhou => "opac-confirm-failed",
            Self::Outra => "opac-confirm-other",
            Self::SemHora => "opac-confirm-unsaid",
            Self::Antes => "opac-confirm-before",
        }
    }
}

/// Back to the Privacy page, at the part of the act.
fn told(act: Act, refused: Option<NotTheirs>) -> Response {
    let why = refused.map_or_else(String::new, |why| format!("&nao={}", why.code()));
    let (code, part) = (act.code(), act.part());
    Redirect::to(&format!("/conta/privacidade?confirma={code}{why}#{part}")).into_response()
}

/// Where `patron` confirms `act`: the name of each provider they enter by, and where it begins.
pub(crate) async fn ways_to_confirm(
    state: &AppState,
    patron: PatronId,
    act: Act,
) -> Vec<(String, String)> {
    let offered = patrons::providers(state).await;
    if offered.is_empty() {
        return Vec::new();
    }
    let linked = patrons::ways_of(state, patron).await;
    let way = |one: SignInProvider| {
        let address = format!("/conta/entrar/{}/confirmar?para={}", one.id, act.code());
        (one.entry.name, address)
    };
    offered
        .into_iter()
        .filter(|one| linked.iter().any(|linked| linked.id == one.id.0))
        .map(way)
        .collect()
}

/// How the way there is asked for.
#[derive(Deserialize)]
pub(super) struct Asked {
    para: Act,
    /// Set once the browser was sent to the public address.
    #[serde(default)]
    daqui: String,
}

/// `GET /conta/entrar/{id}/confirmar`: goes to the provider. It changes nothing here.
pub(super) async fn begin(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(asked): Query<Asked>,
    parts: Parts,
) -> Response {
    let act = asked.para;
    if let Some(address) = patrons::elsewhere(&state, &parts, &asked.daqui) {
        let way = format!("/conta/entrar/{id}/confirmar?para={}&daqui=1", act.code());
        return Redirect::to(&format!("{address}{way}")).into_response();
    }
    let Some(session) = current_patron(&state, &parts.headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let going = Going::Confirming(session.identity.id, act);
    match patrons::go(&state, ProviderId(id), going, &parts).await {
        Ok(response) => response,
        Err(_) => told(act, Some(NotTheirs::Falhou)),
    }
}

/// The browser of `patron` came back from proving who they are, for `act`.
pub(super) async fn arrive(
    state: &AppState,
    headers: &HeaderMap,
    attempt: Attempt,
    (patron, act): (PatronId, Act),
    (back, now): (Back, Timestamp),
) -> Response {
    let before = attempt.provider.clone();
    match theirs(state, attempt, patron, (back, now)).await {
        Ok(answer) => {
            let at = OpenedBy {
                provider: before.id,
                leaves_at: leave_address(&answer, &before),
            };
            let kept = current_patron(state, headers)
                .filter(|session| session.identity.id == patron)
                .is_some_and(|session| {
                    let sessions = &state.inner.patron_sessions;
                    let now = (Some(at), Instant::now());
                    sessions.prove_again(&session.csrf, act.proved(), now)
                });
            // Without the session the page asks to sign in.
            told(act, (!kept).then_some(NotTheirs::Falhou))
        }
        Err(why) => told(act, Some(why)),
    }
}

/// Checks that `attempt` proved `patron`, now.
async fn theirs(
    state: &AppState,
    attempt: Attempt,
    patron: PatronId,
    (back, now): (Back, Timestamp),
) -> Result<Answer, NotTheirs> {
    let failed = NotTheirs::Falhou;
    let (before, sent) = (attempt.provider.clone(), attempt.sent_at());
    let answer = door::end(state, attempt, back, now)
        .await
        .map_err(|why| match why {
            NotProved::Failed(_) | NotProved::Changed | NotProved::Broken => failed,
        })?;
    let still = patrons::offered(state, before.id.0).await;
    if !still.is_some_and(|one| one.entry.proves_as(&before.entry)) {
        return Err(failed);
    }
    answer.confirms(sent).map_err(|why| match why {
        NotConfirmed::Unsaid => NotTheirs::SemHora,
        NotConfirmed::Before => NotTheirs::Antes,
    })?;
    let login = state.institution.login.as_ref().ok_or(failed)?;
    let (links, subject) = (Arc::clone(&login.patrons), answer.person.subject.clone());
    let known = tokio::task::spawn_blocking(move || links.known(before.id, &subject)).await;
    match known {
        Ok(Ok(Some(known))) if known.id == patron => Ok(answer),
        Ok(Ok(_)) => Err(NotTheirs::Outra),
        Ok(Err(_)) | Err(_) => Err(failed),
    }
}
