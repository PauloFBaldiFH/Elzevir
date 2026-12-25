// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff help accepts a topic. Only a separate explicit request supplies search text.

use crate::{
    AppState, editing::CSRF_HEADER, facets, security::tokens_match, staff::current_session,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use elzevir_app::advanced_search::{Mode, Operator};
use elzevir_app::contextual_help::{CallNumberStep, DepositStep, ReportStep, Topic};
use elzevir_app::staff::StaffIdentity;
use serde_json::{Value, json};
use std::sync::Arc;

/// Every topic, by the name the page asks for it with.
const NAMED: [(&str, Topic); 19] = [
    ("search", Topic::Search),
    ("advanced", Topic::Advanced),
    ("photos", Topic::Photos),
    ("daily", Topic::Daily),
    ("settings", Topic::Settings),
    (
        "report-request",
        Topic::CirculationReport(ReportStep::Request),
    ),
    (
        "report-editor",
        Topic::CirculationReport(ReportStep::Editor),
    ),
    (
        "report-preview",
        Topic::CirculationReport(ReportStep::Preview),
    ),
    ("deposit", Topic::Deposit(DepositStep::Publication)),
    ("deposit-file", Topic::Deposit(DepositStep::File)),
    ("deposit-version", Topic::Deposit(DepositStep::Version)),
    (
        "deposit-collection",
        Topic::Deposit(DepositStep::Collection),
    ),
    ("call-profiles", Topic::CallNumber(CallNumberStep::Profiles)),
    ("call-tables", Topic::CallNumber(CallNumberStep::Tables)),
    ("call-generate", Topic::CallNumber(CallNumberStep::Generate)),
    ("call-check", Topic::CallNumber(CallNumberStep::Check)),
    ("call-batch", Topic::CallNumber(CallNumberStep::Batch)),
    ("call-labels", Topic::CallNumber(CallNumberStep::Labels)),
    ("other", Topic::Other),
];

pub(crate) async fn help(
    State(state): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        procedure(&state, &headers, &name).await,
    )
}

