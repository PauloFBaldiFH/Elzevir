// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/copias`: the queue of the copies and the page of each one
//! (docs/specs/circulation/article-copies.md, section 3).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::interlibrary::copies::{
    CopyCommand, CopyPage, CopyQuery, CopyRow, CopyShow, CopyStep, MAX_FILES,
};
use elzevir_app::interlibrary::requests::{AskerSeen, REQUESTS_PAGE_SIZE, RequestError, RequestId};
use elzevir_domain::article_copies::CopyFormat;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::interlibrary::{Direction, RequestKind, Step, steps};
use elzevir_domain::interlibrary_notices::Reach;
use elzevir_web_templates::{
    ArticleCopiesPage, CopyAsks, CopyDeskPage, CopyDoes, CopyLine, I18n, IllComment, IllFact,
    IllTab, Notice, url_encode,
};
use serde::Deserialize;

use super::form::there;
use super::{PATH, address, failed, opened, with, words};
use crate::circulation::{ok, refused};
use crate::interlibrary::requests::{answered, branches, go, left};
use crate::interlibrary::words as shared;
use crate::patron_trail::TrailQuery;
use crate::patrons::{now, sees_patrons, shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// What the address of the queue asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    passo: String,
    q: String,
    /// Absent, the branch of the desk; empty, every one (item 21).
    unidade: Option<String>,
    pagina: Option<usize>,
}

/// `GET /equipe/circulacao/copias`.
///
/// Koha: `circ/article-requests.pl`.
pub(super) async fn queue(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let show = CopyShow::ALL
        .into_iter()
        .find(|show| words::tab(*show).0 == asked.passo);
    let typed: String = asked.q.trim().chars().take(200).collect();
    let branch = match &asked.unidade {
        Some(named) => named.parse().ok().map(BranchId),
        None => crate::active_branch::active(&state, &session).await,
    };
    let page = asked.pagina.unwrap_or(1).max(1);
    let query = CopyQuery {
        asked_by: session.identity.id,
        show,
        words: typed.clone(),
        branch,
        offset: (page - 1).saturating_mul(REQUESTS_PAGE_SIZE),
    };
    let read = match with(&port, move |port| port.copy_queue(&query)).await {
        Ok(read) => read,
        Err(error) => return failed(&error),
    };
    let t = &state.inner.i18n;
    let place = branch.map_or_else(String::new, |branch| branch.0.to_string());
    let at = |step: &str, page: usize| {
        let words = url_encode(&typed);
        format!("{PATH}?passo={step}&q={words}&unidade={place}&pagina={page}")
    };
    let mut tabs = vec![IllTab {
        url: at("", 1),
        label: t.get("ill-tab-open"),
        count: read.total(None),
        current: show.is_none(),
    }];
    tabs.extend(CopyShow::ALL.into_iter().map(|of| {
        let (step, label) = words::tab(of);
        IllTab {
            url: at(step, 1),
            label: t.get(label),
            count: read.total(Some(of)),
            current: show == Some(of),
        }
    }));
    let total = read.total(show);
    let step = show.map_or("", |show| words::tab(show).0);
    let so_far = page.saturating_mul(REQUESTS_PAGE_SIZE);
    let more = u64::try_from(so_far).is_ok_and(|so_far| so_far < total);
    let names = sees_patrons(&session);
    render(&ArticleCopiesPage {
        t,
        notice: left(&state, &headers, &session, PATH).pop(),
        tabs,
        step,
        filtered: !typed.is_empty() || branch.is_some(),
        branches: branches(&state, &session, branch, false).await,
        total: t.get_numbers("copies-total", &[("count", total)]),
        rows: read.rows.iter().map(|one| line(t, one, names)).collect(),
        previous: (page > 1).then(|| at(step, page - 1)),
        next: more.then(|| at(step, page + 1)),
        asked: typed,
    })
}

fn line(t: &I18n, row: &CopyRow, names: bool) -> CopyLine {
    let shelf = row.kept.item.as_ref().map_or("", |(_, call)| call.as_str());
    CopyLine {
        href: address(row.id),
        title: row.title.clone(),
        author: row.author.clone(),
        record: row.kept.title.clone(),
        shelf: shelf.to_owned(),
        about: words::about(t, row),
        asker: shared::asker(t, &row.asker, names),
        branch: row.branch.clone(),
        asked_on: shown(t, row.asked_on),
        state: t.get(words::state(row.state).0),
    }
}

