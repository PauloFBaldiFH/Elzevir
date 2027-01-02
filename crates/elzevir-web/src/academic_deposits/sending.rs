// SPDX-License-Identifier: GPL-3.0-or-later
//! Sending a work to the library, taking it back, and throwing a draft away
//! (items 18 to 20).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Redirect, Response};
use elzevir_app::submissions::{
    SendRules, Submission, SubmissionAction, SubmissionId, SubmissionRefusal,
};
use elzevir_web_templates::{Notice, OpacWorkSend};
use serde::Deserialize;

use super::{Author, PAGE, address, author, explained, form, rules, words};
use crate::circulation::refused;
use crate::patron_login::no_store;
use crate::patrons::today;
use crate::security::tokens_match;
use crate::{AppState, render};

/// What the page of the sending sends.
#[derive(Deserialize)]
pub(super) struct Accepted {
    csrf: String,
    #[serde(default)]
    version: i64,
    /// The declaration as the page had it.
    #[serde(default)]
    declaration: String,
    /// `1` when it was ticked.
    #[serde(default, rename = "accepted")]
    ticked: String,
}

/// What the buttons send.
#[derive(Deserialize)]
pub(super) struct Said {
    csrf: String,
}

impl Said {
    pub(super) fn csrf(&self) -> &str {
        &self.csrf
    }
}

/// What still keeps `work` from being sent, in words.
fn missing(state: &AppState, work: &Submission, rules: &SendRules) -> Vec<String> {
    let t = &state.inner.i18n;
    let mut missing: Vec<String> = work
        .work
        .problems(rules, today(state))
        .into_iter()
        .map(|problem| words::problem(t, problem))
        .collect();
    if work.main_file().is_none() {
        missing.push(t.get("works-no-main-file"));
    }
    missing
}

fn page(
    state: &AppState,
    author: &Author,
    (work, rules): (&Submission, &SendRules),
    notice: Option<Notice>,
) -> Response {
    let t = &state.inner.i18n;
    let wrong = notice.is_some();
    let mut response = no_store(render(&OpacWorkSend {
        t,
        csrf: &author.session.csrf,
        list: PAGE,
        back: address(work.id),
        notice,
        bar: author.standing.bar.map(|bar| words::bar(t, bar)),
        title: &work.work.title,
        version: work.version,
        missing: missing(state, work, rules),
        files: form::files(t, work),
        declaration: &rules.declaration,
    }));
    if wrong && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The author, their work and what the library asks of it.
async fn opened(
    state: &AppState,
    headers: &HeaderMap,
    id: SubmissionId,
) -> Result<(Author, Submission, SendRules), Box<Response>> {
    let author = author(state, headers, &address(id)).await?;
    let work = author.work(id).await?;
    let rules = rules(state).await?;
    Ok((author, work, rules))
}

/// `GET /conta/trabalhos/{work}/enviar`.
pub(super) async fn review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let id = SubmissionId(number);
    match opened(&state, &headers, id).await {
        Ok((_, work, _)) if !work.state.may_change() => Redirect::to(&address(id)).into_response(),
        Ok((author, work, rules)) => page(&state, &author, (&work, &rules), None),
        Err(response) => *response,
    }
}

/// `POST /conta/trabalhos/{work}/enviar`.
pub(super) async fn send(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(accepted): Form<Accepted>,
) -> Response {
    let id = SubmissionId(number);
    let (author, work, rules) = match opened(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&author.session.csrf, &accepted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let problems = work.work.problems(&rules, today(&state));
    let result = if !problems.is_empty() && work.state.may_change() {
        Err(SubmissionRefusal::Work(problems).into())
    } else if accepted.ticked != "1" || !same(&accepted.declaration, &rules.declaration) {
        Err(SubmissionRefusal::Declaration.into())
    } else {
        let action = SubmissionAction::Send {
            id,
            version: accepted.version,
            declaration: rules.declaration.clone(),
            on: today(&state),
        };
        author.act(&state, action).await
    };
    match result {
        Ok(_) => Redirect::to(&format!("{PAGE}?aviso=enviado")).into_response(),
        Err(error) => match explained(&state.inner.i18n, &error) {
            Ok(why) if work.state.may_change() => {
                page(&state, &author, (&work, &rules), Some(refused(why)))
            }
            Ok(why) => form::work_page(&state, &author, &work, Some(refused(why))).await,
            Err(response) => *response,
        },
    }
}

/// Whether two texts are the same but for how a browser ends a line.
fn same(one: &str, other: &str) -> bool {
    one.lines()
        .map(str::trim_end)
        .eq(other.lines().map(str::trim_end))
}

/// `POST /conta/trabalhos/{work}/retirar`.
pub(super) async fn withdraw(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(said): Form<Said>,
) -> Response {
    let action = SubmissionAction::Withdraw(SubmissionId(number));
    act(
        &state,
        &headers,
        (SubmissionId(number), said),
        action,
        "retirado",
    )
    .await
}

/// `POST /conta/trabalhos/{work}/apagar`.
pub(super) async fn discard(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(said): Form<Said>,
) -> Response {
    let action = SubmissionAction::Discard(SubmissionId(number));
    act(
        &state,
        &headers,
        (SubmissionId(number), said),
        action,
        "apagado",
    )
    .await
}

async fn act(
    state: &AppState,
    headers: &HeaderMap,
    (id, said): (SubmissionId, Said),
    action: SubmissionAction,
    done: &str,
) -> Response {
    let author = match author(state, headers, &address(id)).await {
        Ok(author) => author,
        Err(response) => return *response,
    };
    if !tokens_match(&author.session.csrf, &said.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match author.act(state, action).await {
        Ok(_) => Redirect::to(&format!("{PAGE}?aviso={done}")).into_response(),
        Err(error) => match explained(&state.inner.i18n, &error) {
            Ok(why) => match author.work(id).await {
                Ok(work) => form::work_page(state, &author, &work, Some(refused(why))).await,
                Err(response) => *response,
            },
            Err(response) => *response,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::same;

    #[test]
    fn a_declaration_is_the_same_however_the_browser_ends_its_lines() {
        assert!(same("Uma linha.\r\nOutra.", "Uma linha.\nOutra."));
        assert!(!same("Uma linha.\nOutra coisa.", "Uma linha.\nOutra."));
        assert!(!same("", "Uma linha."));
    }
}
