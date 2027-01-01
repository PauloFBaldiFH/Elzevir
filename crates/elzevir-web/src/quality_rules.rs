// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library expects of a record, under Administration
//! (docs/specs/catalog/quality-rules.md, items 11 to 15).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::koha_left_behind::RequiredFields;
use elzevir_app::quality_rules::{
    QualityRules, QualityRulesError, QualityRulesRefusal, QualityRulesStore,
};
use elzevir_app::staff::Permission;
use elzevir_data::bibframe;
use elzevir_domain::quality::QualityRule;
use elzevir_domain::statement::EntityKind;
use elzevir_web_templates::{
    I18n, QualityEntity, QualityGroup, QualityOption, QualityRulesPage, QualitySuggestion,
};
use serde::Deserialize;

use crate::form_sections::expected_sections;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of the page.
pub(crate) const PAGE: &str = "/equipe/admin/qualidade";

/// The entities rules are about: how a rule names each, and its heading.
const ENTITIES: [(EntityKind, &str, &str); 3] = [
    (EntityKind::Work, "obra", "quality-rules-of-work"),
    (
        EntityKind::Instance,
        "instancia",
        "quality-rules-of-instance",
    ),
    (EntityKind::Item, "exemplar", "quality-rules-of-item"),
];

/// Whether the operator changes the rules.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.quality_rules.is_some() && session.identity.can(Permission::CatalogPolicy)
}

/// The signed-in operator and the rules, or the answer that ends the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn QualityRulesStore>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(store) = state.quality_rules.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::CatalogPolicy) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::CatalogPolicy,
        ])));
    }
    Ok((session, store))
}

/// The value a rule is posted with, such as `obra:subject`.
pub(crate) fn posted(rule: &QualityRule) -> String {
    let entity = ENTITIES
        .iter()
        .find(|(entity, _, _)| *entity == rule.entity())
        .map_or("", |(_, name, _)| name);
    format!("{entity}:{}", rule.property())
}

/// The rule of a posted value.
pub(crate) fn rule_of(posted: &str) -> Option<QualityRule> {
    let (name, property) = posted.split_once(':')?;
    let (entity, _, _) = ENTITIES.iter().find(|(_, entity, _)| *entity == name)?;
    QualityRule::new(*entity, property).ok()
}

/// The property as the record form calls it.
pub(crate) fn label(t: &I18n, rule: &QualityRule) -> String {
    property_label(t, rule.property())
}

/// A property of the ontology, or a part of the publication, as the record form calls it.
pub(crate) fn property_label(t: &I18n, property: &str) -> String {
    match property {
        "provisionActivity.place" => t.get("staff-fields-place"),
        "provisionActivity.agent" => t.get("staff-fields-publisher"),
        "provisionActivity.date" => t.get("staff-fields-date"),
        name => t.ontology(
            name,
            bibframe::property(name).map_or(name, |property| property.label),
        ),
    }
}

fn count_text(t: &I18n, key: &str, count: u64) -> String {
    t.get_numbers(key, &[("count", count)])
}

/// The form, drawn over one set of marks and the counts known of them.
fn entities(
    t: &I18n,
    marked: &BTreeSet<QualityRule>,
    in_force: &BTreeSet<QualityRule>,
    missing: &BTreeMap<QualityRule, u64>,
) -> Vec<QualityEntity> {
    let option = |rule: QualityRule| QualityOption {
        value: posted(&rule),
        label: label(t, &rule),
        missing: missing
            .get(&rule)
            .map(|count| count_text(t, "quality-rules-missing", *count)),
        records: in_force
            .contains(&rule)
            .then(|| crate::incomplete::listing_url(&rule)),
        checked: marked.contains(&rule),
    };
    ENTITIES
        .iter()
        .map(|(entity, _, heading)| QualityEntity {
            name: t.get(heading),
            groups: expected_sections(*entity)
                .into_iter()
                .map(|(section, rules)| {
                    let options: Vec<_> = rules.into_iter().map(option).collect();
                    let checked = options.iter().filter(|option| option.checked).count();
                    QualityGroup {
                        name: t.get(section),
                        marked: (checked > 0).then(|| {
                            let count = u64::try_from(checked).unwrap_or(u64::MAX);
                            count_text(t, "quality-rules-marked", count)
                        }),
                        options,
                    }
                })
                .collect(),
        })
        .collect()
}

