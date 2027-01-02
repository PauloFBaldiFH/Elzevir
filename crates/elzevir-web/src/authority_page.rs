// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of an authority, and the one that makes an authority
//! (docs/specs/catalog/authorities.md, items 105 to 111).

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_own_relations::ShownRelation;
use elzevir_app::authority_page::{
    AuthorityDescription, AuthorityNote, AuthorityPage, AuthorityText, NewAuthority, checked,
    checked_heading,
};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed, FieldError};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::catalog::{AgentId, SubjectId, SubjectKind};
use elzevir_web_templates::{
    AuthorityClassOption, AuthorityPageView, AuthorityRefusedView, AuthorityRelationsView,
    AuthorityTextField, I18n, RecordLines, StoredAuthorityView,
};
use serde::Deserialize;

use crate::authority_impact::catalog_of;
use crate::icons::subject_icon;
use crate::new_record::refused;
use crate::record_form::{subject_kind, subject_names};
use crate::security::tokens_match;
use crate::staff::current_session;
use crate::{AppState, render};

/// Where an authority is made.
pub(crate) const NEW: &str = "/equipe/acervo/autoridades/nova";

/// The page of `authority`.
pub(crate) fn address(authority: LinkedAuthority) -> String {
    format!("{}/ficha", base(authority))
}

pub(crate) fn base(authority: LinkedAuthority) -> String {
    match authority {
        LinkedAuthority::Agent(id) => format!("/equipe/acervo/autoridade/{}", id.0),
        LinkedAuthority::Subject(id) => format!("/equipe/acervo/assunto/{}", id.0),
    }
}

/// What the address of a page carries: the name to start with, or that the save was stored.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageQuery {
    #[serde(default)]
    nome: String,
    #[serde(default)]
    salvo: Option<u8>,
}

/// A stored authority as its page reads it.
pub(crate) struct Stored {
    /// What its page shows.
    pub(crate) page: AuthorityPage,
    /// Its relations.
    pub(crate) relations: Vec<ShownRelation>,
}

/// What the form sent.
#[derive(Debug, Default, PartialEq, Eq)]
struct Typed {
    csrf: String,
    version: Option<i64>,
    class: String,
    heading: Option<String>,
    thesaurus: String,
    text: AuthorityText,
}

/// One entry on each line that says something.
fn lines(value: &str) -> impl Iterator<Item = String> + '_ {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
}

fn typed(pairs: Vec<(String, String)>) -> Typed {
    let mut form = Typed::default();
    for (name, value) in pairs {
        match name.as_str() {
            "csrf" => form.csrf = value,
            "version" => form.version = value.parse().ok(),
            "classe" => form.class = value,
            "nome" => form.heading = Some(value),
            "tesauro" => form.thesaurus = value.trim().to_owned(),
            "variants" => form.text.variants = lines(&value).collect(),
            // A field that is none of the page's changes nothing.
            name => {
                if let Some(kind) = AuthorityNoteKind::from_name(name) {
                    let notes = lines(&value).map(|text| AuthorityNote { kind, text });
                    form.text.notes.extend(notes);
                }
            }
        }
    }
    form
}

/// Why nothing was saved: beside the fields, and above the form.
#[derive(Debug, Default)]
struct Problem {
    fields: Vec<FieldError>,
    above: Option<AuthorityRefusedView>,
}

impl Problem {
    fn of_fields(fields: Vec<FieldError>) -> Self {
        Self {
            fields,
            above: None,
        }
    }

    fn above(text: String, other: Option<LinkedAuthority>) -> Self {
        Self {
            fields: Vec::new(),
            above: Some(AuthorityRefusedView {
                text,
                other: other.map(address),
            }),
        }
    }

    fn of(&self, t: &I18n, field: &str) -> Option<String> {
        self.fields
            .iter()
            .find(|error| error.field == field)
            .map(|error| t.get(error.message_key))
    }
}

