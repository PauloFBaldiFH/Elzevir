// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the library's templates of the patron form, the Standard one and those of the
//! categories (docs/specs/circulation/patron-form.md, items 15 to 30).

mod draft;
mod drawn;

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsError, OptionSet,
};
use elzevir_app::patron_fields::{FieldKind, PatronFieldLine};
use elzevir_app::patron_template::{KeptPatronTemplate, PatronTemplateChange, extras, may_start};
use elzevir_app::patrons::{PatronCategory, PatronCommand, PatronDesk, PatronDeskError, PatronRefusal};
use elzevir_app::staff::Permission;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::patron_form::{FieldDemand, FormField, FormFields, PatronForm};
use elzevir_domain::patron_template::{
    PatronStart, PatronTemplate, PatronTemplateProblem, TemplateEntry, TemplateRow,
};
use elzevir_web_templates::{
    CategoryTemplateRow, I18n, PatronRowStart, PatronTemplatePage, PatronTemplateRow, PatronTemplateSection,
    TemplateChoice,
};
use serde::Deserialize;

use self::draft::{Action, Draft, STANDARD, demand_key};
use self::drawn::label_key;
pub(crate) use self::drawn::{
    CategoryPlace, Drawn, Layout, carried, chosen_again, folded_filled, in_force, of_category,
    own_label, started, value_of,
};
use crate::patron_form::manages;
use crate::patrons::{failed, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The address of the page.
const PAGE: &str = "/equipe/leitores/modelo";

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PAGE, get(show).post(change))
}

/// The address of the page of the template of `category`, or of the Standard one.
fn address(category: Option<PatronCategoryId>) -> String {
    category.map_or_else(
        || PAGE.to_owned(),
        |category| format!("{PAGE}?categoria={}", category.0),
    )
}

/// The address after the template changed, which says so.
fn done(category: Option<PatronCategoryId>, what: &str) -> Response {
    let joined = if category.is_some() { '&' } else { '?' };
    Redirect::to(&format!("{}{joined}feito={what}", address(category))).into_response()
}

/// What is in force: the template, the additional fields, and the library's choices with
/// their version.
struct Now {
    /// The category the template is for, none for the Standard one.
    category: Option<PatronCategory>,
    categories: Vec<PatronCategory>,
    /// The categories with a template of their own.
    with_own: Vec<PatronCategoryId>,
    kept: KeptPatronTemplate,
    fields: Vec<PatronFieldLine>,
    form: PatronForm,
    choices_version: i64,
}

impl Now {
    fn id(&self) -> Option<PatronCategoryId> {
        self.category.as_ref().map(|category| category.id)
    }

    fn extras(&self) -> Vec<elzevir_domain::patron::PatronFieldId> {
        extras(&self.fields, self.id())
    }

    /// The template in force as this page edits it: one of a category has only its fields.
    fn template(&self) -> PatronTemplate {
        self.kept.template.clone().completed(&self.extras())
    }
}