/// What the Koha the library came from required of a record, as rules (item 30): read from
/// the latest report before the switch.
async fn koha_required(state: &AppState) -> RequiredFields {
    let Some(previews) = state.switch_previews.clone() else {
        return RequiredFields::default();
    };
    match tokio::task::spawn_blocking(move || previews.latest_switch_preview()).await {
        Ok(Ok(Some(recorded))) => recorded.preview.left_behind.required_fields(),
        // A suggestion is no part of the rules: without its report the page works the same.
        _ => RequiredFields::default(),
    }
}

/// The suggestion, while some of it is not in force (item 31).
fn suggestion(
    t: &I18n,
    required: &RequiredFields,
    in_force: &BTreeSet<QualityRule>,
    marked: &BTreeSet<QualityRule>,
) -> Option<QualitySuggestion> {
    let pending: Vec<_> = required.rules.difference(in_force).collect();
    if pending.is_empty() {
        return None;
    }
    let of_entity = |(entity, _, heading): &(EntityKind, &str, &str)| {
        let rules = pending.iter().filter(|rule| rule.entity() == *entity);
        let names: Vec<_> = rules.map(|rule| label(t, rule)).collect();
        let heading = t.get(heading);
        (!names.is_empty()).then(|| {
            t.get_texts(
                "quality-suggested-group",
                &[("entity", &heading), ("names", &names.join(", "))],
            )
        })
    };
    let without: Vec<_> = required.without_rule.iter().map(String::as_str).collect();
    Some(QualitySuggestion {
        groups: ENTITIES.iter().filter_map(of_entity).collect(),
        mark_url: pending
            .iter()
            .any(|rule| !marked.contains(*rule))
            .then(|| format!("{PAGE}?sugestao=koha")),
        without_rule: (!without.is_empty())
            .then(|| t.get_with("quality-suggested-without", "fields", &without.join(", "))),
    })
}

/// A save, as a line of the History (item 15).
pub(crate) fn said(t: &I18n, rules: usize) -> String {
    count_text(
        t,
        "trail-quality-rules-save",
        u64::try_from(rules).unwrap_or(u64::MAX),
    )
}

/// What the form holds and the page says above it, when it answers a post.
#[derive(Default)]
struct Answer {
    marked: Option<BTreeSet<QualityRule>>,
    /// How many records would miss each marked property, by the preview.
    counted: Option<BTreeMap<QualityRule, u64>>,
    preview: Option<String>,
    notice: Option<String>,
    refused: Option<String>,
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    rules: &QualityRules,
    required: &RequiredFields,
    answer: Answer,
) -> Response {
    let t = &state.inner.i18n;
    let saved: BTreeSet<_> = rules.rules.iter().map(|kept| kept.rule.clone()).collect();
    let marked = answer.marked.unwrap_or_else(|| saved.clone());
    let missing = answer.counted.unwrap_or_else(|| {
        let kept = rules.rules.iter();
        kept.map(|kept| (kept.rule.clone(), kept.missing)).collect()
    });
    let status = if answer.refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&QualityRulesPage {
        t,
        csrf: &session.csrf,
        row_version: rules.row_version,
        now: if saved.is_empty() {
            t.get("quality-rules-now-none")
        } else {
            count_text(t, "quality-rules-now", rules.incomplete)
        },
        measuring: rules.rules.iter().any(|kept| !kept.measured),
        entities: entities(t, &marked, &saved, &missing),
        suggestion: suggestion(t, required, &saved, &marked),
        preview: answer.preview,
        unsaved: marked != saved,
        notice: answer.notice,
        refused: answer.refused,
    });
    (status, body).into_response()
}

/// The rules that the library has for every record. What only a record template asks for is
/// changed on the page of the template (record-templates.md, item 9a).
fn own_rules(store: &dyn QualityRulesStore) -> Result<QualityRules, QualityRulesError> {
    let mut rules = store.quality_rules()?;
    rules.rules.retain(|kept| kept.for_all);
    Ok(rules)
}

/// Runs `read` where blocking is allowed.
async fn blocking<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, QualityRulesError> + Send + 'static,
) -> Result<T, QualityRulesError> {
    tokio::task::spawn_blocking(read)
        .await
        .unwrap_or_else(|error| Err(QualityRulesError::Unavailable(error.to_string())))
}

