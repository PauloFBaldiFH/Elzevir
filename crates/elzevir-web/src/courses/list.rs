// SPDX-License-Identifier: GPL-3.0-or-later
//! The reading list of a period, as the staff keep it
//! (docs/specs/circulation/course-reserves.md, items 25 to 25e).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::courses::{CourseCommand, CourseError, CourseRefusal, Offering};
use elzevir_app::reading_lists::{
    Asks, Entry, EntryDetails, EntryId, EntryKind, ListChange, Wanted,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::course_rule::OfferingId;
use elzevir_web_templates::{
    ChangingEntry, EntryRow, I18n, JoinListPage, ListTyped, Notice, ReadingListPage, url_encode,
};
use serde::Deserialize;

use super::words::{period, said, state as state_text};
use super::{
    PATH, Port, answered, counted, failed, go, is_gone, keeps, list_address, notice,
    offering_address, opened, there, with,
};
use crate::AppState;
use crate::circulation::ok;
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The entry whose title or notes change, and what the next one starts with.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    titulo: Option<i64>,
    edicao: String,
    tipo: String,
}

/// `GET /equipe/circulacao/cursos/ofertas/{offering}/lista`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, None) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = OfferingId(number);
    let notice = notice(&state, &headers, &session, &list_address(id));
    let typed = Typed {
        edicao: asked.edicao,
        tipo: asked.tipo,
        ..Typed::default()
    };
    page(
        &state,
        (&session, &port),
        (id, asked.titulo),
        &typed,
        notice,
    )
    .await
}

/// The course's name, the period, and the titles of its list.
type Read = (String, Offering, Vec<Entry>);

async fn read(state: &AppState, port: &Port, id: OfferingId) -> Result<Read, Box<Response>> {
    let Some(lists) = state.modules.reading_lists().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let read = with(port, move |port| {
        let Some(offering) = port.offering(id)? else {
            return Ok(None);
        };
        let course = port.course(offering.course)?;
        let entries = lists.entries(id)?;
        Ok(course.map(|course| (course.details.title(), offering, entries)))
    });
    there(read.await)
}

async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    (id, changing): (OfferingId, Option<i64>),
    typed: &Typed,
    notice: Option<Notice>,
) -> Response {
    let (course, offering, entries) = match read(state, port, id).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let keeps = keeps(state, session);
    let refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let url = list_address(id);
    let changing = changing
        .filter(|_| keeps)
        .and_then(|entry| entries.iter().find(|one| one.id.0 == entry))
        .map(|one| ChangingEntry {
            id: one.id.0,
            title: one.title.clone(),
            // What was typed, when it came back refused, or what the entry says now.
            typed: if refused {
                typed.shown()
            } else {
                ListTyped {
                    any_edition: !matches!(one.asks, Asks::Edition(_)),
                    complementary: one.details.kind == EntryKind::Complementary,
                    staff_note: one.details.staff_note.clone(),
                    public_note: one.details.public_note.clone(),
                    ..ListTyped::default()
                }
            },
        });
    let suggests = crate::staff_bar::works_suggestions(state, session);
    let of = |kind: EntryKind| {
        let of_kind: Vec<&Entry> = entries
            .iter()
            .filter(|one| one.details.kind == kind)
            .collect();
        let last = of_kind.len().saturating_sub(1);
        let rows = of_kind.iter().enumerate();
        rows.map(|(place, one)| EntryRow {
            suggest: suggests.then(|| suggestion(one)).flatten(),
            ..row(t, &url, one, (place > 0, place < last))
        })
        .collect::<Vec<_>>()
    };
    let page = ReadingListPage {
        t,
        csrf: &session.csrf,
        title: format!("{course} · {}", period(t, &offering.details)),
        state: state_text(t, &offering, crate::patrons::today(state)),
        items_url: offering_address(id),
        notice,
        keeps,
        // The form of a new title keeps what was typed only when it is the one refused.
        typed: if changing.is_none() {
            typed.shown()
        } else {
            ListTyped::default()
        },
        total: counted(t, "reading-list-total", entries.len()),
        kinds: [
            (t.get("reading-list-basic"), of(EntryKind::Basic)),
            (
                t.get("reading-list-complementary"),
                of(EntryKind::Complementary),
            ),
        ],
        changing,
        url,
    };
    answered(&page, refused)
}

