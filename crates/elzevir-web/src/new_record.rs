// SPDX-License-Identifier: GPL-3.0-or-later
//! The blank forms that create a family or an Instance, with what carries over from the
//! previous record (docs/specs/catalog/record-creation.md, items 13 to 19).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::basic_records::is_basic;
use elzevir_app::catalog::{CatalogReadError, NewIdentifier, NewInstance, NewRecord};
use elzevir_app::description::printed_book;
use elzevir_app::drafts::approved;
use elzevir_app::export::stored_record;
use elzevir_app::listing::{ScanCode, scanned_isbn};
use elzevir_app::record_defaults::{RecordDefaults, TEXT, content_of};
use elzevir_app::source_servers::ServerRecords;
use elzevir_app::staff::Permission;
use elzevir_data::bibframe;
use elzevir_domain::catalog::{IdentifierKind, InstanceId, WorkId};
use elzevir_domain::statement::{Description, EntityKind, EntityRef, Statement};
use elzevir_web_templates::{DraftNote, DraftStation, FormPart, FormSection, I18n, NewRecordForm};
use serde::Deserialize;

use crate::form_sections::{instance_sections, work_sections};
use crate::form_templates::lens::Lenses;
use crate::host_field::{ChosenHost, new_instance_sections};
use crate::record_defaults::{self, mark_defaults};
use crate::record_fields::joined;
use crate::record_form::is_filled;
use crate::source_servers::station_sources;
use crate::staff::current_session;
use crate::{AppState, render};

/// The parts of a Work that carry over to the next new family (item 17).
const CARRIED_WORK: &[&str] = &["Classes", "Languages", "Subjects"];
/// The parts of an Instance that carry over to the next new family (item 17).
const CARRIED_INSTANCE: &[&str] = &["Classes", "Publisher", "Place", "Date"];

/// Query string of a new family's form.
#[derive(Deserialize)]
pub(crate) struct NewFamilyParams {
    /// The Instance created before, whose values carry over.
    from: Option<i64>,
    /// A scanned ISBN the new family starts with (docs/specs/catalog/barcode-scan.md, item 10).
    isbn: Option<String>,
    /// The key of an approved draft the family starts from
    /// (docs/specs/catalog/capture-station.md, item 8).
    rascunho: Option<String>,
    /// `obra`: only the Work of the draft (docs/specs/catalog/copy-cataloging.md, item 27e).
    so: Option<String>,
    /// "New part": the Instance the new family is contained in
    /// (docs/specs/catalog/parts-and-host.md, item 23).
    parte_de: Option<i64>,
    /// The content type whose default values the new family starts with, chosen in the
    /// form; what the previous record gives is then left out (item 41).
    comecar: Option<String>,
    /// The record template to draw the form by, before it is remembered
    /// (docs/specs/catalog/record-templates.md, item 1b).
    modelo: Option<String>,
}

/// The catalog with the form of a new family open in it (item 21a).
const IN_CATALOG: &str = "/equipe/acervo?novo=registro";

/// Whether the browser goes to the address, as from the "New" menu, and does not read it as a
/// part of the catalog. Only a browser that opens a page accepts XHTML; the header that says it
/// outright, `Sec-Fetch-Dest`, is not sent to a library's own network without TLS.
fn opened_as_page(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT)
        .and_then(|accept| accept.to_str().ok())
        .is_some_and(|accept| accept.contains("application/xhtml+xml"))
}

