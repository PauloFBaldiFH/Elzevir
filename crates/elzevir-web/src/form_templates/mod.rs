// SPDX-License-Identifier: GPL-3.0-or-later
//! The record templates, under Administration (docs/specs/catalog/record-templates.md,
//! items 13 to 15), and the form of a record drawn by them ([`lens`]).

pub(crate) mod demands;
mod draft;
pub(crate) mod lens;
mod lists;
mod sources;
mod starting;

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::form_templates::{
    FormTemplateCommand, FormTemplateError, FormTemplateId, FormTemplateRefusal, FormTemplates,
    KeptList, KeptTemplate, MAX_LISTS, MAX_TEMPLATES,
};
use elzevir_app::listing::sort_key;
use elzevir_app::staff::Permission;
use elzevir_data::{bibframe, vocabulary};
use elzevir_domain::form_template::{
    CONTENT_TYPES, Demand, FieldName, FormTemplate, ISSUANCE, MAX_NAME, StartingValue,
    TemplateField, TemplateProblem, TemplateSection, TemplateUse, ValueSource,
};
use elzevir_domain::statement::EntityKind;
use elzevir_domain::value_list::{ListProblem, MAX_VALUES};
use elzevir_web_templates::{
    FormTemplatePage, FormTemplateRow, FormTemplatesPage, I18n, TemplateChoice, TemplateChoices,
    TemplateFieldRow, TemplateSectionRow, TemplateStart, url_encode,
};
use serde::Deserialize;

use self::draft::{Action, Draft, posted_field, posted_source, posted_use};
use self::sources::{Takes, takes};
use self::starting::{Blank, Start};
use crate::form_sections::template_sections;
use crate::record_form::subject_names;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, concepts, render};

/// The address of the list.
pub(crate) const PAGE: &str = "/equipe/admin/modelos-de-cadastro";

/// The entities a template has fields of, each with the message key of its name.
const ENTITIES: [(EntityKind, &str); 3] = [
    (EntityKind::Work, "new-work-part"),
    (EntityKind::Instance, "new-instance-part"),
    (EntityKind::Item, "form-templates-item"),
];

type Port = Arc<dyn FormTemplates>;

/// The addresses of this module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PAGE, get(list).post(change))
        .route(
            "/equipe/admin/modelos-de-cadastro/{id}",
            get(edit).post(write),
        )
        .route(lists::PAGE, get(lists::list).post(lists::add))
        .route(
            "/equipe/admin/modelos-de-cadastro/listas/{id}",
            get(lists::edit).post(lists::write),
        )
        .route("/equipe/acervo/instancia/{id}/modelo", post(lens::choose))
}

/// Whether the operator changes the templates.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.form_templates.is_some() && session.identity.can(Permission::CatalogPolicy)
}

/// The signed-in operator and the templates, or the answer that ends the request.
fn open(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(store) = state.form_templates.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::CatalogPolicy) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::CatalogPolicy,
        ])));
    }
    Ok((session, store))
}

/// Runs `work` where blocking is allowed.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, FormTemplateError> + Send + 'static,
) -> Result<T, FormTemplateError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(FormTemplateError::Unavailable(error.to_string())))
}

async fn kept(store: &Port) -> Result<Vec<KeptTemplate>, FormTemplateError> {
    let store = Arc::clone(store);
    blocking(move || store.form_templates()).await
}

async fn kept_lists(store: &Port) -> Result<Vec<KeptList>, FormTemplateError> {
    let store = Arc::clone(store);
    blocking(move || store.value_lists()).await
}

async fn send(
    store: &Port,
    session: &ActiveSession,
    command: FormTemplateCommand,
) -> Result<Option<FormTemplateId>, FormTemplateError> {
    let (store, actor) = (Arc::clone(store), session.identity.id);
    blocking(move || store.change_form_templates(actor, command)).await
}