async fn now(
    state: &AppState,
    desk: &Arc<dyn PatronDesk>,
    category: Option<PatronCategoryId>,
) -> Result<Now, Response> {
    let (desk, settings) = (Arc::clone(desk), state.circulation_settings.clone());
    let read = tokio::task::spawn_blocking(move || {
        let (form, choices_version) = match settings {
            Some(settings) => {
                let unavailable = |error: CirculationSettingsError| {
                    PatronDeskError::Unavailable(error.to_string())
                };
                let rows = settings.rows().map_err(unavailable)?;
                let form = settings.resolved(&rows).circulation.patron_form();
                (form, rows.version(ChoiceKey::PatronRequiredFields))
            }
            None => (PatronForm::default(), 0),
        };
        let categories = desk.categories()?;
        let chosen = categories.iter().find(|known| Some(known.id) == category);
        Ok(Now {
            category: chosen.cloned(),
            categories,
            with_own: desk.categories_with_template()?,
            kept: desk.form_template(category)?,
            fields: desk.fields()?,
            form,
            choices_version,
        })
    });
    match read.await {
        Ok(Ok(now)) if now.id() != category => Err(StatusCode::NOT_FOUND.into_response()),
        Ok(Ok(now)) => Ok(now),
        Ok(Err(error)) => Err(failed(&error)),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// Whether the person may change how much a field is asked for (item 17).
fn chooses(state: &AppState, session: &ActiveSession) -> bool {
    state.circulation_settings.is_some() && session.identity.can(Permission::CirculationPolicy)
}

/// The official name of a field, or the name of the additional one.
fn field_name(t: &I18n, entry: TemplateEntry, fields: &[PatronFieldLine]) -> String {
    match (label_key(entry), entry) {
        (Some(key), _) => t.get(key),
        (None, TemplateEntry::Extra(id)) => fields
            .iter()
            .find(|line| line.id == id)
            .map(|line| line.spec.name.clone())
            .unwrap_or_default(),
        (None, _) => String::new(),
    }
}

/// How a section without a name is called on this page.
fn section_name(t: &I18n, name: &str, at: usize) -> String {
    if name.trim().is_empty() {
        let number = u64::try_from(at + 1).unwrap_or(u64::MAX);
        t.get_numbers("patron-template-section-unnamed", &[("number", number)])
    } else {
        t.get_with("form-templates-section-of", "name", name)
    }
}

/// What the page says of the starting value of a field; none when it cannot have one.
fn start_row(row: &TemplateRow, fields: &[PatronFieldLine]) -> Option<PatronRowStart> {
    if !may_start(row.entry, fields) {
        return None;
    }
    let text = match &row.starting {
        Some(PatronStart::Text(text)) => text.clone(),
        _ => String::new(),
    };
    let kind = match row.entry {
        TemplateEntry::Extra(id) => &fields.iter().find(|line| line.id == id)?.spec.kind,
        _ => &FieldKind::Text,
    };
    Some(match kind {
        FieldKind::Text => PatronRowStart::Text(text),
        FieldKind::Date => PatronRowStart::Date(row.starting == Some(PatronStart::Today), text),
        FieldKind::List(options) => PatronRowStart::List(
            options
                .iter()
                .filter_map(|option| {
                    let value = option.id?.0.to_string();
                    Some(TemplateChoice {
                        chosen: value == text,
                        label: option.label.clone(),
                        value,
                    })
                })
                .collect(),
        ),
    })
}

/// What a post left on the page, when it is not what is kept.
#[derive(Default)]
struct Answer {
    draft: Option<Draft>,
    notice: Option<(String, bool)>,
    focus: Option<String>,
}

fn page(state: &AppState, session: &ActiveSession, now: &Now, answer: Answer) -> Response {
    let t = &state.inner.i18n;
    let chooses = chooses(state, session);
    let refused = answer.notice.as_ref().is_some_and(|(_, refused)| *refused);
    let draft = answer.draft.unwrap_or_else(|| {
        Draft::of(
            now.template(),
            now.kept.row_version,
            now.choices_version,
        )
    });
    let extras = now.extras();
    let template = draft.template.clone().completed(&extras);
    let of_category = now.category.is_some();
    let row = |row: &TemplateRow| {
        let demand = match row.entry {
            TemplateEntry::Own(field) if of_category => {
                demand_key(row.demand.unwrap_or_else(|| now.form.demand(field)))
            }
            TemplateEntry::Own(field) => demand_key(draft.demand(now.form, field)),
            TemplateEntry::Extra(id) => {
                let line = now.fields.iter().find(|line| line.id == id);
                if line.is_some_and(|line| line.spec.required) {
                    demand_key(FieldDemand::Required)
                } else {
                    demand_key(FieldDemand::Optional)
                }
            }
            TemplateEntry::Expires => demand_key(FieldDemand::Optional),
            _ => "patron-template-always",
        };
        PatronTemplateRow {
            value: row.entry.name(),
            name: field_name(t, row.entry, &now.fields),
            demands: match row.entry {
                TemplateEntry::Own(field) if chooses && of_category => {
                    demands(t, field, row.demand, Some(now.form.demand(field)))
                }
                TemplateEntry::Own(field) if chooses => {
                    demands(t, field, Some(draft.demand(now.form, field)), None)
                }
                _ => Vec::new(),
            },
            demand: t.get(demand),
            extra: matches!(row.entry, TemplateEntry::Extra(_)),
            label: row.label.clone().unwrap_or_default(),
            help: row.help.clone().unwrap_or_default(),
            start: start_row(row, &now.fields),
        }
    };
    let body = render(&PatronTemplatePage {
        t,
        csrf: &session.csrf,
        category: now
            .category
            .as_ref()
            .map(|category| (category.id.0, category.name.as_str())),
        categories: categories_of(now),
        address: address(now.id()),
        row_version: draft.row_version,
        choices_version: draft.choices_version,
        chooses,
        sections: template
            .sections
            .iter()
            .enumerate()
            .map(|(at, section)| PatronTemplateSection {
                at,
                name: section.name.clone(),
                shown: section_name(t, &section.name, at),
                rows: section.rows.iter().map(row).collect(),
            })
            .collect(),
        count: u64::try_from(template.rows().count()).unwrap_or(u64::MAX),
        kept: if of_category {
            now.kept.own
        } else {
            now.kept.template != PatronTemplate::original(&extras)
        },
        unsaved: template != now.template()
            || (!of_category && draft.asked(now.form) != now.form),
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

/// The other categories at the foot of the page, and whether each has its own template.
fn categories_of(now: &Now) -> Vec<CategoryTemplateRow<'_>> {
    now.categories
        .iter()
        .filter(|category| Some(category.id) != now.id())
        .map(|category| CategoryTemplateRow {
            url: address(Some(category.id)),
            name: &category.name,
            own: now.with_own.contains(&category.id),
        })
        .collect()
}

/// How much the library may ask for `field`, with what the form says `now`. A category may
/// also ask as the `standard` one does.
fn demands(
    t: &I18n,
    field: FormField,
    now: Option<FieldDemand>,
    standard: Option<FieldDemand>,
) -> Vec<TemplateChoice> {
    let as_standard = standard.map(|demand| TemplateChoice {
        value: STANDARD.to_owned(),
        label: t.get_with(
            "patron-template-as-standard",
            "demand",
            &t.get(demand_key(demand)),
        ),
        chosen: now.is_none(),
    });
    let own = FieldDemand::ALL
        .into_iter()
        .filter(|demand| demand.fits(field))
        .map(|demand| TemplateChoice {
            value: demand.name().to_owned(),
            label: t.get(demand_key(demand)),
            chosen: Some(demand) == now,
        });
    as_standard.into_iter().chain(own).collect()
}

/// Query string of the page.
#[derive(Deserialize)]
struct PageParams {
    /// The category whose template it is; the Standard one without it.
    categoria: Option<i64>,
    /// What the form did: `salvo` or `original`.
    feito: Option<String>,
}

/// `GET /equipe/leitores/modelo`.
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let done = match params.feito.as_deref() {
        Some("salvo") => Some("patron-template-saved"),
        Some("original") if params.categoria.is_some() => Some("patron-template-was-standard"),
        Some("original") => Some("patron-template-was-reset"),
        _ => None,
    };
    let answer = Answer {
        notice: done.map(|key| (state.inner.i18n.get(key), false)),
        ..Answer::default()
    };
    match now(&state, &desk, params.categoria.map(PatronCategoryId)).await {
        Ok(now) => page(&state, &session, &now, answer),
        Err(response) => response,
    }
}

/// `POST /equipe/leitores/modelo`: every button. Only "Save" and "Back to the original form"
/// write.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Vec<(String, String)>>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(mut draft) = Draft::read(posted) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &draft.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let category = draft.category;
    let mut read = match now(&state, &desk, category).await {
        Ok(now) => now,
        Err(response) => return response,
    };
    if category.is_some() {
        draft.settle_demands(&read.kept.template);
    }
    let answer = match draft.action {
        Action::Save => match save(&state, &session, &desk, &mut read, draft).await {
            Ok(None) => return done(category, "salvo"),
            Ok(Some(answer)) => answer,
            Err(response) => return response,
        },
        Action::Reset => {
            let row_version = draft.row_version;
            let reset = PatronTemplateChange::Reset {
                category,
                row_version,
            };
            match send(&desk, &session, reset).await {
                Ok(None) => return done(category, "original"),
                Ok(Some(refusal)) => Answer {
                    notice: Some((refused(&state.inner.i18n, refusal, &read.fields), true)),
                    ..Answer::default()
                },
                Err(response) => return response,
            }
        }
        _ => rearranged(&state.inner.i18n, draft),
    };
    page(&state, &session, &read, answer)
}

/// Sends the template to the writer; some refusal when it was not kept.
async fn send(
    desk: &Arc<dyn PatronDesk>,
    session: &ActiveSession,
    change: PatronTemplateChange,
) -> Result<Option<PatronRefusal>, Response> {
    let (desk, actor) = (Arc::clone(desk), session.identity.id);
    let sent = tokio::task::spawn_blocking(move || {
        desk.apply(actor, PatronCommand::ChangeTemplate(Box::new(change)))
    });
    match sent.await {
        Ok(Ok(_)) => Ok(None),
        Ok(Err(PatronDeskError::Refused(refusal))) => Ok(Some(refusal)),
        Ok(Err(error)) => Err(failed(&error)),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// Keeps the template and then the three choices, each only when it changed; what to show
/// when one was refused, none when all is kept (edge case 7).
async fn save(
    state: &AppState,
    session: &ActiveSession,
    desk: &Arc<dyn PatronDesk>,
    read: &mut Now,
    mut draft: Draft,
) -> Result<Option<Answer>, Response> {
    let t = &state.inner.i18n;
    let (category, before) = (read.id(), read.template());
    let wanted = draft.template.clone().completed(&read.extras());
    let demand = |row: &TemplateRow| row.demand;
    // How much the category asks is for who changes the library's choices (item 26).
    if TemplateEntry::PROGRAM.iter().any(|entry| {
        wanted.row(*entry).and_then(demand) != before.row(*entry).and_then(demand)
    }) && !chooses(state, session)
    {
        return Err(crate::refusal::lacks(&[Permission::CirculationPolicy]));
    }
    // A category gets its own by saving, also when it is still like the Standard one.
    let arranged = wanted != before || (category.is_some() && !read.kept.own);
    if arranged {
        let change = PatronTemplateChange::Save {
            category,
            template: wanted,
            row_version: draft.row_version,
        };
        if let Some(refusal) = send(desk, session, change).await? {
            return Ok(Some(Answer {
                notice: Some((refused(t, refusal, &read.fields), true)),
                draft: Some(draft),
                ..Answer::default()
            }));
        }
    }
    let asked = draft.asked(read.form);
    if category.is_some() || asked == read.form {
        return Ok(None);
    }
    if !chooses(state, session) {
        return Err(crate::refusal::lacks(&[Permission::CirculationPolicy]));
    }
    let from = draft.choices_version;
    let (version, failure) = save_choices(state, session, read.form, asked, from).await?;
    let Some(why) = failure else {
        return Ok(None);
    };
    let key = if arranged {
        "patron-template-demand-refused-only"
    } else {
        "patron-template-demand-refused"
    };
    *read = now(state, desk, category).await?;
    draft.row_version = read.kept.row_version;
    draft.choices_version = version;
    Ok(Some(Answer {
        notice: Some((t.get_with(key, "reason", &why), true)),
        draft: Some(draft),
        ..Answer::default()
    }))
}

/// Saves the sets that changed from `before` to `after`, one command for each, as the
/// choices screen does. The version they ended at, and why one was refused.
async fn save_choices(
    state: &AppState,
    session: &ActiveSession,
    before: PatronForm,
    after: PatronForm,
    mut version: i64,
) -> Result<(i64, Option<String>), Response> {
    let unavailable = || StatusCode::SERVICE_UNAVAILABLE.into_response();
    let settings = state.circulation_settings.clone().ok_or_else(unavailable)?;
    let sets: [(ChoiceKey, FormFields, FormFields); 3] = [
        (
            ChoiceKey::PatronRequiredFields,
            before.required,
            after.required,
        ),
        (ChoiceKey::PatronHiddenFields, before.hidden, after.hidden),
        (ChoiceKey::PatronFoldedFields, before.folded, after.folded),
    ];
    for (choice, was, now) in sets {
        if was == now {
            continue;
        }
        let value = OptionSet::of(now.iter().map(FormField::name)).ok_or_else(unavailable)?;
        let command = CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::OptionSet(value),
            row_version: version,
            reason: None,
        };
        let (writer, actor) = (Arc::clone(&settings), session.identity.id);
        match tokio::task::spawn_blocking(move || writer.change(actor, command)).await {
            Ok(Ok(())) => version += 1,
            Ok(Err(CirculationSettingsError::Refused(refusal))) => {
                let t = &state.inner.i18n;
                let why = crate::circulation_choices::refusal_text(t, refusal);
                return Ok((version, Some(why)));
            }
            Ok(Err(_)) | Err(_) => return Err(unavailable()),
        }
    }
    Ok((version, None))
}

/// Why the template was not kept, with the field it names.
fn refused(t: &I18n, refusal: PatronRefusal, fields: &[PatronFieldLine]) -> String {
    match refusal {
        PatronRefusal::FormStale => t.get("patron-template-stale"),
        PatronRefusal::Template(problem) => match problem {
            PatronTemplateProblem::Sections | PatronTemplateProblem::SectionName => {
                t.get(refusal.message_key())
            }
            PatronTemplateProblem::Label(entry)
            | PatronTemplateProblem::Help(entry)
            | PatronTemplateProblem::Starting(entry)
            | PatronTemplateProblem::Demand(entry)
            | PatronTemplateProblem::Twice(entry) => {
                t.get_with(refusal.message_key(), "name", &field_name(t, entry, fields))
            }
        },
        _ => t.get(refusal.message_key()),
    }
}

/// The form after a button that only changes it, with the focus on what moved.
fn rearranged(t: &I18n, mut draft: Draft) -> Answer {
    let changed = draft.apply();
    let last = draft.template.sections.len().saturating_sub(1);
    let focus = match draft.action {
        Action::MoveField { entry, up } => {
            let way = if up { "campo-sobe" } else { "campo-desce" };
            Some(format!("{way}/{entry}"))
        }
        // The section at the top has no "Up", and the one at the end has no "Down".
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
    let said = match draft.action {
        Action::Keep => None,
        _ if focus.is_some() => None,
        Action::NewSection => Some("form-templates-section-added"),
        Action::RemoveSection(_) => Some("patron-template-section-removed"),
        _ if changed => Some("form-templates-moved"),
        _ => Some("patron-template-nothing-moved"),
    };
    Answer {
        draft: Some(draft),
        notice: said.map(|key| (t.get(key), false)),
        focus,
    }
}