/// The name of a kind of note, and what to write there.
pub(crate) fn note_keys(kind: AuthorityNoteKind) -> (String, Option<&'static str>) {
    match kind {
        AuthorityNoteKind::Source => (
            "authority-note-source".to_owned(),
            Some("authority-note-source-hint"),
        ),
        AuthorityNoteKind::Biography => ("authority-note-biography".to_owned(), None),
        AuthorityNoteKind::Scope => (
            "authority-note-scope".to_owned(),
            Some("authority-note-scope-hint"),
        ),
        AuthorityNoteKind::Staff => (
            "authority-note-staff".to_owned(),
            Some("authority-note-staff-hint"),
        ),
        AuthorityNoteKind::Fact(fact) => (format!("author-fact-{}", fact.name()), None),
    }
}

fn note_field(
    t: &I18n,
    kind: AuthorityNoteKind,
    text: &AuthorityText,
    problem: &Problem,
) -> AuthorityTextField {
    let (label, hint) = note_keys(kind);
    let written: Vec<&str> = text
        .notes
        .iter()
        .filter(|note| note.kind == kind)
        .map(|note| note.text.as_str())
        .collect();
    AuthorityTextField {
        name: kind.name(),
        label: t.get(&label),
        hint: hint.map(|key| t.get(key)),
        rows: rows(written.len()),
        value: written.join("\n"),
        error: problem.of(t, kind.name()),
    }
}

/// Room for what is written and one more line, within reason.
fn rows(written: usize) -> usize {
    written.saturating_add(1).clamp(2, 10)
}

/// What the imported record says, by kind (item 111).
fn record_lines(t: &I18n, record: &AuthorityText) -> Vec<RecordLines> {
    let variants = (!record.variants.is_empty()).then(|| RecordLines {
        label: t.get("authority-page-variants"),
        lines: record.variants.clone(),
    });
    let notes = AuthorityNoteKind::ALL.into_iter().filter_map(|kind| {
        let lines: Vec<String> = record
            .notes
            .iter()
            .filter(|note| note.kind == kind)
            .map(|note| note.text.clone())
            .collect();
        (!lines.is_empty()).then(|| RecordLines {
            label: t.get(&note_keys(kind).0),
            lines,
        })
    });
    variants.into_iter().chain(notes).collect()
}

fn class_text(t: &I18n, page: &AuthorityPage) -> String {
    let class = subject_names(page.kind).map_or_else(String::new, |(_, key)| t.get(key));
    match &page.thesaurus {
        Some(thesaurus) => format!("{class} · {thesaurus}"),
        None => class,
    }
}

fn stored_view(t: &I18n, stored: &Stored) -> StoredAuthorityView {
    let page = &stored.page;
    let works = u64::try_from(page.works).unwrap_or(u64::MAX);
    StoredAuthorityView {
        icon: subject_icon(page.kind),
        class: class_text(t, page),
        version: page.version,
        works: t.get_numbers("authority-list-works", &[("count", works)]),
        catalog: (page.works > 0).then(|| catalog_of(page.authority, &page.heading)),
        renames: page.works == 0,
        history: format!("{}/historico", base(page.authority)),
        record: page
            .record
            .as_ref()
            .map(|record| record_lines(t, record))
            .unwrap_or_default(),
        relations: crate::authority_relations::view(t, page.authority, &stored.relations),
    }
}

/// The page with what `form` holds, for a new authority or for `stored`.
fn view<'a>(
    t: &'a I18n,
    csrf: &'a str,
    stored: Option<&Stored>,
    form: &Typed,
    problem: Problem,
) -> AuthorityPageView<'a> {
    let facts_apply = stored.is_none_or(|stored| stored.page.kind.agent().is_some());
    let fields = |facts: bool| {
        AuthorityNoteKind::ALL
            .into_iter()
            .filter(|kind| kind.of_agents() == facts)
            .map(|kind| note_field(t, kind, &form.text, &problem))
            .collect::<Vec<_>>()
    };
    AuthorityPageView {
        t,
        csrf,
        action: stored.map_or_else(|| NEW.to_owned(), |stored| address(stored.page.authority)),
        title: stored.map_or_else(
            || t.get("authority-new-title"),
            |stored| stored.page.heading.clone(),
        ),
        heading: form.heading.clone().unwrap_or_default(),
        classes: if stored.is_some() {
            Vec::new()
        } else {
            classes(t, &form.class)
        },
        thesaurus: form.thesaurus.clone(),
        variants: AuthorityTextField {
            name: "variants",
            label: t.get("authority-page-variants"),
            hint: Some(t.get("authority-page-variants-hint")),
            rows: rows(form.text.variants.len()),
            value: form.text.variants.join("\n"),
            error: problem.of(t, "variants"),
        },
        notes: fields(false),
        facts: if facts_apply {
            fields(true)
        } else {
            Vec::new()
        },
        heading_error: problem.of(t, "heading"),
        refused: problem.above,
        stored: stored.map(|stored| stored_view(t, stored)),
        saved: false,
    }
}

