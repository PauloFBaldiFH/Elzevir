// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of the works of who is signed in (item 20).

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use elzevir_app::submissions::{Submission, SubmissionState};
use elzevir_web_templates::{I18n, OpacWorkRow, OpacWorks};
use serde::Deserialize;

use super::{PAGE, address, author, failed, with, words};
use crate::circulation::ok;
use crate::patron_login::no_store;
use crate::patrons::shown;
use crate::{AppState, render};

/// What the last action did.
#[derive(Deserialize)]
pub(super) struct Done {
    aviso: Option<String>,
}

fn row(state: &AppState, t: &I18n, one: Submission) -> OpacWorkRow {
    let (status, status_class) = words::state(t, one.state);
    let changed = one
        .changed_at
        .to_zoned(state.inner.config.time_zone.clone())
        .date();
    let when = match (one.state, one.sent_on) {
        (SubmissionState::Draft, _) | (_, None) => {
            t.get_with("works-changed-on", "day", &shown(t, changed))
        }
        (_, Some(day)) => t.get_with("works-sent-on", "day", &shown(t, day)),
    };
    OpacWorkRow {
        href: address(one.id),
        title: if one.work.title.is_empty() {
            t.get("works-no-title")
        } else {
            one.work.title
        },
        kind: words::kind(t, &one.work.kind),
        when,
        status,
        status_class,
    }
}

/// `GET /conta/trabalhos`.
pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(done): Query<Done>,
) -> Response {
    let author = match author(&state, &headers, PAGE).await {
        Ok(author) => author,
        Err(response) => return *response,
    };
    let patron = author.id();
    let Ok(works) = with(&author.works, move |port| port.own_works(patron)).await else {
        return failed();
    };
    let t = &state.inner.i18n;
    let notice = match done.aviso.as_deref() {
        Some("enviado") => Some("works-sent"),
        Some("retirado") => Some("works-withdrawn"),
        Some("apagado") => Some("works-discarded"),
        _ => None,
    };
    no_store(render(&OpacWorks {
        t,
        url: PAGE,
        notice: notice.map(|key| ok(t.get(key))),
        bar: author.standing.bar.map(|bar| words::bar(t, bar)),
        rows: works.into_iter().map(|one| row(&state, t, one)).collect(),
    }))
}