/// What a form of the page sends.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Done {
    csrf: String,
    versao: i64,
    acao: String,
    motivo: String,
    arquivos: String,
    texto: String,
}

impl Done {
    /// The step it takes; `None` when it names none of a copy.
    fn step(&self) -> Option<CopyStep> {
        let named = Step::ALL
            .into_iter()
            .find(|step| words::step(*step).is_some_and(|(act, _)| act == self.acao))?;
        let reason = self.motivo.clone();
        Some(match named {
            Step::Approve => CopyStep::Approve,
            Step::Make => CopyStep::Make,
            Step::Deliver => CopyStep::Deliver {
                files: self.arquivos.lines().map(str::to_owned).collect(),
            },
            Step::Refuse => CopyStep::Refuse { reason },
            Step::Cancel => CopyStep::Cancel { reason },
            Step::Ask
            | Step::PartnerAccepts
            | Step::PartnerRefuses
            | Step::Receive
            | Step::SendBack
            | Step::Send
            | Step::Lose
            | Step::Reopen => return None,
        })
    }
}

/// `GET /equipe/circulacao/copias/{request}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match there(&port, &session, RequestId(number)).await {
        Ok(kept) => {
            let said = left(&state, &headers, &session, &address(kept.row.id));
            page(&state, &session, &kept, (said, Done::default()))
        }
        Err(response) => *response,
    }
}

/// The steps that fit. With no patron left, only giving it up does.
fn fitting(t: &I18n, kept: &CopyPage) -> Vec<CopyDoes> {
    let forgotten = kept.row.asker == AskerSeen::Forgotten;
    steps((Direction::Shelf, RequestKind::Copy), kept.row.state)
        .filter(|step| !forgotten || *step == Step::Cancel)
        .filter_map(|step| {
            let (act, label) = words::step(step)?;
            let asks = match step {
                Step::Refuse | Step::Cancel => CopyAsks::Reason,
                Step::Deliver if kept.row.kept.format == CopyFormat::File => CopyAsks::Files,
                _ => CopyAsks::Nothing,
            };
            Some(CopyDoes {
                act,
                label: t.get(label),
                asks,
                forward: asks != CopyAsks::Reason,
            })
        })
        .collect()
}