/// `GET /equipe/acervo/nova?from=&isbn=`: the form of a new family (items 14 and 17).
pub(crate) async fn new_family(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<NewFamilyParams>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    if opened_as_page(&headers) {
        return Redirect::to(IN_CATALOG).into_response();
    }
    let lenses = Lenses::load(&state, None, params.modelo.clone()).await;
    if let Some(key) = &params.rascunho {
        if params.so.as_deref() == Some("obra") {
            return drafted_work(&state, key, &lenses);
        }
        return drafted_family(&state, &headers, key, &lenses).await;
    }
    let lenses = lenses.fresh(&state);
    let sets = match record_defaults::kept(&state).await {
        Ok(sets) => sets,
        Err(response) => return *response,
    };
    if let Some(host) = params.parte_de {
        return new_part(&state, &headers, InstanceId(host), &sets, &lenses).await;
    }
    let previous = match params.from.filter(|_| params.comecar.is_none()) {
        Some(id) => match read(&state, InstanceId(id)).await {
            Ok(record) => record,
            Err(response) => return response,
        },
        None => None,
    };
    let t = &state.inner.i18n;
    let content = params
        .comecar
        .as_deref()
        .or_else(|| previous.as_ref().and_then(content_of))
        .unwrap_or(TEXT);
    let defaults = record_defaults::of(&sets, content);
    let start = defaults.cloned().unwrap_or_else(blank);
    let inherited = previous.is_some();
    let mut start = match &previous {
        Some(previous) => carried_over(previous, start),
        None => start,
    };
    // Checked again here: only a valid ISBN is taken, as its 13 digits.
    let isbn = params.isbn.as_deref().and_then(scanned_isbn);
    if let Some(isbn) = &isbn {
        start.instance.identifiers = vec![NewIdentifier {
            kind: IdentifierKind::Isbn,
            value: isbn.clone(),
            qualifier: None,
        }];
    }
    let mut form = family_form(t, &start, inherited, None, defaults);
    form.starts = record_defaults::starts(t, &sets, content);
    form.keeps_defaults = keeps_defaults(&state, &headers);
    // A scanned ISBN the catalog lacks is looked up in the sources at once (item 6).
    form.station = station(&state, &headers, isbn);
    draw(&mut form, &lenses, &start);
    render(&form)
}

/// The new family can offer source search, photo intake or both.
fn station(state: &AppState, headers: &HeaderMap, isbn: Option<String>) -> Option<DraftStation> {
    let photos = state.photos.is_open();
    let sources = current_session(state, headers).and_then(|session| {
        station_sources(state, session.identity.id, ServerRecords::Bibliographic)
    });
    if !photos && sources.is_none() {
        return None;
    }
    let asks = sources
        .as_ref()
        .is_some_and(|sources| !sources.slots.is_empty());
    Some(DraftStation {
        photos,
        auto: asks && isbn.is_some(),
        sources,
        isbn: isbn.unwrap_or_default(),
    })
}

/// Query string of a form that a draft may fill.
#[derive(Deserialize)]
pub(crate) struct FromDraft {
    /// The key of the draft.
    pub(crate) rascunho: Option<String>,
    /// The record template to draw the form by, before it is remembered
    /// (docs/specs/catalog/record-templates.md, item 1b).
    pub(crate) modelo: Option<String>,
}

/// What a form takes from a draft.
pub(crate) struct Drafted {
    /// The values the fields start with.
    pub(crate) start: NewRecord,
    /// Where they came from.
    pub(crate) note: DraftNote,
}

/// The draft kept under `key`, or the answer that says it is gone.
pub(crate) fn drafted(state: &AppState, key: &str) -> Result<Drafted, Box<Response>> {
    let Some(draft) = state.drafts.as_ref().and_then(|drafts| drafts.kept(key)) else {
        let gone = (StatusCode::NOT_FOUND, state.inner.i18n.get("draft-expired"));
        return Err(Box::new(gone.into_response()));
    };
    let start =
        approved(&draft).map_err(|_| Box::new(StatusCode::UNPROCESSABLE_ENTITY.into_response()))?;
    let source = draft.origin.split_once(':');
    Ok(Drafted {
        start,
        note: DraftNote {
            key: key.to_owned(),
            source: source
                .map_or(draft.origin.as_str(), |(_, name)| name)
                .to_owned(),
            duplicates: Vec::new(),
            work: None,
            basic: is_basic(&draft.origin),
            left_out: joined(draft.left_out().iter().map(|name| {
                let label = bibframe::property(name).map_or(name.as_str(), |found| found.label);
                state.inner.i18n.ontology(name, label)
            })),
        },
    })
}