fn classes(t: &I18n, chosen: &str) -> Vec<AuthorityClassOption> {
    SubjectKind::ALL
        .iter()
        .filter_map(|kind| subject_names(*kind))
        .map(|(value, label)| AuthorityClassOption {
            value,
            label: t.get(label),
            chosen: value == chosen,
        })
        .collect()
}

/// The form as a stored authority fills it.
fn filled(page: &AuthorityPage) -> Typed {
    Typed {
        heading: Some(page.heading.clone()),
        text: page.text.clone(),
        ..Typed::default()
    }
}

pub(crate) async fn read(
    state: &AppState,
    authority: LinkedAuthority,
) -> Result<Option<Stored>, Response> {
    let reader = Arc::clone(&state.inner.staff_ports.authorities);
    match tokio::task::spawn_blocking(move || {
        let Some(page) = reader.authority_page(authority)? else {
            return Ok::<_, CatalogReadError>(None);
        };
        let relations = reader.authority_relations(authority)?;
        Ok(Some(Stored { page, relations }))
    })
    .await
    {
        Ok(Ok(page)) => Ok(page),
        Ok(Err(_)) | Err(_) => {
            Err((StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response())
        }
    }
}

/// `GET /equipe/acervo/autoridades/nova?nome=…` (item 105).
pub(crate) async fn new_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let form = Typed {
        heading: Some(query.nome),
        ..Typed::default()
    };
    render(&view(
        &state.inner.i18n,
        &session.csrf,
        None,
        &form,
        Problem::default(),
    ))
}

/// `GET /equipe/acervo/autoridade/{id}/ficha` (item 106).
pub(crate) async fn agent_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<PageQuery>,
) -> Response {
    show(
        &state,
        &headers,
        LinkedAuthority::Agent(AgentId(id)),
        &query,
    )
    .await
}

/// `GET /equipe/acervo/assunto/{id}/ficha` (item 106).
pub(crate) async fn subject_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<PageQuery>,
) -> Response {
    let authority = LinkedAuthority::Subject(SubjectId(id));
    show(&state, &headers, authority, &query).await
}