fn row(t: &I18n, url: &str, one: &Entry, (up, down): (bool, bool)) -> EntryRow {
    let has_record = !matches!(one.asks, Asks::Text { .. });
    let asks = match one.asks {
        Asks::Edition(_) => t.get("reading-list-asks-this"),
        Asks::AnyEdition(_) => t.get_numbers(
            "reading-list-asks-any",
            &[(
                "editions",
                u64::try_from(one.editions.len()).unwrap_or(u64::MAX),
            )],
        ),
        Asks::Text { was_there: true } => t.get("reading-list-asks-gone"),
        Asks::Text { was_there: false } => t.get("reading-list-asks-text"),
    };
    EntryRow {
        id: one.id.0,
        title: one.title.clone(),
        href: (one.editions.first())
            .map(|instance| format!("/equipe/acervo/instancia/{}", instance.0)),
        asks,
        items: has_record.then(|| t.get_numbers("reading-list-copies", &[("count", one.items)])),
        repeated: one.repeated,
        staff_note: one.details.staff_note.clone(),
        public_note: one.details.public_note.clone(),
        up,
        down,
        edit: format!("{url}?titulo={}", one.id.0),
        suggest: None,
    }
}

/// Where the purchase of a title with no copy is suggested, with the title typed (item 26h).
fn suggestion(one: &Entry) -> Option<String> {
    (one.items == 0).then(|| {
        format!(
            "/equipe/aquisicao/sugestoes/nova?titulo={}",
            url_encode(&one.title)
        )
    })
}

/// What a person sent.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Typed {
    csrf: String,
    /// `adicionar`, `escrever`, `mudar`, `subir`, `descer` or `remover`.
    acao: String,
    titulo: Option<i64>,
    codigo: String,
    texto: String,
    registro: Option<i64>,
    edicao: String,
    tipo: String,
    nota_equipe: String,
    nota_publica: String,
}

impl Typed {
    fn any_edition(&self) -> bool {
        self.edicao != "esta"
    }

    fn details(&self) -> EntryDetails {
        EntryDetails {
            kind: EntryKind::from_code(&self.tipo).unwrap_or_default(),
            staff_note: self.nota_equipe.clone(),
            public_note: self.nota_publica.clone(),
        }
    }

    fn shown(&self) -> ListTyped {
        ListTyped {
            code: self.codigo.clone(),
            text: self.texto.clone(),
            any_edition: self.any_edition(),
            complementary: self.details().kind == EntryKind::Complementary,
            staff_note: self.nota_equipe.clone(),
            public_note: self.nota_publica.clone(),
        }
    }

    /// The change it asks for; `entries` say what the title was.
    fn change(&self) -> Option<ListChange> {
        let entry = self.titulo.map(EntryId);
        Some(match (self.acao.as_str(), entry) {
            ("adicionar", _) => ListChange::Add {
                wanted: match self.registro {
                    Some(instance) => Wanted::Record {
                        instance: InstanceId(instance),
                        any_edition: self.any_edition(),
                    },
                    None => Wanted::Typed {
                        typed: self.codigo.clone(),
                        any_edition: self.any_edition(),
                    },
                },
                details: self.details(),
            },
            ("escrever", _) => ListChange::Add {
                wanted: Wanted::Text(self.texto.clone()),
                details: self.details(),
            },
            ("mudar", Some(entry)) => ListChange::Change {
                entry,
                wanted: (!self.codigo.trim().is_empty()).then(|| Wanted::Typed {
                    typed: self.codigo.clone(),
                    any_edition: self.any_edition(),
                }),
                details: self.details(),
            },
            ("edicao", Some(entry)) => ListChange::AnyEdition {
                entry,
                any: self.any_edition(),
            },
            ("subir", Some(entry)) => ListChange::Move { entry, up: true },
            ("descer", Some(entry)) => ListChange::Move { entry, up: false },
            ("remover", Some(entry)) => ListChange::Remove { entry },
            _ => return None,
        })
    }
}

