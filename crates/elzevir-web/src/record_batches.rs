// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing one property in many records at once: the page that asks, the preview and the
//! result (docs/specs/catalog/record-batches.md, items 26 to 33).

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::editing::EditFailed;
use elzevir_app::listing::FamilyHead;
use elzevir_app::record_batches::{
    Action, BatchProperty, ChangeRefusal, MAX_RECORDS, Preview, PreviewFailed, PropertyValue,
    RecordBatchReader, RecordBatchRefusal, RecordChange, SeenRecord, blocks_of, change_all,
    form_change, of_instance, of_work, offered, preview,
};
use elzevir_app::search::SearchScope;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BatchId;
use elzevir_domain::quality::PUBLICATION_PARTS;
use elzevir_domain::statement::EntityKind;
use elzevir_web_templates::{
    FormField, FormSection, I18n, RecordBatchChoice, RecordBatchLeft, RecordBatchPage,
    RecordBatchPreview, RecordBatchResult, RecordBatchRow, RecordBatchValues, url_encode,
};
use serde::{Deserialize, Serialize};

use crate::catalog::CatalogParams;
use crate::editing::{authorize, family_page, instance_changes, work_changes};
use crate::facets::Asked as Search;
use crate::form_sections::{instance_sections, work_sections};
use crate::record_batch_words::{obstacle_key, said, values_text};
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The page's address.
const PAGE: &str = "/equipe/acervo/registros/lote";

/// Largest body: the records of a whole batch with their versions, and the values typed.
const MAX_BODY: usize = 1024 * 1024;

/// The choice that is of no property: whether the public sees the records (item 28).
const SHOWN: &str = "instance.shown";

/// The parameters of this page; every other one says which records.
const OWN: [&str; 3] = ["what", "how", "which"];

/// The addresses of the batches of records.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            PAGE,
            get(form)
                .post(change)
                .layer(DefaultBodyLimit::max(MAX_BODY)),
        )
        .route(
            "/equipe/acervo/registros/lote/previa",
            post(show_preview).layer(DefaultBodyLimit::max(MAX_BODY)),
        )
        .route("/equipe/acervo/registros/lote/{number}", get(result))
}

/// Whether `session` changes many records.
pub(crate) fn changes(state: &AppState, session: &ActiveSession) -> bool {
    state.record_batches.is_some() && session.identity.can(Permission::Cataloguing)
}

/// The address that takes everything a search found or a saved list holds (item 26); `None`
/// for the whole catalog, which is no choice of records.
pub(crate) fn whole(
    state: &AppState,
    session: &ActiveSession,
    params: &CatalogParams,
) -> Option<String> {
    if !changes(state, session) {
        return None;
    }
    if params.asked().is_plain() && !params.misses() {
        let list = params.saved_list()?;
        return Some(format!("{PAGE}?list={}&busca=1", url_encode(&list)));
    }
    let asked = Search {
        path: PAGE,
        ..params.listing()
    };
    Some(format!("{}&busca=1", asked.url()))
}

fn unavailable() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()
}

/// Which records an address names, as it is carried from step to step.
#[derive(Debug, Clone, Default)]
struct Which(Vec<(String, String)>);

impl Which {
    /// From the address of the page: `which` when a step before wrote it, else every
    /// parameter that is not of the page.
    fn of(pairs: Vec<(String, String)>) -> Self {
        let carried = pairs.iter().find(|(name, _)| name == "which");
        if let Some((_, text)) = carried {
            return Self::parse(text);
        }
        Self(
            pairs
                .into_iter()
                .filter(|(name, _)| !OWN.contains(&name.as_str()))
                .collect(),
        )
    }

    fn parse(text: &str) -> Self {
        Self(serde_urlencoded::from_str(text).unwrap_or_default())
    }

    fn text(&self) -> String {
        let pairs: Vec<String> = self
            .0
            .iter()
            .map(|(name, value)| format!("{}={}", url_encode(name), url_encode(value)))
            .collect();
        pairs.join("&")
    }