/// The answer to an error that no form can put right.
fn failed(error: &FormTemplateError) -> Response {
    match error {
        FormTemplateError::Denied => crate::refusal::lacks(&[Permission::CatalogPolicy]),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn numbered(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// A field by its name in the form of today, with its entity.
fn field_name(t: &I18n, field: FieldName) -> String {
    let entity = ENTITIES
        .iter()
        .find(|(entity, _)| *entity == field.entity())
        .map_or("", |(_, key)| key);
    let label = crate::quality_rules::property_label(t, field.property());
    format!("{label} · {}", t.get(entity))
}

fn use_name(t: &I18n, kind: &TemplateUse) -> String {
    match kind {
        TemplateUse::Class(name) => bibframe::class(name)
            .map_or_else(|| name.clone(), |class| t.ontology(name, class.label)),
        TemplateUse::Content(code) => {
            concepts::name(t, CONTENT_TYPES, code).unwrap_or_else(|| code.clone())
        }
        TemplateUse::Issuance(code) => {
            concepts::name(t, ISSUANCE, code).unwrap_or_else(|| code.clone())
        }
    }
}

fn too_long(t: &I18n, text: &str, limit: usize) -> String {
    t.get_numbers_and_texts(
        "form-templates-too-long",
        &[("limit", numbered(limit))],
        &[("text", text)],
    )
}

/// Why a change was refused, and what to do about it.
fn refusal(t: &I18n, refusal: &FormTemplateRefusal) -> String {
    match refusal {
        // The page chooses for no record, so it is never told that one is gone.
        FormTemplateRefusal::Stale | FormTemplateRefusal::NoRecord => t.get("form-templates-stale"),
        FormTemplateRefusal::NameTaken(name) => t.get_with("form-templates-taken", "name", name),
        FormTemplateRefusal::Full => {
            t.get_numbers("form-templates-full", &[("limit", numbered(MAX_TEMPLATES))])
        }
        FormTemplateRefusal::StaleList => t.get("value-lists-stale"),
        FormTemplateRefusal::ListNameTaken(name) => t.get_with("value-lists-taken", "name", name),
        FormTemplateRefusal::ListsFull => {
            t.get_numbers("value-lists-full", &[("limit", numbered(MAX_LISTS))])
        }
        FormTemplateRefusal::ListInUse(names) => {
            t.get_with("value-lists-in-use", "names", &names.join(", "))
        }
        FormTemplateRefusal::List(problem) => match problem {
            ListProblem::Unnamed => t.get("value-lists-unnamed"),
            ListProblem::Empty => t.get("value-lists-empty"),
            ListProblem::TooLong { text, limit } => too_long(t, text, *limit),
            ListProblem::TooMany => {
                t.get_numbers("value-lists-too-many", &[("limit", numbered(MAX_VALUES))])
            }
        },
        FormTemplateRefusal::Written(problem) => match problem {
            TemplateProblem::Unnamed => t.get("form-templates-unnamed"),
            TemplateProblem::UnnamedSection(number) => t.get_numbers(
                "form-templates-section-unnamed",
                &[("number", numbered(*number))],
            ),
            TemplateProblem::TooLong { text, limit } => too_long(t, text, *limit),
            TemplateProblem::WrongAuthorities(field) => t.get_with(
                "form-templates-source-refused",
                "name",
                &field_name(t, *field),
            ),
            TemplateProblem::SectionTwice(name) => {
                t.get_with("form-templates-section-twice", "name", name)
            }
            TemplateProblem::FieldTwice(field) => {
                t.get_with("form-templates-field-twice", "name", &field_name(t, *field))
            }
            TemplateProblem::TitleMissing(field) => t.get_with(
                "form-templates-title-missing",
                "name",
                &field_name(t, *field),
            ),
            TemplateProblem::TooMany(limit) => {
                t.get_numbers("form-templates-too-many", &[("limit", numbered(*limit))])
            }
            TemplateProblem::UnknownUse(kind) => {
                t.get_with("form-templates-unknown-use", "name", &use_name(t, kind))
            }
        },
    }
}

/// The kinds of record that more than one template is on for, a line for each: there the
/// form opens as "Complete" (item 1).
fn clashes(t: &I18n, templates: &[KeptTemplate]) -> Vec<String> {
    let on = || templates.iter().filter(|kept| kept.on);
    let kinds: BTreeSet<_> = on().flat_map(|kept| &kept.template.uses).collect();
    kinds
        .into_iter()
        .filter_map(|kind| {
            let names: Vec<_> = on()
                .filter(|kept| kept.template.uses.contains(kind))
                .map(|kept| kept.template.name.as_str())
                .collect();
            (names.len() > 1).then(|| {
                t.get_texts(
                    "form-templates-clash",
                    &[("kind", &use_name(t, kind)), ("names", &names.join(", "))],
                )
            })
        })
        .collect()
}

/// What the list says and holds, besides the templates.
#[derive(Default)]
struct Said {
    notice: Option<(String, bool)>,
    typed: String,
    focus: Option<String>,
}

fn list_page(
    state: &AppState,
    session: &ActiveSession,
    templates: &[KeptTemplate],
    said: Said,
) -> Response {
    let t = &state.inner.i18n;
    let rows = templates.iter().map(|kept| FormTemplateRow {
        id: kept.id.0,
        row_version: kept.row_version,
        url: format!("{PAGE}/{}", kept.id.0),
        name: kept.template.name.clone(),
        uses: if kept.template.uses.is_empty() {
            t.get("form-templates-by-hand")
        } else {
            let names: Vec<_> = kept.template.uses.iter().map(|k| use_name(t, k)).collect();
            t.get_with("form-templates-for", "names", &names.join(", "))
        },
        on: kept.on,
    });
    let refused = said.notice.as_ref().is_some_and(|(_, refused)| *refused);
    let body = render(&FormTemplatesPage {
        t,
        csrf: &session.csrf,
        total: t.get_numbers(
            "form-templates-total",
            &[("count", numbered(templates.len()))],
        ),
        rows: rows.collect(),
        clashes: clashes(t, templates),
        notice: said.notice,
        typed: said.typed,
        focus: said.focus,
    });
    let status = if refused {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    (status, body).into_response()
}

/// Query string of both pages: what the last change did, to which template, and the button
/// that keeps the focus.
#[derive(Default, Deserialize)]
struct PageParams {
    #[serde(default)]
    feito: Option<String>,
    #[serde(default)]
    foco: Option<String>,
}

/// `GET /equipe/admin/modelos-de-cadastro` (item 13).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let templates = match kept(&store).await {
        Ok(templates) => templates,
        Err(error) => return failed(&error),
    };
    let done = match params.feito.as_deref() {
        Some("ligado") => Some("form-templates-turned-on"),
        Some("desligado") => Some("form-templates-turned-off"),
        Some("apagado") => Some("form-templates-deleted"),
        _ => None,
    };
    let said = Said {
        notice: done.map(|key| (state.inner.i18n.get(key), false)),
        focus: params.foco.map(|focus| at_an_end(focus, &templates)),
        ..Said::default()
    };
    list_page(&state, &session, &templates, said)
}

/// The focus after a move in the list: the first has no "up" and the last no "down", so
/// there it goes to the other one.
fn at_an_end(focus: String, templates: &[KeptTemplate]) -> String {
    let id_of = |kept: Option<&KeptTemplate>| kept.map(|kept| kept.id.0.to_string());
    match focus.split_once('/') {
        Some(("sobe", id)) if id_of(templates.first()).as_deref() == Some(id) => {
            format!("desce/{id}")
        }
        Some(("desce", id)) if id_of(templates.last()).as_deref() == Some(id) => {
            format!("sobe/{id}")
        }
        _ => focus,
    }
}

/// A button of the list, or the form of a new template.
#[derive(Deserialize)]
struct ListForm {
    csrf: String,
    acao: String,
    #[serde(default)]
    modelo: i64,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    base: String,
}

/// The form of today as a template (item 5), or only what every template has.
fn starting(t: &I18n, name: String, complete: bool) -> FormTemplate {
    let mut sections = Vec::new();
    for (entity, key) in ENTITIES {
        for (heading, fields) in template_sections(entity) {
            let fields: Vec<_> = fields
                .into_iter()
                .filter(|field| complete || field.is_fixed())
                .map(TemplateField::new)
                .collect();
            if !fields.is_empty() {
                sections.push(TemplateSection {
                    name: format!("{}: {}", t.get(key), t.get(heading)),
                    folded: false,
                    fields,
                });
            }
        }
    }
    FormTemplate {
        name,
        description: String::new(),
        uses: Vec::new(),
        sections,
    }
}

/// A name for the copy of `name` that no template has yet.
fn copy_name(t: &I18n, name: &str, templates: &[KeptTemplate]) -> String {
    let free = |wanted: &String| {
        !templates
            .iter()
            .any(|kept| kept.template.name.to_lowercase() == wanted.to_lowercase())
    };
    let short = |text: String, end: &str| -> String {
        let room = MAX_NAME.saturating_sub(end.chars().count());
        text.chars().take(room).chain(end.chars()).collect()
    };
    let first = short(t.get_with("form-templates-copy-name", "name", name), "");
    if free(&first) {
        return first;
    }
    (2..=MAX_TEMPLATES + 2)
        .map(|number| short(first.clone(), &format!(" ({number})")))
        .find(free)
        .unwrap_or(first)
}

/// The command a button of the list asks for, and where the page goes when it is done;
/// `None` for a button the page does not have, or a template that is gone.
fn asked(
    t: &I18n,
    form: &ListForm,
    templates: &[KeptTemplate],
) -> Option<(FormTemplateCommand, &'static str)> {
    if form.acao == "novo" {
        let complete = form.base != "titulos";
        let template = starting(t, form.nome.clone(), complete);
        return Some((FormTemplateCommand::Add(template), "criado"));
    }
    let id = FormTemplateId(form.modelo);
    let kept = templates.iter().find(|kept| kept.id == id)?;
    let name = kept.template.name.clone();
    let row_version = form.row_version;
    Some(match form.acao.as_str() {
        "copia" => {
            let copy = FormTemplate {
                name: copy_name(t, &name, templates),
                ..kept.template.clone()
            };
            (FormTemplateCommand::Add(copy), "copiado")
        }
        "sobe" | "desce" => {
            let up = form.acao == "sobe";
            (FormTemplateCommand::Move { id, name, up }, "")
        }
        "liga" | "desliga" => {
            let on = form.acao == "liga";
            let command = FormTemplateCommand::Switch {
                id,
                name,
                on,
                row_version,
            };
            (command, if on { "ligado" } else { "desligado" })
        }
        _ => return None,
    })
}

/// `POST /equipe/admin/modelos-de-cadastro`: adds, copies, orders and turns on or off.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ListForm>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let templates = match kept(&store).await {
        Ok(templates) => templates,
        Err(error) => return failed(&error),
    };
    let outcome = match asked(t, &form, &templates) {
        Some((command, done)) => send(&store, &session, command).await.map(|id| (id, done)),
        None => Err(FormTemplateRefusal::Stale.into()),
    };
    match outcome {
        Ok((Some(id), "criado" | "copiado")) => {
            Redirect::to(&format!("{PAGE}/{}?feito={}", id.0, form.acao)).into_response()
        }
        Ok((Some(id), "")) => {
            let focus = url_encode(&format!("{}/{}", form.acao, id.0));
            Redirect::to(&format!("{PAGE}?foco={focus}")).into_response()
        }
        Ok((_, done)) => Redirect::to(&format!("{PAGE}?feito={done}")).into_response(),
        Err(FormTemplateError::Refused(why)) => match kept(&store).await {
            Ok(templates) => {
                let said = Said {
                    notice: Some((refusal(t, &why), true)),
                    typed: form.nome,
                    focus: None,
                };
                list_page(&state, &session, &templates, said)
            }
            Err(error) => failed(&error),
        },
        Err(error) => failed(&error),
    }
}