/// Query string of the page: what the last change did, and whether to mark what Koha
/// required.
#[derive(Default, Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    feito: Option<String>,
    #[serde(default)]
    sugestao: Option<String>,
}

/// `GET /equipe/admin/qualidade` (item 12). With `?sugestao=koha` the form comes with what
/// Koha required marked over the rules in force, and its preview; nothing is saved.
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let reader = Arc::clone(&store);
    let Ok(rules) = blocking(move || own_rules(&*reader)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let required = koha_required(&state).await;
    let marks_koha = params.sugestao.as_deref() == Some("koha") && !required.rules.is_empty();
    let answer = if marks_koha {
        let in_force = rules.rules.iter().map(|kept| kept.rule.clone());
        let marked = in_force.chain(required.rules.iter().cloned()).collect();
        match preview(&state, store, marked).await {
            Ok(answer) => answer,
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    } else {
        Answer {
            notice: (params.feito.as_deref() == Some("salvo"))
                .then(|| state.inner.i18n.get("quality-rules-saved")),
            ..Answer::default()
        }
    };
    page(&state, &session, &rules, &required, answer)
}

/// The fields of a posted form.
#[derive(Default)]
struct Fields {
    csrf: String,
    row_version: i64,
    marked: BTreeSet<QualityRule>,
    saves: bool,
}

/// The posted fields; `None` for one the form does not have.
fn fields_of(posted: Vec<(String, String)>) -> Option<Fields> {
    let mut fields = Fields::default();
    for (name, value) in posted {
        match (name.as_str(), value.as_str()) {
            ("csrf", _) => fields.csrf = value,
            ("row_version", _) => fields.row_version = value.parse().ok()?,
            ("regra", _) => {
                fields.marked.insert(rule_of(&value)?);
            }
            ("acao", "salvar") => fields.saves = true,
            ("acao", "previa") => fields.saves = false,
            _ => return None,
        }
    }
    Some(fields)
}

/// `POST /equipe/admin/qualidade`: previews or saves (items 11 and 13).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Vec<(String, String)>>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(fields) = fields_of(posted) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let answer = if fields.saves {
        save(&state, &session, Arc::clone(&store), fields).await
    } else {
        let read = preview(&state, Arc::clone(&store), fields.marked).await;
        read.map(Some)
    };
    let answer = match answer {
        Ok(Some(answer)) => answer,
        Ok(None) => return Redirect::to(&format!("{PAGE}?feito=salvo")).into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    match blocking(move || own_rules(&*store)).await {
        Ok(rules) => {
            let required = koha_required(&state).await;
            page(&state, &session, &rules, &required, answer)
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// What the marks would find; nothing is written.
async fn preview(
    state: &AppState,
    store: Arc<dyn QualityRulesStore>,
    marked: BTreeSet<QualityRule>,
) -> Result<Answer, QualityRulesError> {
    let rules: Vec<_> = marked.iter().cloned().collect();
    let read = blocking(move || store.quality_preview(&rules)).await?;
    let text = state.inner.i18n.get_numbers(
        "quality-rules-preview",
        &[("count", read.incomplete), ("total", read.records)],
    );
    Ok(Answer {
        counted: Some(marked.iter().cloned().zip(read.missing).collect()),
        marked: Some(marked),
        preview: Some(text),
        ..Answer::default()
    })
}

/// Saves the marks: nothing to say when they are in force, or the refusal, over which the
/// marks stay.
async fn save(
    state: &AppState,
    session: &ActiveSession,
    store: Arc<dyn QualityRulesStore>,
    fields: Fields,
) -> Result<Option<Answer>, QualityRulesError> {
    let rules: Vec<_> = fields.marked.iter().cloned().collect();
    let (actor, row_version) = (session.identity.id, fields.row_version);
    match blocking(move || store.save_quality_rules(actor, rules, row_version)).await {
        Ok(()) => Ok(None),
        Err(QualityRulesError::Refused(QualityRulesRefusal::Stale)) => Ok(Some(Answer {
            marked: Some(fields.marked),
            refused: Some(state.inner.i18n.get("quality-rules-error-stale")),
            ..Answer::default()
        })),
        Err(error) => Err(error),
    }
}