    /// The numbers of the Works or Instances it names, each once (item 27); none when it
    /// names none. Blocking.
    fn records(
        &self,
        state: &AppState,
        session: &ActiveSession,
        reader: &dyn RecordBatchReader,
        entity: EntityKind,
    ) -> Option<Vec<i64>> {
        let listing = &*state.inner.staff_ports.listing;
        // Every family named: the count refuses too many, and none is left out in silence.
        let mut heads: Vec<FamilyHead> = Vec::new();
        for (name, value) in &self.0 {
            let head = (name == "head").then(|| FamilyHead::from_name(value));
            if let Some(head) = head.flatten()
                && !heads.contains(&head)
            {
                heads.push(head);
            }
        }
        if !heads.is_empty() {
            return Some(blocks_of(&listing.families(&heads).ok()?, entity));
        }
        if !self
            .0
            .iter()
            .any(|(name, value)| name == "busca" && value == "1")
        {
            return Some(Vec::new());
        }
        let params = CatalogParams::from_pairs(&self.0).narrowed(state).ok()?;
        let query = params.asked();
        if query.is_plain() {
            let Some(list) = params.work_list(state, session) else {
                return Some(Vec::new());
            };
            // One more than a batch takes is enough to refuse it.
            let limit = NonZeroUsize::MIN.saturating_add(MAX_RECORDS);
            let lists = &*state.inner.staff_ports.work_lists;
            let heads = lists.heads(list, 0, limit).ok()?;
            return Some(blocks_of(&listing.families(&heads).ok()?, entity));
        }
        let index = &*state.inner.opac.index;
        let mut found = index.matching(&query, SearchScope::Staff).ok()?;
        found.sort_unstable();
        found.dedup();
        Some(if entity == EntityKind::Work {
            let works = reader.works_of(&found).ok()?;
            let works: BTreeSet<i64> = works.into_iter().map(|work| work.0).collect();
            works.into_iter().collect()
        } else {
            found.into_iter().map(|instance| instance.0).collect()
        })
    }
}

/// What the page changes: a property, or whether the public sees the records.
#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Property(BatchProperty),
    Shown,
}

impl What {
    /// Read from `work.subject`, `instance.extent` or [`SHOWN`].
    fn parse(name: &str) -> Option<Self> {
        if name == SHOWN {
            return Some(Self::Shown);
        }
        let (entity, property) = name.split_once('.')?;
        let entity = match entity {
            "work" => EntityKind::Work,
            "instance" => EntityKind::Instance,
            _ => return None,
        };
        BatchProperty::new(entity, property)
            .ok()
            .map(Self::Property)
    }

    const fn entity(self) -> EntityKind {
        match self {
            Self::Property(property) => property.entity(),
            Self::Shown => EntityKind::Instance,
        }
    }

    /// The actions it takes, the most common first (item 28).
    fn actions(self) -> &'static [&'static str] {
        match self {
            Self::Shown => &["show", "hide"],
            Self::Property(property) if property.is_title() => &["replace"],
            Self::Property(property) if property.field().is_some_and(|kind| !kind.has_text()) => {
                &["add", "remove", "swap", "set"]
            }
            Self::Property(_) => &["add", "remove", "swap", "set", "replace"],
        }
    }
}

/// The sections of a blank record of `entity`, which have the field of each property.
fn sections(t: &I18n, entity: EntityKind) -> Vec<FormSection> {
    let blank = crate::new_record::blank_of_nothing();
    if entity == EntityKind::Work {
        work_sections(t, &blank)
    } else {
        instance_sections(t, &blank)
    }
}

/// The fields the record form has for `property`: its own, and the one of its statements.
fn fields(property: BatchProperty, sections: Vec<FormSection>) -> Vec<FormField> {
    let own = form_change(property);
    sections
        .into_iter()
        .flat_map(|section| section.fields)
        .filter(|field| {
            Some(field.change) == own
                || (field.change == "Statements" && field.property == property.name())
        })
        .collect()
}