/// The choices of when a template is used, those of `uses` marked.
fn use_choices(t: &I18n, uses: &[TemplateUse]) -> Vec<TemplateChoices> {
    let of_list = |scheme: &str| -> Vec<String> {
        vocabulary::scheme(scheme)
            .into_iter()
            .flat_map(vocabulary::Scheme::offered)
            .map(|concept| concept.code.to_owned())
            .collect()
    };
    let classes = bibframe::subclasses(EntityKind::Work.bibframe().class_name())
        .map(|class| TemplateUse::Class(class.name.to_owned()));
    let contents = of_list(CONTENT_TYPES).into_iter().map(TemplateUse::Content);
    let issuances = of_list(ISSUANCE).into_iter().map(TemplateUse::Issuance);
    let group = |key: &str, kinds: Vec<TemplateUse>| {
        let mut choices: Vec<_> = kinds
            .iter()
            .map(|kind| TemplateChoice {
                value: posted_use(kind),
                label: use_name(t, kind),
                chosen: uses.contains(kind),
            })
            .collect();
        choices.sort_by_cached_key(|choice| sort_key(&choice.label));
        TemplateChoices {
            name: t.get(key),
            open: choices.iter().any(|choice| choice.chosen),
            choices,
        }
    };
    vec![
        group("form-templates-uses-content", contents.collect()),
        group("form-templates-uses-class", classes.collect()),
        group("form-templates-uses-issuance", issuances.collect()),
    ]
}