/// The form of a new family filled from the draft kept under `key`, with the ISBNs the
/// catalog already has (docs/specs/catalog/capture-station.md, items 11 and 12).
async fn drafted_family(
    state: &AppState,
    headers: &HeaderMap,
    key: &str,
    lenses: &Lenses,
) -> Response {
    let Drafted { start, mut note } = match drafted(state, key) {
        Ok(drafted) => drafted,
        Err(refused) => return *refused,
    };
    let isbns: Vec<String> = start
        .instance
        .identifiers
        .iter()
        .filter(|identifier| identifier.kind == IdentifierKind::Isbn)
        .filter_map(|identifier| scanned_isbn(&identifier.value))
        .collect();
    let listing = Arc::clone(&state.inner.staff_ports.listing);
    let duplicates = tokio::task::spawn_blocking(move || {
        isbns
            .into_iter()
            .map(|isbn| {
                let found = listing.scanned(ScanCode::Isbn(&isbn))?;
                Ok(found.map(|_| isbn))
            })
            .collect::<Result<Vec<_>, CatalogReadError>>()
    })
    .await;
    let Ok(Ok(duplicates)) = duplicates else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let mut form = family_form(t, &start, false, None, None);
    form.station = station(state, headers, None);
    note.duplicates = duplicates.into_iter().flatten().collect();
    form.draft = Some(note);
    draw(&mut form, lenses, &start);
    render(&form)
}

/// The form of a new Work with no Instance, filled from the draft kept under `key`
/// (docs/specs/catalog/copy-cataloging.md, item 27e).
fn drafted_work(state: &AppState, key: &str, lenses: &Lenses) -> Response {
    let Drafted { start, note } = match drafted(state, key) {
        Ok(drafted) => drafted,
        Err(refused) => return *refused,
    };
    let t = &state.inner.i18n;
    let mut form = family_form(t, &start, false, None, None);
    form.parts.retain(|part| part.name == "work");
    "/equipe/acervo/obras".clone_into(&mut form.endpoint);
    form.create = "work";
    form.heading_key = "new-lone-work-heading";
    form.draft = Some(note);
    draw(&mut form, lenses, &start);
    render(&form)
}

/// Draws the form of a new record by the template for what it starts as
/// (docs/specs/catalog/record-templates.md, item 1d).
pub(crate) fn draw(form: &mut NewRecordForm<'_>, lenses: &Lenses, start: &NewRecord) {
    form.lens = lenses.draw(
        form.t,
        &mut form.parts,
        &start.work_description,
        &start.instance.description,
    );
}

/// "New part" (docs/specs/catalog/parts-and-host.md, item 23): a blank family whose
/// "Contained in" already names `host`, as Koha's "New child record" does; nothing of the
/// previous record carries over.
async fn new_part(
    state: &AppState,
    headers: &HeaderMap,
    host: InstanceId,
    sets: &[RecordDefaults],
    lenses: &Lenses,
) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let found =
        tokio::task::spawn_blocking(move || crate::item_move::record(&*catalog, host)).await;
    let chosen = match found {
        Ok(Ok(Some(found))) => ChosenHost {
            id: found.id,
            title: found.title,
        },
        Ok(Ok(None)) => return (StatusCode::NOT_FOUND, "no such record").into_response(),
        _ => return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response(),
    };
    let t = &state.inner.i18n;
    let defaults = record_defaults::of(sets, TEXT);
    let start = defaults.cloned().unwrap_or_else(blank);
    let mut form = family_form(t, &start, false, Some(chosen), defaults);
    form.heading_key = "new-part-heading";
    form.station = station(state, headers, None);
    draw(&mut form, lenses, &start);
    render(&form)
}

/// Query string of a new Instance's form.
#[derive(Deserialize)]
pub(crate) struct NewInstanceParams {
    /// `1`: the form starts as a copy of Instance `{id}` (item 22).
    #[serde(default)]
    copiar: Option<u8>,
    /// The record template to draw the form by, before it is remembered
    /// (docs/specs/catalog/record-templates.md, item 1b).
    modelo: Option<String>,
}