/// The name of a property on the screen: the ontology's, or that of the field for a part of
/// the publication.
pub(crate) fn property_name(t: &I18n, property: BatchProperty) -> String {
    let name = property.name();
    if name == "type" {
        return t.get("record-batch-type");
    }
    if PUBLICATION_PARTS.contains(&name) {
        let field = fields(property, sections(t, property.entity()));
        if let Some(field) = field.first() {
            return field.label(t);
        }
    }
    elzevir_data::bibframe::property(name)
        .map_or_else(|| name.to_owned(), |known| t.ontology(name, known.label))
}

/// The properties of `entity` as choices, by name.
fn choices(t: &I18n, entity: EntityKind, chosen: &str) -> Vec<RecordBatchChoice> {
    let prefix = if entity == EntityKind::Work {
        "work"
    } else {
        "instance"
    };
    let parts = sections(t, entity);
    let mut choices: Vec<RecordBatchChoice> = offered(entity)
        .into_iter()
        .map(|property| {
            let value = format!("{prefix}.{}", property.name());
            let label = if PUBLICATION_PARTS.contains(&property.name()) {
                fields(property, parts.clone())
                    .first()
                    .map_or_else(|| property.name().to_owned(), |field| field.label(t))
            } else {
                property_name(t, property)
            };
            RecordBatchChoice {
                chosen: value == chosen,
                value,
                label,
            }
        })
        .collect();
    if entity == EntityKind::Instance {
        choices.push(RecordBatchChoice {
            value: SHOWN.to_owned(),
            label: t.get("record-batch-shown"),
            chosen: chosen == SHOWN,
        });
    }
    choices.sort_by_cached_key(|choice| choice.label.to_lowercase());
    choices
}

/// `GET /equipe/acervo/registros/lote` (items 26 to 28).
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !changes(&state, &session) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    let last = |name: &str| {
        let found = pairs.iter().rev().find(|(key, _)| key == name);
        found.map(|(_, value)| value.clone()).unwrap_or_default()
    };
    let (what, how) = (last("what"), last("how"));
    let which = Which::of(pairs);
    let Some((works, instances)) = counted(&state, &session, &which).await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let asked = What::parse(&what);
    let how = asked.map(|asked| {
        let offered = asked.actions();
        offered
            .iter()
            .copied()
            .find(|action| *action == how)
            .unwrap_or(offered.first().copied().unwrap_or("add"))
    });
    let empty = works == 0 && instances == 0;
    let count = |key, number: usize| t.get_numbers(key, &[("count", number as u64)]);
    let page = RecordBatchPage {
        t,
        csrf: &session.csrf,
        which: which.text(),
        empty,
        works: count("record-batch-works", works),
        instances: count("record-batch-instances", instances),
        too_many: too_many(t, asked, works, instances),
        of_work: choices(t, EntityKind::Work, &what),
        of_instance: choices(t, EntityKind::Instance, &what),
        actions: asked.map_or_else(Vec::new, |asked| {
            let actions = asked.actions().iter();
            actions
                .map(|action| RecordBatchChoice {
                    value: (*action).to_owned(),
                    label: t.get(&format!("record-batch-how-{action}")),
                    chosen: how == Some(*action),
                })
                .collect()
        }),
        what,
        how: how.unwrap_or_default(),
        values: asked.zip(how).map(|(asked, how)| values(t, asked, how)),
    };
    render(&page)
}

/// The sentence that refuses more records than a batch takes, of the entity asked or, with
/// none asked, of both.
fn too_many(t: &I18n, asked: Option<What>, works: usize, instances: usize) -> Option<String> {
    let count = match asked.map(What::entity) {
        Some(EntityKind::Work) => works,
        Some(_) => instances,
        None => works.min(instances),
    };
    (count > MAX_RECORDS).then(|| many_text(t, count))
}