const fn demand_key(demand: Demand) -> &'static str {
    match demand {
        Demand::Required => "form-templates-required",
        Demand::Recommended => "form-templates-recommended",
        Demand::Optional => "form-templates-optional",
        Demand::Folded => "form-templates-folded",
    }
}

/// What the page offers for the starting value of `kept` (item 18b).
fn start_row(
    t: &I18n,
    blank: &Blank,
    kept: &TemplateField,
    lists: &[KeptList],
) -> Option<TemplateStart> {
    let set = kept.starting.as_ref();
    let text = match set {
        Some(StartingValue::Text(text)) => text.clone(),
        _ => String::new(),
    };
    Some(match blank.start_in(kept, lists)? {
        Start::Text => {
            let way = |value: &str, key: &str, chosen| TemplateChoice {
                value: value.to_owned(),
                label: t.get(key),
                chosen,
            };
            let (year, today) = (
                set == Some(&StartingValue::Year),
                set == Some(&StartingValue::Today),
            );
            TemplateStart {
                text,
                ways: vec![
                    way("texto", "form-templates-start-written", !year && !today),
                    way("ano", "form-templates-start-year", year),
                    way("hoje", "form-templates-start-today", today),
                ],
                options: Vec::new(),
            }
        }
        Start::List(options) => TemplateStart {
            options: options
                .into_iter()
                .map(|option| TemplateChoice {
                    chosen: option.value == text,
                    value: option.value,
                    label: option.label,
                })
                .collect(),
            text: String::new(),
            ways: Vec::new(),
        },
    })
}