/// `GET /equipe/acervo/instancia/{id}/nova`: the form of a new Instance of the Work of
/// Instance `{id}`, with its title and category (item 13), or with everything of it but
/// its identifiers when `copiar=1` (item 22).
pub(crate) async fn new_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<NewInstanceParams>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let source = match read(&state, InstanceId(id)).await {
        Ok(Some(record)) => record,
        Ok(None) => return (StatusCode::NOT_FOUND, "no such record").into_response(),
        Err(response) => return response,
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(Some(view))) =
        tokio::task::spawn_blocking(move || catalog.instance(InstanceId(id))).await
    else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let copy = params.copiar == Some(1);
    // A copy opens as the record it copies does.
    let mut lenses = Lenses::load(&state, copy.then_some(InstanceId(id)), params.modelo).await;
    if !copy {
        lenses = lenses.fresh(&state);
    }
    let work = source.work_description.clone();
    let start = if copy {
        copied(source)
    } else {
        let mut start = blank();
        start.work_description.classes = source.work_description.classes;
        start.instance.title.clone_from(&source.instance.title);
        start.instance.description.classes = source.instance.description.classes;
        start
    };
    let t = &state.inner.i18n;
    let mut form = NewRecordForm {
        t,
        endpoint: format!("/equipe/acervo/obra/{}/instancias", view.work.0),
        create: "instance",
        heading_key: if copy {
            "new-instance-copy-heading"
        } else {
            "new-instance-heading"
        },
        submit_key: "new-create",
        parts: vec![FormPart {
            name: "instance",
            heading_key: "new-instance-part",
            sections: instance_sections(t, &start),
        }],
        station: None,
        draft: None,
        authority_station: None,
        relation: None,
        starts: Vec::new(),
        lens: None,
        keeps_defaults: false,
    };
    form.lens = lenses.draw(t, &mut form.parts, &work, &start.instance.description);
    render(&form)
}

/// `GET /equipe/acervo/obra/{id}/nova-instancia`: the form of a first Instance for a Work
/// left without one (docs/specs/catalog/moving.md, item 27), or for one that a draft
/// belongs to (docs/specs/catalog/copy-cataloging.md, item 27b).
pub(crate) async fn new_instance_of_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<FromDraft>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let described = Arc::clone(&state.inner.staff_ports.statements);
    let read = tokio::task::spawn_blocking(move || {
        let work = EntityRef {
            entity: EntityKind::Work,
            id,
        };
        let title = catalog.work_title(WorkId(id))?;
        Ok::<_, CatalogReadError>(title.map(|title| (title, described.description(work))))
    });
    let (title, work) = match read.await {
        Ok(Ok(Some((title, Ok(work))))) => (title, work),
        Ok(Ok(None)) => return (StatusCode::NOT_FOUND, "no such work").into_response(),
        _ => return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response(),
    };
    let (mut start, draft) = if let Some(key) = &params.rascunho {
        match drafted(&state, key) {
            Ok(Drafted { start, mut note }) => {
                note.work = Some(title);
                (start, Some(note))
            }
            Err(refused) => return *refused,
        }
    } else {
        let mut start = blank();
        start.instance.title = title;
        (start, None)
    };
    // The template goes by the Work that is there, not by what the form starts with.
    start.work_description = work;
    let mut lenses = Lenses::load(&state, None, params.modelo).await;
    if draft.is_none() {
        lenses = lenses.fresh(&state);
    }
    let t = &state.inner.i18n;
    let mut form = NewRecordForm {
        t,
        endpoint: format!("/equipe/acervo/obra/{id}/instancias"),
        create: "instance",
        heading_key: "new-instance-heading",
        submit_key: "new-create",
        parts: vec![FormPart {
            name: "instance",
            heading_key: "new-instance-part",
            sections: instance_sections(t, &start),
        }],
        station: None,
        draft,
        authority_station: None,
        relation: None,
        starts: Vec::new(),
        lens: None,
        keeps_defaults: false,
    };
    draw(&mut form, &lenses, &start);
    render(&form)
}