fn many_text(t: &I18n, count: usize) -> String {
    t.get_numbers(
        "record-batch-too-many",
        &[("count", count as u64), ("max", MAX_RECORDS as u64)],
    )
}

/// The fields of the value, for the action chosen.
fn values(t: &I18n, asked: What, how: &str) -> RecordBatchValues {
    let What::Property(property) = asked else {
        return RecordBatchValues::None;
    };
    let fields = || fields(property, sections(t, property.entity()));
    match how {
        "replace" => RecordBatchValues::Text,
        "swap" => RecordBatchValues::Two {
            from: fields(),
            to: fields(),
        },
        _ => RecordBatchValues::One(fields()),
    }
}

/// How many Works and Instances `which` names; `None` when the catalog cannot be read.
async fn counted(
    state: &AppState,
    session: &ActiveSession,
    which: &Which,
) -> Option<(usize, usize)> {
    let reader = Arc::clone(state.record_batches.as_ref()?);
    let (state, session, which) = (state.clone(), session.clone(), which.clone());
    tokio::task::spawn_blocking(move || {
        let count = |entity| {
            let records = which.records(&state, &session, &*reader, entity)?;
            Some(records.len())
        };
        Some((count(EntityKind::Work)?, count(EntityKind::Instance)?))
    })
    .await
    .ok()?
}

/// The values of a side of the form, in the record form's own JSON.
type Side = Vec<serde_json::Value>;

/// What the page asks, for the preview and for the change.
#[derive(Debug, Deserialize)]
struct Asked {
    which: String,
    what: String,
    how: String,
    #[serde(default)]
    values: Side,
    #[serde(default)]
    from: Side,
    #[serde(default)]
    to: Side,
    #[serde(default)]
    find: String,
    #[serde(default)]
    with: String,
    #[serde(default)]
    whole: bool,
    /// The records of the preview, with their versions; only the button sends it (item 30).
    #[serde(default)]
    seen: Vec<SeenRecord>,
}

/// Why what is asked is no change, as the key of its message.
type Refused = &'static str;

/// The values typed in the fields of `property`.
fn typed(property: BatchProperty, side: &Side) -> Result<Vec<PropertyValue>, Refused> {
    const UNREADABLE: Refused = "record-batch-error-value";
    let changes = serde_json::Value::Array(side.clone());
    if property.entity() == EntityKind::Work {
        let changes = serde_json::from_value(changes).map_err(|_| UNREADABLE)?;
        work_changes(changes)
            .map(|changes| of_work(property, changes))
            .map_err(|errors| errors.first().map_or(UNREADABLE, |error| error.message_key))
    } else {
        let changes = serde_json::from_value(changes).map_err(|_| UNREADABLE)?;
        instance_changes(changes)
            .map(|changes| of_instance(property, changes))
            .map_err(|errors| errors.first().map_or(UNREADABLE, |error| error.message_key))
    }
}

/// The one value of a side.
fn one(property: BatchProperty, side: &Side) -> Result<PropertyValue, Refused> {
    let mut values = typed(property, side)?;
    match (values.pop(), values.is_empty()) {
        (Some(value), true) => Ok(value),
        (Some(_), false) => Err("record-batch-error-one"),
        (None, _) => Err("record-batch-error-empty"),
    }
}

impl Asked {
    /// The change, checked (items 9 to 17).
    fn change(&self) -> Result<RecordChange, Refused> {
        let property = match What::parse(&self.what).ok_or("record-batch-error-what")? {
            What::Shown => return Ok(RecordChange::ShownToPublic(self.how == "show")),
            What::Property(property) => property,
        };
        let action = match self.how.as_str() {
            "add" => Action::Add(one(property, &self.values)?),
            "remove" => Action::Remove(one(property, &self.values)?),
            "swap" => Action::Swap {
                from: one(property, &self.from)?,
                to: one(property, &self.to)?,
            },
            "set" => Action::Set(typed(property, &self.values)?),
            "replace" => Action::ReplaceText {
                find: self.find.clone(),
                with: self.with.clone(),
                whole: self.whole,
            },
            _ => return Err("record-batch-error-what"),
        };
        let action = Box::new(action);
        RecordChange::Property { property, action }
            .checked()
            .map_err(|refusal| refusal_key(&refusal))
    }
}

