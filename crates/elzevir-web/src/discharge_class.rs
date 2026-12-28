// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/leitores/quitacoes/turma`: the statements of a class, with a preview, their page
//! and the reversal of the whole (docs/specs/circulation/discharge.md, items 24 to 24d).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::discharge_classes::{
    ClassObstacle, ClassPage, ClassPatron, ClassPreview, ClassRow, issue_all, reverse_all,
};
use elzevir_app::discharges::Discharges;
use elzevir_app::loans::LoanDesk;
use elzevir_app::patron_batches::{BatchId, Choice, SAMPLE, checked_choice, typed_cards};
use elzevir_app::staff::Permission;
use elzevir_domain::discharge::DischargeKind;
use elzevir_web_templates::{
    DischargeClassLine, DischargeClassPatron, DischargeClassPreview, DischargeClassStatement, I18n,
    Notice, StaffDischargeClass, StaffDischargeClassNew,
};
use serde::Deserialize;

use crate::circulation::{now, refused};
use crate::discharge_requests::obstacle_text;
use crate::discharges::{kind_key, refusal_text};
use crate::patron_batches::{PageQuery, about, around, count};
use crate::patron_sight::Elsewhere;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page of the classes.
pub(crate) const PATH: &str = "/equipe/leitores/quitacoes/turma";

/// Most numbers shown back as "not found"; the rest is a count.
const NOT_FOUND_SHOWN: usize = 100;

/// The routes of the classes.
pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route(PATH, get(new).post(issue))
        .route("/equipe/leitores/quitacoes/turma/{id}", get(class))
        .route(
            "/equipe/leitores/quitacoes/turma/{id}/estorno",
            post(reverse),
        )
}

struct Desk {
    session: ActiveSession,
    loans: Arc<dyn LoanDesk>,
    discharges: Arc<dyn Discharges>,
}

/// The desk, for whoever issues statements.
fn open(state: &AppState, headers: &HeaderMap) -> Result<Desk, Box<Response>> {
    let (session, _, loans) = crate::circulation::open(state, headers)?;
    if !session.identity.can(Permission::IssueDischarges) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::IssueDischarges,
        ])));
    }
    let Some(discharges) = state.loan_words.discharges.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok(Desk {
        session,
        loans,
        discharges,
    })
}

/// Runs a reading or a writing of the store away from the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Response> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE.into_response())
}

/// The form of a class, as sent.
#[derive(Default, Deserialize)]
struct ClassForm {
    csrf: String,
    #[serde(default)]
    cards: String,
    #[serde(default)]
    kind: String,
    leaving: Option<String>,
    /// How many the preview said, sent by its button.
    seen: Option<usize>,
}

/// What came of a form.
#[derive(Default)]
struct Outcome {
    status: StatusCode,
    refused: Vec<String>,
    preview: Option<ClassPreview>,
}

impl Outcome {
    fn refused(status: StatusCode, refused: Vec<String>) -> Self {
        Self {
            status,
            refused,
            preview: None,
        }
    }
}

/// `GET /equipe/leitores/quitacoes/turma?pagina=`.
async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let form = ClassForm::default();
    new_page(&state, &desk, form, query.page(), Outcome::default()).await
}