/// `POST /equipe/circulacao/cursos/ofertas/{offering}/lista`.
pub(super) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    let offering = OfferingId(number);
    let needed = Permission::CourseReserves;
    let (session, port) = match opened(&state, &headers, Some(needed)) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(change) = typed.change() else {
        return (StatusCode::BAD_REQUEST, "unknown action").into_response();
    };
    let t = &state.inner.i18n;
    let url = list_address(offering);
    let done = match &change {
        ListChange::Add { .. } => (
            t.get("reading-list-added"),
            // The next one starts with what this one had.
            format!(
                "{url}?edicao={}&tipo={}",
                if typed.any_edition() { "" } else { "esta" },
                typed.details().kind.code()
            ),
        ),
        ListChange::Change { .. } | ListChange::AnyEdition { .. } => {
            (t.get("reading-list-saved"), url)
        }
        ListChange::Move { .. } => (t.get("reading-list-moved"), url),
        ListChange::Remove { .. } => (t.get("reading-list-removed"), url),
    };
    let changing = matches!(change, ListChange::Change { .. })
        .then_some(typed.titulo)
        .flatten();
    let actor = session.identity.id;
    let command = CourseCommand::List { offering, change };
    match with(&port, move |port| port.change_course(actor, command)).await {
        Ok(_) => go(&state, (&headers, &session), &done.1, ok(done.0)),
        Err(CourseError::Refused(refusal)) => {
            let notice = said(t, &refusal);
            if is_gone(&refusal) {
                return go(&state, (&headers, &session), PATH, notice);
            }
            if refusal == CourseRefusal::UnknownEntry {
                return go(
                    &state,
                    (&headers, &session),
                    &list_address(offering),
                    notice,
                );
            }
            let at = (offering, changing);
            page(&state, (&session, &port), at, &typed, Some(notice)).await
        }
        Err(error) => failed(&error, &[needed]),
    }
}

/// `GET /equipe/circulacao/cursos/registro/{instance}`: the lists a record of the catalog may
/// be added to (item 25a).
pub(super) async fn join(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, Some(Permission::CourseReserves)) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let instance = InstanceId(number);
    let catalog = std::sync::Arc::clone(&state.inner.opac.catalog);
    let record = tokio::task::spawn_blocking(move || catalog.instance(instance)).await;
    let title = match record {
        Ok(Ok(Some(record))) => record.title,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let today = crate::patrons::today(&state);
    let courses = match with(&port, move |port| port.current_offerings(today)).await {
        Ok(courses) => courses,
        Err(error) => return failed(&error, &[Permission::CourseReserves]),
    };
    let t = &state.inner.i18n;
    let page = JoinListPage {
        t,
        csrf: &session.csrf,
        title,
        instance: number,
        periods: courses
            .iter()
            .flat_map(|course| {
                course.offerings.iter().map(|one| {
                    let name = format!("{} · {}", course.details.title(), period(t, &one.details));
                    (one.id.0, name)
                })
            })
            .collect(),
    };
    answered(&page, false)
}

/// What the page of [`join`] sends: the list, and the rest of [`Typed`].
#[derive(Debug, Deserialize)]
pub(super) struct Joining {
    periodo: i64,
    csrf: String,
    #[serde(default)]
    edicao: String,
    #[serde(default)]
    tipo: String,
}

/// `POST /equipe/circulacao/cursos/registro/{instance}`: adds the record to the list chosen,
/// and goes there.
pub(super) async fn joined(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(joining): Form<Joining>,
) -> Response {
    let typed = Typed {
        csrf: joining.csrf,
        acao: "adicionar".to_owned(),
        registro: Some(number),
        edicao: joining.edicao,
        tipo: joining.tipo,
        ..Typed::default()
    };
    act(State(state), headers, Path(joining.periodo), Form(typed)).await
}
