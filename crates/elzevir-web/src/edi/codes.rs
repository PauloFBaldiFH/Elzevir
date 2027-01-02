// SPDX-License-Identifier: GPL-3.0-or-later
//! The codes vendors know the library by (docs/specs/acquisitions/edifact.md, item 28).

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::edi::{EdiCommand, EdiError, GivenBy, OwnCode, own_codes_mark};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{EdiCodeRow, EdiCodesPage, Notice};

use super::{CODES, Port, failed, givers, opened, with, words};
use crate::AppState;
use crate::cash::{answered, counted, go, notice};
use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;

const NEEDED: Permission = Permission::EdiConnections;

/// `GET /equipe/aquisicao/edi/codigos`.
pub(super) async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let said = notice(&state, &headers, &session, CODES);
    page(&state, (&session, &port), (said, None)).await
}

/// What a person sent: a line for the whole library and one for each branch.
#[derive(Debug, Default)]
pub(super) struct Typed {
    csrf: String,
    read: String,
    /// The branch (none for the whole library), the code, and who gives it.
    lines: Vec<(Option<BranchId>, String, Option<GivenBy>)>,
}

impl Typed {
    /// The form; `None` when it is none of this page. The fields of a line follow its
    /// branch.
    fn read(fields: Vec<(String, String)>) -> Option<Self> {
        let mut typed = Self::default();
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => typed.csrf = value,
                "lido" => typed.read = value,
                "unidade" if value.is_empty() => typed.lines.push((None, String::new(), None)),
                "unidade" => {
                    let branch = BranchId(value.parse().ok()?);
                    typed.lines.push((Some(branch), String::new(), None));
                }
                "codigo" => typed.lines.last_mut()?.1 = value,
                "dado_por" => typed.lines.last_mut()?.2 = Some(GivenBy::of(&value)?),
                _ => return None,
            }
        }
        Some(typed)
    }

    /// The codes: a line left empty has none.
    fn codes(&self) -> Vec<OwnCode> {
        (self.lines.iter())
            .filter(|(_, code, _)| !code.trim().is_empty())
            .map(|(branch, code, given_by)| OwnCode {
                branch: *branch,
                code: code.clone(),
                given_by: given_by.unwrap_or(GivenBy::Ean).code().to_owned(),
            })
            .collect()
    }
}

async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    (notice, typed): (Option<Notice>, Option<Typed>),
) -> Response {
    let t = &state.inner.i18n;
    let kept = match with(port, |port| port.own_codes()).await {
        Ok(kept) => kept,
        Err(error) => return failed(&error, NEEDED),
    };
    let read = typed.as_ref().map_or_else(
        || own_codes_mark(&kept).as_str().to_owned(),
        |typed| typed.read.clone(),
    );
    let warns = typed.is_some();
    let codes = typed.map_or(kept, |typed| typed.codes());
    let names = crate::active_branch::institution_branches(state).await;
    let mut branches: Vec<(i64, String)> = names.into_iter().collect();
    branches.sort_by(|one, other| elzevir_domain::names::compare(&one.1, &other.1));
    let row = |branch: Option<BranchId>, name: String| {
        let code = codes.iter().find(|code| code.branch == branch);
        let giver = code.and_then(|code| GivenBy::of(&code.given_by));
        EdiCodeRow {
            id: branch.map_or_else(String::new, |branch| branch.0.to_string()),
            branch: name,
            code: code.map(|code| code.code.clone()).unwrap_or_default(),
            given_by: givers(t, giver.or(Some(GivenBy::Ean))),
        }
    };
    let whole = row(None, t.get("edi-whole-library"));
    let each = (branches.into_iter()).map(|(id, name)| row(Some(BranchId(id)), name));
    let rows: Vec<EdiCodeRow> = std::iter::once(whole).chain(each).collect();
    let page = EdiCodesPage {
        t,
        csrf: &session.csrf,
        notice,
        read,
        total: counted(t, "edi-own-codes-count", rows.len()),
        rows,
        warns,
    };
    answered(&page, warns)
}

/// `POST /equipe/aquisicao/edi/codigos`.
pub(super) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::read(sent) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(read) = ReadMark::sent(&typed.read) else {
        return (StatusCode::BAD_REQUEST, "no mark").into_response();
    };
    let t = &state.inner.i18n;
    let (actor, codes) = (session.identity.id, typed.codes());
    let command = EdiCommand::SetOwnCodes { codes, read };
    match with(&port, move |port| port.change_edi(actor, command)).await {
        Ok(_) => {
            let said = ok(t.get("edi-own-codes-saved"));
            go(&state, (&headers, &session), CODES, said)
        }
        Err(EdiError::Refused(refusal)) => {
            let said = Some(refused(words::said(t, &refusal)));
            page(&state, (&session, &port), (said, Some(typed))).await
        }
        Err(error) => failed(&error, NEEDED),
    }
}