/// The answer when the request has no session (to the login) or no cataloguing
/// permission (403); `None` when it may have the form.
pub(crate) fn refused(state: &AppState, headers: &HeaderMap) -> Option<Response> {
    let Some(session) = current_session(state, headers) else {
        return Some(Redirect::to("/equipe/login").into_response());
    };
    (!session.identity.can(Permission::Cataloguing)).then(|| StatusCode::FORBIDDEN.into_response())
}

pub(crate) async fn read(
    state: &AppState,
    instance: InstanceId,
) -> Result<Option<NewRecord>, Response> {
    let records = Arc::clone(&state.inner.staff_ports.records);
    match tokio::task::spawn_blocking(move || stored_record(&*records, instance)).await {
        Ok(Ok(stored)) => Ok(stored.map(|stored| stored.record)),
        Ok(Err(_)) | Err(_) => {
            Err((StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response())
        }
    }
}

/// An empty family, starting as a printed book ([`printed_book`]).
pub(crate) fn blank() -> NewRecord {
    let (work_description, instance_description) = printed_book();
    NewRecord {
        work_title: String::new(),
        work_description,
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: Vec::new(),
        subjects: Vec::new(),
        instance: NewInstance {
            description: instance_description,
            ..NewInstance::default()
        },
        items: elzevir_app::catalog::RecordItems::default(),
        source: None,
    }
}

/// A family that says nothing, for the fields of its form alone.
pub(crate) fn blank_of_nothing() -> NewRecord {
    let mut nothing = blank();
    nothing.work_description = Description::default();
    nothing.instance.description = Description::default();
    nothing
}

/// The Instance properties a copy leaves out (item 22): its identifiers name that
/// Instance alone, and its administrative metadata (control number, dates) describes the
/// record it came from.
const NOT_COPIED: &[&str] = &["identifiedBy", "adminMetadata"];

/// A new Instance like the one of `source` (item 22): every field but [`NOT_COPIED`] and
/// its identifiers, and without Items, which a form never holds.
fn copied(mut source: NewRecord) -> NewRecord {
    source.instance.identifiers.clear();
    source
        .instance
        .description
        .statements
        .retain(|statement| !NOT_COPIED.contains(&statement.property.as_str()));
    source.items = elzevir_app::catalog::RecordItems::default();
    source.source = None;
    source
}

/// Whether the operator may keep the form's values as defaults (item 38).
fn keeps_defaults(state: &AppState, headers: &HeaderMap) -> bool {
    current_session(state, headers).is_some_and(|session| record_defaults::offered(state, &session))
}

/// What the next family starts with after `previous` (item 17), over `start`, which the
/// default values of its content type may have filled: they stay where the previous
/// record is empty (item 42).
fn carried_over(previous: &NewRecord, mut start: NewRecord) -> NewRecord {
    let content = |statement: &&Statement| statement.property == "content";
    let carried = previous.work_description.statements.iter().filter(content);
    let mut statements: Vec<_> = carried.cloned().collect();
    start
        .work_description
        .statements
        .retain(|statement| !content(&statement));
    statements.append(&mut start.work_description.statements);
    start.work_description = Description {
        classes: previous.work_description.classes.clone(),
        statements,
    };
    if !previous.languages.is_empty() {
        start.languages.clone_from(&previous.languages);
    }
    if !previous.subjects.is_empty() {
        start.subjects.clone_from(&previous.subjects);
    }
    start
        .instance
        .description
        .classes
        .clone_from(&previous.instance.description.classes);
    for (field, carried) in [
        (&mut start.instance.publisher, &previous.instance.publisher),
        (&mut start.instance.place, &previous.instance.place),
        (&mut start.instance.date, &previous.instance.date),
    ] {
        if carried.is_some() {
            field.clone_from(carried);
        }
    }
    start
}

/// Marks the filled fields that carried over, until the cataloguer confirms them, with
/// the message `mark_key` that says where from; `None` marks nothing.
pub(crate) fn mark(
    carried: &[&str],
    mut sections: Vec<FormSection>,
    mark_key: Option<&'static str>,
) -> Vec<FormSection> {
    for field in sections.iter_mut().flat_map(|section| &mut section.fields) {
        // A value the defaults gave says so instead (item 43).
        if field.inherited.is_none() {
            field.inherited =
                mark_key.filter(|_| is_filled(field) && carried.contains(&field.change));
        }
    }
    sections
}

fn family_form<'a>(
    t: &'a I18n,
    start: &NewRecord,
    inherited: bool,
    host: Option<ChosenHost>,
    defaults: Option<&NewRecord>,
) -> NewRecordForm<'a> {
    let mark_key = inherited.then_some("edit-inherited");
    let mut work = work_sections(t, start);
    // The Instance's title is left empty: it takes the Work's (item 9).
    let mut instance = new_instance_sections(t, start, host);
    if let Some(defaults) = defaults {
        let blank = blank();
        work = mark_defaults(work, &work_sections(t, defaults), &work_sections(t, &blank));
        instance = mark_defaults(
            instance,
            &instance_sections(t, defaults),
            &instance_sections(t, &blank),
        );
    }
    let work = mark(CARRIED_WORK, work, mark_key);
    let instance = mark(CARRIED_INSTANCE, instance, mark_key);
    NewRecordForm {
        t,
        endpoint: "/equipe/acervo/nova".to_owned(),
        create: "family",
        heading_key: "new-family-heading",
        submit_key: "new-create",
        parts: vec![
            FormPart {
                name: "work",
                heading_key: "new-work-part",
                sections: work,
            },
            FormPart {
                name: "instance",
                heading_key: "new-instance-part",
                sections: instance,
            },
        ],
        station: None,
        draft: None,
        authority_station: None,
        relation: None,
        starts: Vec::new(),
        lens: None,
        keeps_defaults: false,
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::catalog::NewNote;
    use elzevir_domain::catalog::NoteKind;
    use elzevir_domain::statement::Value;

    use super::*;

    #[test]
    fn only_a_browser_that_opens_the_address_goes_to_the_catalog() {
        let mut headers = HeaderMap::new();
        assert!(!opened_as_page(&headers));
        headers.insert(header::ACCEPT, "text/html".parse().unwrap());
        assert!(!opened_as_page(&headers));
        let browser = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";
        headers.insert(header::ACCEPT, browser.parse().unwrap());
        assert!(opened_as_page(&headers));
    }

    #[test]
    fn a_copied_instance_keeps_everything_but_its_identifiers() {
        let mut source = blank();
        source.instance.title = "Dom Casmurro".to_owned();
        source.instance.edition = Some("2. ed.".to_owned());
        source.instance.identifiers.push(NewIdentifier {
            kind: IdentifierKind::Isbn,
            value: "9788535910667".to_owned(),
            qualifier: None,
        });
        source.instance.notes.push(NewNote {
            visibility: None,
            kind: NoteKind::General,
            text: "Inclui índice.".to_owned(),
        });
        let literal = |text: &str| Value::Literal {
            text: text.to_owned(),
            language: None,
        };
        for (property, text) in [
            ("identifiedBy", "T1"),
            ("dimensions", "21 cm"),
            ("adminMetadata", "000465738"),
        ] {
            source.instance.description.statements.push(Statement {
                property: property.to_owned(),
                value: literal(text),
            });
        }
        let copy = copied(source.clone());
        assert!(copy.instance.identifiers.is_empty());
        let mut expected = source.instance;
        expected.identifiers.clear();
        expected
            .description
            .statements
            .retain(|statement| statement.property == "dimensions");
        assert_eq!(copy.instance, expected);
    }

    #[test]
    fn the_carried_over_parts_are_the_ones_the_form_names() {
        // Each name is a field change of the profile, or the mark would never show.
        let t = I18n::english().unwrap();
        let start = blank();
        let form = family_form(&t, &start, false, None, None);
        let changes = |name: &str| -> Vec<&str> {
            form.parts
                .iter()
                .find(|part| part.name == name)
                .unwrap()
                .sections
                .iter()
                .flat_map(|section| &section.fields)
                .map(|field| field.change)
                .collect()
        };
        for carried in CARRIED_WORK {
            assert!(changes("work").contains(carried), "{carried}");
        }
        for carried in CARRIED_INSTANCE {
            assert!(changes("instance").contains(carried), "{carried}");
        }
    }
}