/// What the page offers for the source of `kept` (item 21), as choices of one, or as kinds
/// to mark.
fn source_rows(
    t: &I18n,
    blank: &Blank,
    kept: &TemplateField,
    lists: &[KeptList],
) -> (Vec<TemplateChoice>, Vec<TemplateChoice>) {
    let chosen = kept.source.as_ref().map(posted_source).unwrap_or_default();
    let choice = |value: String, label| TemplateChoice {
        chosen: value == chosen,
        value,
        label,
    };
    let free = || choice(String::new(), t.get("form-templates-source-free"));
    match takes(blank, kept.field) {
        Takes::Nothing => (Vec::new(), Vec::new()),
        Takes::Official => {
            let official = t.get("form-templates-source-official");
            let choices = vec![free(), choice("oficial".to_owned(), official)];
            (choices, Vec::new())
        }
        Takes::Lists => {
            let named = lists.iter().map(|list| {
                let label = t.get_with("form-templates-source-list", "name", &list.list.name);
                choice(posted_source(&ValueSource::List(list.id)), label)
            });
            (std::iter::once(free()).chain(named).collect(), Vec::new())
        }
        Takes::Kinds(kinds) => {
            let marked = |kind| matches!(&kept.source, Some(ValueSource::Authorities(kinds)) if kinds.contains(kind));
            let kinds = kinds.iter().filter_map(|kind| {
                let (value, key) = subject_names(*kind)?;
                Some(TemplateChoice {
                    value: value.to_owned(),
                    label: t.get(key),
                    chosen: marked(kind),
                })
            });
            (Vec::new(), kinds.collect())
        }
    }
}

fn section_rows(t: &I18n, template: &FormTemplate, lists: &[KeptList]) -> Vec<TemplateSectionRow> {
    let blank = Blank::new(t);
    let row = |kept: &TemplateField| {
        let (sources, kinds) = source_rows(t, &blank, kept, lists);
        TemplateFieldRow {
            sources,
            kinds,
            // What a copy takes waits for the form of copies.
            repeats: blank.repeats(kept.field) || kept.field.entity() == EntityKind::Item,
            value: posted_field(kept.field),
            name: field_name(t, kept.field),
            fixed: kept.field.is_fixed(),
            demands: Demand::ALL
                .into_iter()
                .map(|demand| TemplateChoice {
                    value: demand.code().to_owned(),
                    label: t.get(demand_key(demand)),
                    chosen: demand == kept.demand,
                })
                .collect(),
            single: kept.single,
            label: kept.label.clone().unwrap_or_default(),
            help: kept.help.clone().unwrap_or_default(),
            start: start_row(t, &blank, kept, lists),
        }
    };
    template
        .sections
        .iter()
        .enumerate()
        .map(|(at, section)| TemplateSectionRow {
            at,
            name: section.name.clone(),
            folded: section.folded,
            fields: section.fields.iter().map(row).collect(),
            removable: !section.fields.iter().any(|kept| kept.field.is_fixed()),
        })
        .collect()
}