fn refusal_key(refusal: &ChangeRefusal) -> Refused {
    match refusal {
        ChangeRefusal::Empty => "record-batch-error-empty",
        ChangeRefusal::NoChange => "record-batch-error-same",
        ChangeRefusal::OneValue => "record-batch-error-one",
        ChangeRefusal::TitleText => "record-batch-error-title",
        ChangeRefusal::NoText => "record-batch-error-no-text",
        ChangeRefusal::TooLong => "record-batch-error-long",
        ChangeRefusal::Field(key) => key,
        ChangeRefusal::WrongValue | ChangeRefusal::Statement(_) => "record-batch-error-value",
    }
}

/// The preview as the page places it, or why there is none.
fn fragment(status: StatusCode, page: &RecordBatchPreview<'_>) -> Response {
    let mut answer = render(page);
    if answer.status() == StatusCode::OK {
        *answer.status_mut() = status;
    }
    answer
}

fn refused(t: &I18n, problem: String) -> Response {
    let page = RecordBatchPreview {
        problem: Some(problem),
        ..RecordBatchPreview::empty(t)
    };
    fragment(StatusCode::UNPROCESSABLE_ENTITY, &page)
}

/// What `asked` would do now, or the answer that says why it cannot be known.
async fn previewed(
    state: &AppState,
    session: &ActiveSession,
    asked: &Asked,
) -> Result<(RecordChange, Preview), Response> {
    let t = &state.inner.i18n;
    let change = asked.change().map_err(|key| refused(t, t.get(key)))?;
    let reader = state.record_batches.clone().ok_or_else(unavailable)?;
    let which = Which::parse(&asked.which);
    let (reading, by, wanted) = (state.clone(), session.clone(), change.clone());
    let read = tokio::task::spawn_blocking(move || {
        let ids = which.records(&reading, &by, &*reader, wanted.entity())?;
        Some(preview(&*reader, &wanted, &ids))
    })
    .await;
    match read {
        Ok(Some(Ok(preview))) if preview.seen.is_empty() => {
            Err(refused(t, t.get("record-batch-none")))
        }
        Ok(Some(Ok(preview))) => Ok((change, preview)),
        Ok(Some(Err(PreviewFailed::TooMany(many)))) => Err(refused(t, many_text(t, many.0))),
        _ => Err(unavailable()),
    }
}

/// The preview drawn, with `problem` above it (item 29).
fn drawn<'a>(
    t: &'a I18n,
    change: &RecordChange,
    preview: &Preview,
    problem: Option<String>,
) -> RecordBatchPreview<'a> {
    let count = |key: &str, number: usize| t.get_numbers(key, &[("count", number as u64)]);
    RecordBatchPreview {
        problem,
        said: Some(said(t, change)),
        changing: (preview.changing > 0).then(|| count("record-batch-changing", preview.changing)),
        right: (preview.right > 0).then(|| count("record-batch-right", preview.right)),
        left: preview
            .left
            .iter()
            .map(|(obstacle, number)| count(obstacle_key(*obstacle), *number))
            .collect(),
        button: (preview.changing > 0).then(|| count("record-batch-do", preview.changing)),
        seen: serde_json::to_string(&preview.seen).unwrap_or_default(),
        rows: preview
            .rows
            .iter()
            .map(|row| RecordBatchRow {
                href: family_page(row.family),
                title: row.title.clone(),
                before: values_text(t, change, &row.before, false),
                after: values_text(t, change, &row.after, true),
            })
            .collect(),
        shown: (preview.changing > preview.rows.len()).then(|| {
            t.get_numbers(
                "record-batch-first",
                &[
                    ("shown", preview.rows.len() as u64),
                    ("count", preview.changing as u64),
                ],
            )
        }),
        t,
    }
}