async fn authorize(state: &AppState, headers: &HeaderMap, name: &str) -> Result<Topic, StatusCode> {
    let session = current_session(state, headers).ok_or(StatusCode::UNAUTHORIZED)?;
    let token = headers
        .get(CSRF_HEADER)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    if !tokens_match(&session.csrf, token) {
        return Err(StatusCode::FORBIDDEN);
    }
    let (_, topic) = *NAMED
        .iter()
        .find(|(known, _)| *known == name)
        .ok_or(StatusCode::NOT_FOUND)?;
    let directory = Arc::clone(&state.inner.staff);
    let operator = session.identity.clone();
    let allowed = tokio::task::spawn_blocking(move || {
        directory
            .by_login(&operator.login)
            .map(|account| account.is_some_and(|account| topic.allowed(&operator, &account)))
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if !allowed {
        return Err(StatusCode::FORBIDDEN);
    }
    if matches!(topic, Topic::CirculationReport(_)) {
        crate::report_studio::require_assigned_branch(state, session.identity.id).await?;
    }
    // Logout or a profile edit can race either lookup.
    let current = current_session(state, headers).ok_or(StatusCode::UNAUTHORIZED)?;
    if current.identity != session.identity || !tokens_match(&current.csrf, token) {
        return Err(StatusCode::FORBIDDEN);
    }

    Ok(topic)
}

/// A local procedure, by its Fluent keys.
#[derive(Clone, Copy)]
pub(crate) struct Procedure {
    /// What to do.
    pub(crate) text: &'static str,
    /// The name of the place where it is done.
    pub(crate) label: &'static str,
    pub(crate) href: &'static str,
}

const fn call_number(step: CallNumberStep) -> Procedure {
    let (text, label, href) = match step {
        CallNumberStep::Profiles => (
            "help-call-profiles",
            "tool-catalog-settings",
            "/equipe/admin/catalogo#call-profiles",
        ),
        CallNumberStep::Tables => (
            "help-call-tables",
            "tool-catalog-settings",
            "/equipe/admin/catalogo#table-preview",
        ),
        CallNumberStep::Generate => ("help-call-generate", "staff-home-catalog", "/equipe/acervo"),
        CallNumberStep::Check => ("help-call-check", "items-found", facets::STAFF_ITEMS),
        CallNumberStep::Batch => (
            "help-call-batch",
            "call-batches-title",
            crate::call_batches::LIST,
        ),
        CallNumberStep::Labels => (
            "help-call-labels",
            "spine-labels-title",
            "/equipe/etiquetas/trocar",
        ),
    };
    Procedure { text, label, href }
}

const fn written(topic: Topic) -> Procedure {
    const ADVANCED: &str = "/equipe/acervo?advanced=1";
    const GUIDED: &str = "/equipe/relatorios/estudio/assistente";
    let (text, label, href) = match topic {
        Topic::Search => ("help-search", "bar-advanced", ADVANCED),
        Topic::Advanced => ("help-advanced", "bar-advanced", ADVANCED),
        Topic::Photos => ("help-photos", "staff-home-catalog", "/equipe/acervo"),
        Topic::Daily => ("help-daily", "staff-home-catalog", "/equipe/acervo"),
        Topic::Settings => ("help-settings", "ai-center-title", "/equipe/admin/ia"),
        Topic::CirculationReport(ReportStep::Request) => (
            "help-report-request",
            "studio-circulation-editor",
            "/equipe/relatorios/estudio/modelo?template=circulation",
        ),
        Topic::CirculationReport(ReportStep::Editor) => {
            ("help-report-editor", "studio-guided", GUIDED)
        }
        Topic::CirculationReport(ReportStep::Preview) => {
            ("help-report-preview", "studio-guided", GUIDED)
        }
        Topic::Deposit(step) => {
            let text = match step {
                DepositStep::Publication => "help-deposit",
                DepositStep::File => "help-deposit-file",
                DepositStep::Version => "help-deposit-version",
                DepositStep::Collection => "help-deposit-collection",
            };
            (text, "bar-scope-repositories", "/equipe/repositorio")
        }
        Topic::CallNumber(step) => return call_number(step),
        Topic::Other => ("help-other", "staff-home-title", "/equipe"),
    };
    Procedure { text, label, href }
}

/// Whether what `topic` explains is in use on this server.
fn in_use(state: &AppState, topic: Topic) -> bool {
    match topic {
        Topic::Photos | Topic::Daily => state.photos.is_open(),
        Topic::Settings => state.capture_settings.is_some(),
        Topic::Deposit(_) => state.modules.repository_desk().is_some(),
        Topic::CallNumber(CallNumberStep::Profiles | CallNumberStep::Tables) => {
            state.catalog_settings.is_some()
        }
        Topic::CallNumber(CallNumberStep::Check) => state.items_found.is_some(),
        Topic::CallNumber(CallNumberStep::Batch | CallNumberStep::Labels) => {
            state.batches.call_numbers.is_some()
        }
        Topic::Search
        | Topic::Advanced
        | Topic::CirculationReport(_)
        | Topic::CallNumber(CallNumberStep::Generate)
        | Topic::Other => true,
    }
}

/// The procedures that `operator` may read now, from a blocking context. Whatever cannot be
/// checked is left out.
pub(crate) fn procedures(state: &AppState, operator: &StaffIdentity) -> Vec<Procedure> {
    let Ok(Some(account)) = state.inner.staff.by_login(&operator.login) else {
        return Vec::new();
    };
    let at_a_branch = || {
        let branches = state
            .reports
            .as_ref()
            .and_then(|reports| reports.circulation_branches(operator.id).ok());
        branches.is_some_and(|branches| !branches.is_empty())
    };
    let topics = NAMED.iter().map(|(_, topic)| *topic);
    topics
        .filter(|topic| *topic != Topic::Other)
        .filter(|topic| in_use(state, *topic) && topic.allowed(operator, &account))
        .filter(|topic| !matches!(topic, Topic::CirculationReport(_)) || at_a_branch())
        .map(written)
        .collect()
}

async fn procedure(
    state: &AppState,
    headers: &HeaderMap,
    name: &str,
) -> Result<Json<Value>, StatusCode> {
    let topic = authorize(state, headers, name).await?;
    if !in_use(state, topic) {
        return Err(StatusCode::NOT_FOUND);
    }
    let Procedure { text, label, href } = written(topic);
    let t = &state.inner.i18n;
    let mut reply = serde_json::Map::new();
    reply.insert("text".into(), json!(t.get(text)));
    reply.insert("label".into(), json!(t.get(label)));
    reply.insert("href".into(), json!(href));
    if matches!(topic, Topic::Search | Topic::Advanced) {
        let waiting = json!({
            "filters": t.get("guided-preparing"),
            "clues": t.get("guided-searching"),
            "stop": t.get("guided-stop"),
            "stopped": t.get("guided-stopped"),
        });
        reply.insert("waiting".into(), waiting);
    }
    Ok(Json(Value::Object(reply)))
}

/// Produces a public catalog link without executing the search or calling a provider.
pub(crate) async fn discovery(
    State(state): State<AppState>,
    headers: HeaderMap,
    text: String,
) -> impl IntoResponse {
    let result = authorize(&state, &headers, "search")
        .await
        .and_then(|_| preview(&state, &text));
    ([(header::CACHE_CONTROL, "no-store")], result)
}

fn preview(state: &AppState, text: &str) -> Result<Json<Value>, StatusCode> {
    let plan = elzevir_app::discovery::interpret(text).ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    let asked = facets::Asked {
        path: facets::OPAC_SEARCH,
        query: &plan.rows.first.text,
        rows: &plan.rows,
        filters: &[],
        years: plan.years,
        acquired: None,
        incomplete: None,
        sort: None,
    };
    let t = &state.inner.i18n;
    let mut filters: Vec<_> = std::iter::once(&plan.rows.first)
        .chain(&plan.rows.later)
        .map(|row| {
            let field = t.get(facets::field_key(row.field));
            let label = if row.mode == Mode::All {
                field
            } else {
                let mode = t.get(crate::advanced_panel::mode_key(row.mode));
                format!("{field} ({mode})")
            };
            let label = match row.operator {
                Operator::And => label,
                Operator::Not => t.get_with("search-row-not", "text", &label),
                Operator::Or => t.get_with("search-row-or", "text", &label),
            };
            (label, row.text.clone())
        })
        .collect();
    if let Some(years) = plan.years {
        filters.push((t.get("facet-year"), facets::years_label(years, t)));
    }
    Ok(Json(
        json!({ "filters": filters, "href": format!("{}&advanced=1", asked.url()) }),
    ))
}

/// Search only when the operator explicitly chose the remembered-words mode.
pub(crate) async fn clues(
    State(state): State<AppState>,
    headers: HeaderMap,
    text: String,
) -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        matches_for(&state, &headers, text).await,
    )
}