/// The fields `template` does not show, by section of the form of today, and how many.
fn hidden(t: &I18n, template: &FormTemplate) -> (Vec<TemplateChoices>, usize) {
    let shown: BTreeSet<_> = template.fields().map(|kept| kept.field).collect();
    let mut groups = Vec::new();
    for (entity, key) in ENTITIES {
        for (heading, fields) in template_sections(entity) {
            let choices: Vec<_> = fields
                .into_iter()
                .filter(|field| !shown.contains(field))
                .map(|field| TemplateChoice {
                    value: posted_field(field),
                    label: field_name(t, field),
                    chosen: false,
                })
                .collect();
            if !choices.is_empty() {
                groups.push(TemplateChoices {
                    name: format!("{}: {}", t.get(key), t.get(heading)),
                    choices,
                    open: false,
                });
            }
        }
    }
    let count = groups.iter().map(|group| group.choices.len()).sum();
    (groups, count)
}

/// What the form of a template holds, when it is not what was kept, and what it says.
#[derive(Default)]
struct Answer {
    template: Option<FormTemplate>,
    row_version: Option<i64>,
    preview: Option<String>,
    notice: Option<(String, bool)>,
    focus: Option<String>,
}

fn edit_page(
    state: &AppState,
    session: &ActiveSession,
    kept: &KeptTemplate,
    lists: &[KeptList],
    answer: Answer,
) -> Response {
    let t = &state.inner.i18n;
    let template = answer.template.as_ref().unwrap_or(&kept.template);
    let (hidden, count) = hidden(t, template);
    let refused = answer.notice.as_ref().is_some_and(|(_, refused)| *refused);
    let body = render(&FormTemplatePage {
        t,
        csrf: &session.csrf,
        url: format!("{PAGE}/{}", kept.id.0),
        row_version: answer.row_version.unwrap_or(kept.row_version),
        kept_name: kept.template.name.clone(),
        name: template.name.clone(),
        description: template.description.clone(),
        uses: use_choices(t, &template.uses),
        sections: section_rows(t, template, lists),
        hidden,
        counts: t.get_numbers(
            "form-templates-counts",
            &[
                ("shown", numbered(template.fields().count())),
                ("hidden", numbered(count)),
            ],
        ),
        preview: answer.preview,
        unsaved: *template != kept.template,
        notice: answer.notice,
        focus: answer.focus,
    });
    let status = if refused {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    (status, body).into_response()
}

/// `GET /equipe/admin/modelos-de-cadastro/{id}` (items 13a and 13b).
async fn edit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let templates = match kept(&store).await {
        Ok(templates) => templates,
        Err(error) => return failed(&error),
    };
    let Some(template) = templates.iter().find(|kept| kept.id.0 == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let done = match params.feito.as_deref() {
        Some("novo") => Some("form-templates-created"),
        Some("copia") => Some("form-templates-copied"),
        Some("salvo") => Some("form-templates-saved"),
        _ => None,
    };
    let answer = Answer {
        notice: done.map(|key| (state.inner.i18n.get(key), false)),
        ..Answer::default()
    };
    match kept_lists(&store).await {
        Ok(lists) => edit_page(&state, &session, template, &lists, answer),
        Err(error) => failed(&error),
    }
}

/// `POST /equipe/admin/modelos-de-cadastro/{id}`: every button of the form. Only "Save" and
/// "Delete" write.
async fn write(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Vec<(String, String)>>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(draft) = Draft::read(posted) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &draft.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let templates = match kept(&store).await {
        Ok(templates) => templates,
        Err(error) => return failed(&error),
    };
    let Some(template) = templates.iter().find(|kept| kept.id.0 == id) else {
        let said = Said {
            notice: Some((state.inner.i18n.get("form-templates-stale"), true)),
            ..Said::default()
        };
        return list_page(&state, &session, &templates, said);
    };
    let lists = match kept_lists(&store).await {
        Ok(lists) => lists,
        Err(error) => return failed(&error),
    };
    let t = &state.inner.i18n;
    match answer(t, &session, &store, (template, &lists), draft).await {
        Ok(Ok(answer)) => edit_page(&state, &session, template, &lists, answer),
        Ok(Err(place)) => Redirect::to(&place).into_response(),
        Err(error) => failed(&error),
    }
}

/// The first field of `template` with a source or a starting value it cannot have, and what
/// is said of it.
fn unfit(
    t: &I18n,
    template: &FormTemplate,
    lists: &[KeptList],
) -> Option<(FieldName, &'static str)> {
    let source = sources::misplaced(t, template);
    let source = source.map(|field| (field, "form-templates-source-refused"));
    source.or_else(|| {
        let start = starting::refused(t, template, lists)?;
        Some((start, "form-templates-start-refused"))
    })
}

/// What the page answers to a post, or where it goes once something was written.
async fn answer(
    t: &I18n,
    session: &ActiveSession,
    store: &Port,
    (kept, lists): (&KeptTemplate, &[KeptList]),
    mut draft: Draft,
) -> Result<Result<Answer, String>, FormTemplateError> {
    let (id, row_version) = (kept.id, draft.row_version);
    let (command, done) = match draft.action {
        Action::Save => {
            if let Some((field, key)) = unfit(t, &draft.template, lists) {
                let name = field_name(t, field);
                return Ok(Ok(Answer {
                    template: Some(draft.template),
                    row_version: Some(row_version),
                    notice: Some((t.get_with(key, "name", &name), true)),
                    ..Answer::default()
                }));
            }
            let template = draft.template.clone();
            let command = FormTemplateCommand::Save {
                id,
                template,
                row_version,
            };
            (command, format!("{PAGE}/{}?feito=salvo", id.0))
        }
        Action::Delete => {
            let command = FormTemplateCommand::Delete {
                id,
                name: kept.template.name.clone(),
                row_version,
            };
            // The form of the button carries nothing else: the page stays as kept.
            draft.template = kept.template.clone();
            (command, format!("{PAGE}?feito=apagado"))
        }
        Action::Preview => return preview(t, store, draft).await.map(Ok),
        _ => return Ok(Ok(rearranged(t, draft))),
    };
    match send(store, session, command).await {
        Ok(_) => Ok(Err(done)),
        Err(FormTemplateError::Refused(why)) => Ok(Ok(Answer {
            template: Some(draft.template),
            row_version: Some(row_version),
            notice: Some((refusal(t, &why), true)),
            ..Answer::default()
        })),
        Err(error) => Err(error),
    }
}

/// What the template would find (item 14); nothing is written.
async fn preview(t: &I18n, store: &Port, draft: Draft) -> Result<Answer, FormTemplateError> {
    let text = if draft.template.uses.is_empty() {
        t.get("form-templates-preview-by-hand")
    } else {
        let (port, template) = (Arc::clone(store), draft.template.clone());
        let effect = blocking(move || port.template_effect(&template)).await?;
        let counts = [
            ("records", effect.records),
            ("hidden", effect.with_hidden),
            ("missing", effect.missing),
        ];
        if effect.records == 0 {
            t.get("form-templates-preview-none")
        } else {
            t.get_numbers("form-templates-preview", &counts)
        }
    };
    Ok(Answer {
        template: Some(draft.template),
        row_version: Some(draft.row_version),
        preview: Some(text),
        ..Answer::default()
    })
}

/// The form after a button that only changes it, with the focus on what moved.
fn rearranged(t: &I18n, mut draft: Draft) -> Answer {
    let changed = draft.apply();
    let last = draft.template.sections.len().saturating_sub(1);
    let focus = match &draft.action {
        Action::MoveField { field, up } => {
            let way = if *up { "campo-sobe" } else { "campo-desce" };
            Some(format!("{way}/{}", posted_field(*field)))
        }
        Action::MoveSection { at, up: true } => match at.saturating_sub(1) {
            0 => Some("secao-desce/0".to_owned()),
            now => Some(format!("secao-sobe/{now}")),
        },
        Action::MoveSection { at, up: false } => match (at + 1).min(last) {
            now if now == last => Some(format!("secao-sobe/{now}")),
            now => Some(format!("secao-desce/{now}")),
        },
        _ => None,
    };
    let said = match &draft.action {
        _ if focus.is_some() => None,
        _ if !changed => Some("form-templates-nothing-marked"),
        Action::NewSection => Some("form-templates-section-added"),
        Action::Include => Some("form-templates-included"),
        Action::MoveMarked => Some("form-templates-moved"),
        _ => Some("form-templates-removed"),
    };
    Answer {
        template: Some(draft.template),
        row_version: Some(draft.row_version),
        notice: said.map(|key| (t.get(key), false)),
        focus,
        ..Answer::default()
    }
}