/// The page, with what was just done or why not, and what was typed then.
fn page(
    state: &AppState,
    session: &ActiveSession,
    kept: &CopyPage,
    (notices, typed): (Vec<Notice>, Done),
) -> Response {
    let t = &state.inner.i18n;
    let (row, url) = (&kept.row, address(kept.row.id));
    let wrong = notices.iter().any(|notice| notice.refused);
    let open = row.state.is_open();
    let steps = fitting(t, kept);
    let asks = |asked| steps.iter().any(|step: &CopyDoes| step.asks == asked);
    let unsent = [
        (CopyAsks::Reason, &typed.motivo),
        (CopyAsks::Files, &typed.arquivos),
    ]
    .into_iter()
    .filter(|(asked, _)| !asks(*asked))
    .map(|(_, text)| text.trim())
    .filter(|text| !text.is_empty())
    .collect::<Vec<_>>()
    .join("\n");
    let page = CopyDeskPage {
        t,
        csrf: &session.csrf,
        title: row.title.clone(),
        about: words::about(t, row),
        state: t.get(words::state(row.state).0),
        notices,
        change: open.then(|| format!("{url}/alterar")),
        row_version: kept.row_version,
        forgotten: open && row.asker == AskerSeen::Forgotten,
        unreached: kept.reach.filter(|_| open).and_then(|reach| {
            Some(t.get(match reach {
                Reach::Reached => return None,
                Reach::Unwanted => "ill-tell-unwanted",
                Reach::NoAddress => "ill-tell-no-address",
            }))
        }),
        steps,
        files_hint: t.get_with("copies-files-hint", "most", &MAX_FILES.to_string()),
        unsent,
        reason: typed.motivo,
        files: typed.arquivos,
        facts: facts(t, session, kept),
        made: row.kept.files.clone(),
        charges: (kept.charges.iter())
            .map(|one| {
                let said = shared::charged(t, "ill-charged", one.amount, one.owed);
                format!("{}: {said}", shown(t, one.on))
            })
            .collect(),
        patron_note: kept.patron_note.clone(),
        terms: (kept.terms.as_ref()).map(|terms| {
            (
                shared::terms_kept(t, terms.on, &terms.answer),
                terms.text.clone(),
            )
        }),
        note: kept.details.note.clone(),
        comments: (kept.comments.iter())
            .map(|one| IllComment {
                when: [Some(shown(t, one.on)), one.by.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
                text: one.text.clone(),
                told: one.told,
            })
            .collect(),
        typed_comment: typed.texto,
        url,
    };
    answered(&page, wrong)
}

fn facts(t: &I18n, session: &ActiveSession, kept: &CopyPage) -> Vec<IllFact> {
    let (row, work, names) = (&kept.row, &kept.details.work, sees_patrons(session));
    let fact = |label: &str, value: String, href: Option<String>| IllFact {
        label: t.get(label),
        value,
        href,
    };
    let to_patron = match &row.asker {
        AskerSeen::Patron { id, .. } if names => Some(format!("/equipe/leitores/{}", id.0)),
        _ => None,
    };
    let to_record =
        (row.kept.instance).map(|instance| format!("/equipe/acervo/instancia/{}", instance.0));
    let (barcode, call_number) = row.kept.item.clone().unwrap_or_default();
    let contents = row.kept.contents_only.then(|| t.get("copies-yes"));
    let all = [
        ("ill-asker", shared::asker(t, &row.asker, names), to_patron),
        ("copies-record", row.kept.title.clone(), to_record),
        ("copies-call-number", call_number, None),
        ("copies-barcode", barcode, None),
        ("ill-author", work.author.clone(), None),
        ("ill-volume", work.volume.clone(), None),
        ("ill-issue", work.issue.clone(), None),
        ("copies-date", work.year.clone(), None),
        ("ill-pages-asked", work.pages.clone(), None),
        ("copies-chapters", row.kept.chapters.clone(), None),
        ("copies-contents", contents.unwrap_or_default(), None),
        ("ill-number", work.number.clone(), None),
        ("ill-branch-pickup", row.branch.clone(), None),
        ("ill-asked-on", shown(t, row.asked_on), None),
        (
            "ill-finished-on",
            kept.finished_on.map_or_else(String::new, |on| shown(t, on)),
            None,
        ),
        ("ill-reason", kept.reason.clone(), None),
    ];
    all.into_iter()
        .filter(|(_, value, _)| !value.is_empty())
        .map(|(label, value, href)| fact(label, value, href))
        .collect()
}

/// `POST /equipe/circulacao/copias/{request}` (items 15 to 18).
pub(super) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(done): Form<Done>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &done.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let request = RequestId(number);
    // One of a branch where the account does not work is not there for it.
    if let Err(response) = there(&port, &session, request).await {
        return *response;
    }
    let (t, actor) = (&state.inner.i18n, session.identity.id);
    let (command, said) = if done.acao == "comentar" {
        let command = CopyCommand::Comment {
            request,
            text: done.texto.clone(),
            on: today(&state),
        };
        (command, "ill-commented")
    } else {
        let Some(step) = done.step() else {
            return (StatusCode::BAD_REQUEST, "no such step").into_response();
        };
        let said = match step {
            CopyStep::Approve => "copies-was-approved",
            CopyStep::Make => "copies-was-made",
            CopyStep::Deliver { .. } => "copies-was-delivered",
            CopyStep::Refuse { .. } | CopyStep::Cancel { .. } => "copies-was-ended",
        };
        let command = CopyCommand::Take {
            request,
            row_version: done.versao,
            step,
            at: now(&state),
        };
        (command, said)
    };
    match with(&port, move |port| port.write_copy(Some(actor), command)).await {
        Ok(_) => {
            let said = vec![ok(t.get(said))];
            go(&state, (&headers, &session), &address(request), said)
        }
        Err(RequestError::Refused(why)) => {
            let said = vec![refused(words::refusal(t, &why))];
            match there(&port, &session, request).await {
                Ok(kept) => page(&state, &session, &kept, (said, done)),
                Err(response) => *response,
            }
        }
        Err(error) => failed(&error),
    }
}

/// `GET /equipe/circulacao/copias/{request}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match there(&port, &session, RequestId(number)).await {
        Ok(_) => crate::entity_trail::of_copy(&state, &headers, number, &query).await,
        Err(response) => *response,
    }
}