async fn matches_for(
    state: &AppState,
    headers: &HeaderMap,
    text: String,
) -> Result<(StatusCode, Json<Value>), StatusCode> {
    use elzevir_app::discovery::clues::{ClueError, ClueProblem, candidates};
    authorize(state, headers, "search").await?;
    let ports = state.inner.opac.clone();
    let (result, text) = tokio::task::spawn_blocking(move || {
        (candidates(&*ports.index, &*ports.catalog, &text), text)
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    authorize(state, headers, "search").await?;
    let t = &state.inner.i18n;
    let found = match result {
        Ok(found) => found,
        Err(ClueError::Unsupported(problem)) => {
            let key = match problem {
                ClueProblem::RequestLength => "guided-invalid",
                ClueProblem::Empty => "guided-missing-word",
                ClueProblem::Conjunction => "guided-conjunction",
                ClueProblem::Alternative => "guided-alternative",
                ClueProblem::Operator => "guided-operator",
                ClueProblem::NonLetters => "guided-letters",
                ClueProblem::WordLength => "guided-word-length",
                ClueProblem::WordCount => "guided-word-count",
            };
            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"message": t.get(key)})),
            ));
        }
        Err(ClueError::Search(_) | ClueError::Catalog(_)) => {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
    };
    let question = (found.len() > 1).then(|| t.get("guided-question"));
    let choices = choices(t, &found, &text);
    Ok((
        StatusCode::OK,
        Json(json!({"candidates": choices, "question": question})),
    ))
}

fn choices(
    t: &elzevir_web_templates::I18n,
    found: &[elzevir_app::discovery::clues::Candidate],
    text: &str,
) -> Vec<Value> {
    use elzevir_app::discovery::clues::Field;
    found
        .iter()
        .map(|candidate| {
            let refinement = candidate.refinement(text, found).map(
                |word| json!({"word": word, "label": t.get_with("guided-add-word", "word", word)}),
            );
            let evidence: Vec<_> = candidate
                .evidence
                .iter()
                .map(|(field, word)| {
                    let key = match field {
                        Field::Title => "search-field-title",
                        Field::Contributor => "search-field-author",
                        Field::Subject => "search-field-subject",
                        Field::Summary => "opac-record-summary",
                    };
                    (t.get(key), word)
                })
                .collect();
            json!({
                "work": candidate.work.0.to_string(),
                "title": candidate.title,
                "contributor": candidate.contributor,
                "href": format!("/record/{}", candidate.instance.0),
                "evidence": evidence,
                "refinement": refinement,
            })
        })
        .collect()
}