async fn show(
    state: &AppState,
    headers: &HeaderMap,
    authority: LinkedAuthority,
    query: &PageQuery,
) -> Response {
    if let Some(refused) = refused(state, headers) {
        return refused;
    }
    let Some(session) = current_session(state, headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    match read(state, authority).await {
        Ok(Some(page)) => {
            let mut shown = view(
                &state.inner.i18n,
                &session.csrf,
                Some(&page),
                &filled(&page.page),
                Problem::default(),
            );
            shown.saved = query.salvo.is_some();
            render(&shown)
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(unavailable) => unavailable,
    }
}

/// The page of `stored` with `relations` in the place of what it has.
pub(crate) fn shown(
    state: &AppState,
    csrf: &str,
    stored: &Stored,
    relations: AuthorityRelationsView,
) -> Response {
    let form = filled(&stored.page);
    let t = &state.inner.i18n;
    let mut page = view(t, csrf, Some(stored), &form, Problem::default());
    if let Some(stored) = &mut page.stored {
        stored.relations = relations;
    }
    render(&page)
}

/// The fields a form sent, each with its name.
pub(crate) type Fields = Vec<(String, String)>;

/// The fields of a form, its token and the account that may send it.
#[expect(clippy::result_large_err, reason = "the error is the answer itself")]
pub(crate) fn sent_by(
    state: &AppState,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<(Fields, String, StaffId), Response> {
    let pairs: Fields =
        serde_urlencoded::from_bytes(body).map_err(|_| StatusCode::BAD_REQUEST.into_response())?;
    let token = pairs.iter().find(|(name, _)| name == "csrf");
    let token = token.map(|(_, value)| value.clone()).unwrap_or_default();
    let (_, actor) = sent(state, headers, body)?;
    Ok((pairs, token, actor))
}

/// The form read and the session that may send it.
#[expect(clippy::result_large_err, reason = "the error is the answer itself")]
fn sent(state: &AppState, headers: &HeaderMap, body: &Bytes) -> Result<(Typed, StaffId), Response> {
    let Some(session) = current_session(state, headers) else {
        return Err(Redirect::to("/equipe/login").into_response());
    };
    let pairs =
        serde_urlencoded::from_bytes(body).map_err(|_| StatusCode::BAD_REQUEST.into_response())?;
    let form = typed(pairs);
    if !tokens_match(&session.csrf, &form.csrf) || !session.identity.can(Permission::Cataloguing) {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    Ok((form, session.identity.id))
}

/// The page again with what was typed and why it was not saved (item 110).
fn again(
    state: &AppState,
    stored: Option<&Stored>,
    form: &Typed,
    status: StatusCode,
    problem: Problem,
) -> Response {
    let page = view(&state.inner.i18n, &form.csrf, stored, form, problem);
    let mut response = render(&page);
    *response.status_mut() = status;
    response
}

/// The new authority `form` asks for.
fn asked(t: &I18n, form: &Typed) -> Result<NewAuthority, Problem> {
    let kind = subject_kind(&form.class)
        .ok_or_else(|| Problem::above(t.get("authority-page-error-class"), None))?;
    // What the class has no place for is said, and never dropped in silence.
    if kind.agent().is_some() && !form.thesaurus.is_empty() {
        return Err(Problem::above(
            t.get("authority-page-error-thesaurus"),
            None,
        ));
    }
    if kind.agent().is_none() && form.text.notes.iter().any(|note| note.kind.of_agents()) {
        return Err(Problem::above(t.get("authority-page-error-facts"), None));
    }
    let typed_heading = form.heading.as_deref().unwrap_or_default();
    let heading = checked_heading(typed_heading);
    let text = checked(kind, typed_heading, &form.text);
    match (heading, text) {
        (Ok(heading), Ok(text)) => Ok(NewAuthority {
            kind,
            heading,
            thesaurus: (!form.thesaurus.is_empty()).then(|| form.thesaurus.clone()),
            text,
        }),
        (heading, text) => Err(Problem::of_fields(
            heading
                .err()
                .into_iter()
                .chain(text.err().unwrap_or_default())
                .collect(),
        )),
    }
}

/// `POST /equipe/acervo/autoridades/nova` (item 105).
pub(crate) async fn make(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (form, actor) = match sent(&state, &headers, &body) {
        Ok(sent) => sent,
        Err(response) => return response,
    };
    match asked(&state.inner.i18n, &form) {
        Ok(new) => {
            let edit = Edit::MakeAuthority(Box::new(new));
            save(&state, actor, edit, None, &form).await
        }
        Err(problem) => again(
            &state,
            None,
            &form,
            StatusCode::UNPROCESSABLE_ENTITY,
            problem,
        ),
    }
}

/// `POST /equipe/acervo/autoridade/{id}/ficha` (items 106 to 111).
pub(crate) async fn describe_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Bytes,
) -> Response {
    describe(&state, &headers, LinkedAuthority::Agent(AgentId(id)), &body).await
}

/// `POST /equipe/acervo/assunto/{id}/ficha` (items 106 to 111).
pub(crate) async fn describe_subject(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Bytes,
) -> Response {
    let authority = LinkedAuthority::Subject(SubjectId(id));
    describe(&state, &headers, authority, &body).await
}

async fn describe(
    state: &AppState,
    headers: &HeaderMap,
    authority: LinkedAuthority,
    body: &Bytes,
) -> Response {
    let (form, actor) = match sent(state, headers, body) {
        Ok(sent) => sent,
        Err(response) => return response,
    };
    let Some(version) = form.version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let stored = match read(state, authority).await {
        Ok(Some(stored)) => stored,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(unavailable) => return unavailable,
    };
    let heading = form.heading.as_deref().map(checked_heading).transpose();
    let named = form.heading.as_deref().unwrap_or(&stored.page.heading);
    let text = checked(stored.page.kind, named, &form.text);
    let (heading, text) = match (heading, text) {
        // The name is sent with every save; the log keeps it only when it changed.
        (Ok(heading), Ok(text)) => (heading.filter(|name| *name != stored.page.heading), text),
        (heading, text) => {
            let fields = heading
                .err()
                .into_iter()
                .chain(text.err().unwrap_or_default());
            let problem = Problem::of_fields(fields.collect());
            let status = StatusCode::UNPROCESSABLE_ENTITY;
            return again(state, Some(&stored), &form, status, problem);
        }
    };
    let edit = Edit::DescribeAuthority(Box::new(AuthorityDescription {
        authority,
        version,
        heading,
        text,
    }));
    save(state, actor, edit, Some(&stored), &form).await
}

async fn save(
    state: &AppState,
    actor: StaffId,
    edit: Edit,
    stored: Option<&Stored>,
    form: &Typed,
) -> Response {
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    match tokio::task::spawn_blocking(move || editor.apply(actor, edit)).await {
        Ok(Ok(CatalogOutput::AuthorityWritten { authority, .. })) => {
            Redirect::to(&format!("{}?salvo=1", address(authority))).into_response()
        }
        Ok(Err(EditFailed::Refused(refusal))) => {
            let (status, problem) = refusal_problem(&state.inner.i18n, &refusal);
            again(state, stored, form, status, problem)
        }
        Ok(Err(EditFailed::Busy)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "1")],
        )
            .into_response(),
        Ok(Ok(_) | Err(EditFailed::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// Why the catalog refused it, in words, with the authority that stands in the way.
fn refusal_problem(t: &I18n, refusal: &CatalogRefusal) -> (StatusCode, Problem) {
    let taken = |key: &str, heading: &str, other: LinkedAuthority| {
        let text = t.get_with(key, "heading", heading);
        (StatusCode::CONFLICT, Problem::above(text, Some(other)))
    };
    match refusal {
        CatalogRefusal::AgentHeadingTaken { heading, other } => taken(
            "authority-page-error-taken",
            heading,
            LinkedAuthority::Agent(*other),
        ),
        CatalogRefusal::SubjectHeadingTaken { heading, other } => taken(
            "authority-page-error-taken",
            heading,
            LinkedAuthority::Subject(*other),
        ),
        CatalogRefusal::VariantIsAnAuthority { heading, other } => {
            taken("authority-page-error-variant-taken", heading, *other)
        }
        CatalogRefusal::AuthorityInUse(heading) => (
            StatusCode::CONFLICT,
            Problem::above(
                t.get_with("authority-page-error-in-use", "heading", heading),
                None,
            ),
        ),
        CatalogRefusal::Stale { .. } => (
            StatusCode::CONFLICT,
            Problem::above(t.get("authority-page-error-stale"), None),
        ),
        other => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Problem::above(other.to_string(), None),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_of_a_field_is_one_entry() {
        let form = typed(
            [
                ("variants", "Clemens, Samuel\r\n\r\n Twain \n"),
                ("source", "Uma fonte"),
                ("occupation", "Escritor\nJornalista"),
                ("outra", "x"),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .to_vec(),
        );
        assert_eq!(form.text.variants, ["Clemens, Samuel", "Twain"]);
        let notes: Vec<(&str, &str)> = form
            .text
            .notes
            .iter()
            .map(|note| (note.kind.name(), note.text.as_str()))
            .collect();
        assert_eq!(
            notes,
            [
                ("source", "Uma fonte"),
                ("occupation", "Escritor"),
                ("occupation", "Jornalista")
            ]
        );
    }
}