async fn new_page(
    state: &AppState,
    desk: &Desk,
    form: ClassForm,
    page: usize,
    outcome: Outcome,
) -> Response {
    let discharges = Arc::clone(&desk.discharges);
    let (classes, total) = match blocking(move || discharges.classes(page)).await {
        Ok(Ok(found)) => found,
        Ok(Err(_)) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let closing = form.kind == DischargeKind::Closing.as_str();
    let (previous_url, next_url) = around(PATH, page, total);
    let mut response = render(&StaffDischargeClassNew {
        t,
        csrf: &desk.session.csrf,
        cards: form.cards,
        closing,
        leaving: form.leaving.is_some(),
        refused: outcome.refused,
        preview: outcome.preview.map(|found| preview(t, found, closing)),
        classes: classes.iter().map(|row| line(state, row)).collect(),
        total,
        previous_url,
        next_url,
    });
    *response.status_mut() = outcome.status;
    response
}

/// `POST /equipe/leitores/quitacoes/turma`: the preview, or the statements when the button
/// of the preview sends the number it said (items 24a and 24b).
async fn issue(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ClassForm>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    if !tokens_match(&desk.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let offered = match crate::policy_in_force::read(&state).await {
        Ok(policy) => policy.use_discharge().value,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let kind = DischargeKind::from_name(&form.kind).unwrap_or(DischargeKind::OnDate);
    let why_not = if !offered {
        Some(t.get("discharges-not-offered"))
    } else if kind == DischargeKind::Closing && form.leaving.is_none() {
        Some(t.get("discharge-class-unconfirmed"))
    } else {
        None
    };
    let refuse = |text| Outcome::refused(StatusCode::UNPROCESSABLE_ENTITY, vec![text]);
    if let Some(text) = why_not {
        return new_page(&state, &desk, form, 1, refuse(text)).await;
    }
    let cards = match checked_choice(Choice::Cards(typed_cards(&form.cards))) {
        Ok(Choice::Cards(cards)) => cards,
        Ok(_) => Vec::new(),
        Err(refusal) => {
            let text = list_refused(t, refusal);
            return new_page(&state, &desk, form, 1, refuse(text)).await;
        }
    };
    let discharges = Arc::clone(&desk.discharges);
    let actor = desk.session.identity.id;
    let found = match blocking(move || discharges.class_preview(actor, &cards)).await {
        Ok(Ok(found)) => found,
        Ok(Err(_)) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => return response,
    };
    let can = found.can.len();
    if form.seen != Some(can) || can == 0 {
        let moved = form.seen.map(|seen| {
            t.get_numbers(
                "discharge-class-moved",
                &[("seen", count(seen)), ("now", count(can))],
            )
        });
        let outcome = Outcome {
            status: if moved.is_some() {
                StatusCode::CONFLICT
            } else {
                StatusCode::OK
            },
            refused: moved.into_iter().collect(),
            preview: Some(found),
        };
        return new_page(&state, &desk, form, 1, outcome).await;
    }
    let Some(branch) = crate::active_branch::active(&state, &desk.session).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let (writer, actor, at) = (
        Arc::clone(&desk.loans),
        desk.session.identity.id,
        now(&state),
    );
    let sent = blocking(move || issue_all(&*writer, actor, kind, &found, (branch, &at))).await;
    match sent {
        Ok(Ok(Some(class))) => Redirect::to(&format!("{PATH}/{}?feito=1", class.0)).into_response(),
        Ok(Ok(None)) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Ok(Err(error)) => {
            // The slices that ended stay, and the list says how many (item 24c).
            let mut lines = why(t, &error);
            lines.push(t.get("discharge-class-stopped"));
            let status = match error {
                CirculationDeskError::Refused(_) => StatusCode::CONFLICT,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            };
            new_page(&state, &desk, form, 1, Outcome::refused(status, lines)).await
        }
        Err(response) => response,
    }
}

/// A list that cannot be read, without the way out by a filter, which this page has not.
fn list_refused(t: &I18n, refusal: elzevir_app::patron_batches::ChoiceRefusal) -> String {
    use elzevir_app::patron_batches::{ChoiceRefusal, MAX_LIST};
    match refusal {
        ChoiceRefusal::Empty => t.get("discharge-class-empty"),
        ChoiceRefusal::ListTooLong(typed) | ChoiceRefusal::TooMany(typed) => t.get_numbers(
            "discharge-class-long",
            &[("count", count(typed)), ("limit", count(MAX_LIST))],
        ),
    }
}

/// What stopped a class, in words.
fn why(t: &I18n, error: &CirculationDeskError) -> Vec<String> {
    match error {
        CirculationDeskError::Refused(refusal) => (refusal_text(t, refusal).into_iter())
            .map(|notice| notice.text)
            .collect(),
        CirculationDeskError::Busy => vec![t.get("circulation-busy")],
        CirculationDeskError::Unavailable(_) => Vec::new(),
    }
}

fn preview(t: &I18n, found: ClassPreview, closing: bool) -> DischargeClassPreview {
    let can = found.can.len();
    let mut counts = vec![t.get_numbers("discharge-class-count", &[("count", count(can))])];
    if closing && can > 0 {
        counts.push(t.get("discharge-class-closes"));
        if found.holds > 0 {
            counts.push(t.get_numbers("discharge-class-holds", &[("count", count(found.holds))]));
        }
    }
    if !found.cannot.is_empty() {
        counts.push(t.get_numbers(
            "discharge-class-cannot",
            &[("count", count(found.cannot.len()))],
        ));
    }
    let unknown = found.not_found.len();
    if unknown > NOT_FOUND_SHOWN {
        counts.push(t.get_numbers("patron-batch-unknown", &[("count", count(unknown))]));
    }
    // The preview takes only patrons the account sees.
    let everybody = Elsewhere::default();
    DischargeClassPreview {
        can,
        counts,
        shown: (can > SAMPLE).then(|| {
            t.get_numbers(
                "patron-batch-shown",
                &[("shown", count(SAMPLE)), ("total", count(can))],
            )
        }),
        sample: (found.can.into_iter().take(SAMPLE))
            .map(|patron| person(&everybody, patron, String::new()))
            .collect(),
        cannot: left(t, &everybody, found.cannot),
        not_found: found.not_found.into_iter().take(NOT_FOUND_SHOWN).collect(),
    }
}

fn person(elsewhere: &Elsewhere, patron: ClassPatron, reason: String) -> DischargeClassPatron {
    let id = patron.patron;
    let url = format!("{}/quitacao", crate::after_post::record_page(id));
    let (name, url) = elsewhere.person(id, patron.name, url);
    DischargeClassPatron {
        cardnumber: elsewhere.card(id, patron.cardnumber),
        reason: if url.is_some() { reason } else { String::new() },
        name,
        url,
    }
}

fn left(
    t: &I18n,
    elsewhere: &Elsewhere,
    patrons: Vec<(ClassPatron, ClassObstacle)>,
) -> Vec<DischargeClassPatron> {
    patrons
        .into_iter()
        .map(|(patron, obstacle)| {
            let reason = match obstacle {
                ClassObstacle::Closed => t.get("discharge-class-closed-before"),
                ClassObstacle::Stopped(obstacles) => (obstacles.into_iter())
                    .map(|obstacle| obstacle_text(t, obstacle))
                    .collect::<Vec<_>>()
                    .join(" · "),
            };
            person(elsewhere, patron, reason)
        })
        .collect()
}

fn line(state: &AppState, row: &ClassRow) -> DischargeClassLine {
    let t = &state.inner.i18n;
    let key = match (row.reversed.is_some(), row.finished) {
        (true, _) => "discharge-class-state-reversed",
        (false, true) => "discharge-class-state-done",
        (false, false) => "discharge-class-state-stopped",
    };
    DischargeClassLine {
        id: row.id.0,
        kind: t.get(kind_key(row.kind)),
        about: about(state, row.started_at, row.author.as_ref()),
        state: t.get_numbers(key, &[("issued", row.issued), ("asked", row.asked)]),
    }
}

/// `GET /equipe/leitores/quitacoes/turma/{id}` (item 24c).
async fn class(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<PageQuery>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let done = match query.feito {
        Some(1) => Some("discharge-class-done"),
        Some(2) => Some("discharge-class-reversed-now"),
        _ => None,
    };
    let notice = done.map(|key| Notice {
        refused: false,
        text: state.inner.i18n.get(key),
    });
    class_page(&state, &desk, (id, query.page()), notice, None).await
}

async fn class_page(
    state: &AppState,
    desk: &Desk,
    (id, page): (i64, usize),
    notice: Option<Notice>,
    typed: Option<String>,
) -> Response {
    let discharges = Arc::clone(&desk.discharges);
    let found = match blocking(move || discharges.class(BatchId(id), page)).await {
        Ok(Ok(Some(found))) => found,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(_)) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => return response,
    };
    let ClassPage {
        class,
        statements,
        total,
        standing,
        left_out,
    } = found;
    let named = (statements.iter().map(|statement| &statement.patron))
        .chain(left_out.iter().map(|(patron, _)| patron))
        .map(|patron| patron.patron)
        .collect();
    let elsewhere = match Elsewhere::among(state, &desk.session, named).await {
        Ok(elsewhere) => elsewhere,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let (previous_url, next_url) = around(&format!("{PATH}/{id}"), page, total);
    let reverses = desk.session.identity.can(Permission::ReverseDischarges);
    let prints = state.printer.is_some();
    let status = match &notice {
        Some(notice) if notice.refused => StatusCode::CONFLICT,
        _ => StatusCode::OK,
    };
    let mut response = render(&StaffDischargeClass {
        t,
        csrf: &desk.session.csrf,
        class: line(state, &class),
        notice,
        reversed: class.reversed.as_ref().map(|(at, who)| {
            t.get_with(
                "discharge-class-reversed",
                "about",
                &about(state, *at, who.as_ref()),
            )
        }),
        to_reverse: if reverses { standing } else { 0 },
        closing: class.kind == DischargeKind::Closing,
        typed,
        statements: statements
            .into_iter()
            .map(|statement| {
                let patron = person(&elsewhere, statement.patron, String::new());
                DischargeClassStatement {
                    paper: (patron.url.as_ref())
                        .filter(|_| prints && !statement.reversed)
                        .map(|url| format!("{url}/{}/declaracao", statement.discharge.0)),
                    patron,
                    reversed: statement.reversed,
                }
            })
            .collect(),
        total,
        left_out: left(t, &elsewhere, left_out),
        previous_url,
        next_url,
    });
    *response.status_mut() = status;
    response
}

/// The form of the reversal.
#[derive(Deserialize)]
struct ReverseForm {
    csrf: String,
    #[serde(default)]
    reason: String,
}

/// `POST /equipe/leitores/quitacoes/turma/{id}/estorno` (item 24d).
async fn reverse(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<ReverseForm>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    if !desk.session.identity.can(Permission::ReverseDischarges) {
        return crate::refusal::lacks(&[Permission::ReverseDischarges]);
    }
    if !tokens_match(&desk.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(branch) = crate::active_branch::active(&state, &desk.session).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let (writer, actor, at) = (
        Arc::clone(&desk.loans),
        desk.session.identity.id,
        now(&state),
    );
    let reason = form.reason.clone();
    let sent =
        blocking(move || reverse_all(&*writer, actor, BatchId(id), &reason, (branch, &at))).await;
    match sent {
        Ok(Ok(())) => Redirect::to(&format!("{PATH}/{id}?feito=2")).into_response(),
        Ok(Err(CirculationDeskError::Unavailable(_))) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
        Ok(Err(error)) => {
            let notice = refused(why(&state.inner.i18n, &error).join(" "));
            class_page(&state, &desk, (id, 1), Some(notice), Some(form.reason)).await
        }
        Err(response) => response,
    }
}