/// `POST /equipe/acervo/registros/lote/previa`: what would change, with nothing written
/// (item 29).
async fn show_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(asked): Json<Asked>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    match previewed(&state, &session, &asked).await {
        Ok((change, preview)) => {
            let page = drawn(&state.inner.i18n, &change, &preview, None);
            fragment(StatusCode::OK, &page)
        }
        Err(answer) => answer,
    }
}

/// Where the script goes once the batch ended.
#[derive(Serialize)]
struct Done {
    url: String,
}

/// `POST /equipe/acervo/registros/lote`: the change itself (item 30).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(asked): Json<Asked>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let (change, preview) = match previewed(&state, &session, &asked).await {
        Ok(read) => read,
        Err(answer) => return answer,
    };
    if preview.seen != asked.seen {
        let page = drawn(t, &change, &preview, Some(t.get("record-batch-moved")));
        return fragment(StatusCode::CONFLICT, &page);
    }
    if preview.changing == 0 {
        return fragment(StatusCode::OK, &drawn(t, &change, &preview, None));
    }
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let written = tokio::task::spawn_blocking(move || {
        let now = jiff::Timestamp::now();
        change_all(&*editor, actor, &preview.seen, change, now)
    })
    .await;
    match written {
        Ok(Ok(done)) => Json(Done {
            url: format!("{PAGE}/{}", done.batch.0),
        })
        .into_response(),
        Ok(Err(EditFailed::Refused(CatalogRefusal::Batch(RecordBatchRefusal::Change(why))))) => {
            refused(t, t.get(refusal_key(&why)))
        }
        _ => {
            let page = RecordBatchPreview {
                problem: Some(t.get("record-batch-stopped")),
                ..RecordBatchPreview::empty(t)
            };
            fragment(StatusCode::SERVICE_UNAVAILABLE, &page)
        }
    }
}

/// `GET /equipe/acervo/registros/lote/{number}`: what a batch did (item 31).
async fn result(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !changes(&state, &session) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    let Some(reader) = state.record_batches.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let read = tokio::task::spawn_blocking(move || reader.record_batch(BatchId(number))).await;
    let view = match read {
        Ok(Ok(Some(view))) => view,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        _ => return unavailable(),
    };
    let t = &state.inner.i18n;
    let count = |key: &str, number: usize| t.get_numbers(key, &[("count", number as u64)]);
    let right = view
        .asked
        .saturating_sub(view.changed)
        .saturating_sub(view.left.len());
    let when = crate::return_when::moment(
        t,
        view.started
            .to_zoned(state.inner.config.time_zone.clone())
            .datetime(),
    );
    render(&RecordBatchResult {
        t,
        title: t.get_with("record-batch-result", "number", &number.to_string()),
        who: t.get_texts(
            "record-batch-who",
            &[("who", &view.author), ("when", &when)],
        ),
        said: said(t, &view.change),
        asked: count("record-batch-asked", view.asked),
        changed: count("record-batch-changed", view.changed),
        // Of a batch that stopped, the rest was never reached.
        right: (view.finished.is_some() && right > 0)
            .then(|| count("record-batch-was-right", right)),
        stopped: view
            .finished
            .is_none()
            .then(|| count("record-batch-midway", right)),
        left: view
            .left
            .iter()
            .map(|left| RecordBatchLeft {
                href: left.family.map(family_page),
                title: left.title.clone().unwrap_or_else(|| {
                    t.get_with("record-batch-number", "number", &left.block.id.to_string())
                }),
                why: t.get(&format!(
                    "record-batch-why-{}",
                    left.obstacle.name().replace('_', "-")
                )),
            })
            .collect(),
    })
}
