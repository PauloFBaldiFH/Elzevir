// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/notas`: the notes patrons wrote about their loans, for the
//! circulation back office (docs/specs/circulation/loan-notes.md, items 4 to 8).

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::loan_notes::{NoteRead, NotesAsk, PAGE, StaffNote};
use elzevir_app::loans::LoanId;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{DeskOption, I18n, LoanNoteRow, StaffLoanNotes, url_encode};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::patron_sight::{Elsewhere, work_at};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/notas";

/// Most pages asked for; a list is far shorter.
const MAX_PAGE: usize = 100_000;

/// `mostrar` of the list with the seen notes; any other value is the default.
const ALL: &str = "todas";

/// The route of the list and its marks.
pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new().route(PATH, axum::routing::get(list).post(mark))
}

fn reads(session: &ActiveSession) -> bool {
    session.identity.can(Permission::CirculationBackOffice)
}

/// Query string of the page.
#[derive(Deserialize)]
struct NotesParams {
    #[serde(default)]
    mostrar: String,
    #[serde(default)]
    biblioteca: String,
    #[serde(default)]
    pagina: String,
    /// How many notes were just marked.
    marcadas: Option<u64>,
}

/// What the query asks; an unreadable branch is every branch.
fn asked(show: &str, branch: &str, page: &str) -> NotesAsk {
    NotesAsk {
        all: show == ALL,
        branch: branch.trim().parse().ok().map(BranchId),
        page: page.trim().parse().unwrap_or(1).clamp(1, MAX_PAGE),
    }
}

/// The address of the list as asked, naming only what differs from its opening.
fn address(ask: NotesAsk, marked: Option<usize>) -> String {
    let mut parts = Vec::new();
    if ask.all {
        parts.push(format!("mostrar={ALL}"));
    }
    if let Some(branch) = ask.branch {
        parts.push(format!("biblioteca={}", branch.0));
    }
    if ask.page > 1 {
        parts.push(format!("pagina={}", ask.page));
    }
    if let Some(marked) = marked {
        parts.push(format!("marcadas={marked}"));
    }
    if parts.is_empty() {
        PATH.to_owned()
    } else {
        format!("{PATH}?{}", parts.join("&"))
    }
}

/// `GET /equipe/circulacao/notas?mostrar=&biblioteca=&pagina=`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<NotesParams>,
) -> Response {
    let (session, _) = match crate::patrons::open(&state, &headers, reads) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let ask = asked(&params.mostrar, &params.biblioteca, &params.pagina);
    let t = &state.inner.i18n;
    let marked = params
        .marcadas
        .map(|count| ok(t.get_numbers("loan-notes-marked", &[("count", count)])));
    page(&state, &session, ask, marked).await
}

/// The list as asked, under what was just done.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    ask: NotesAsk,
    notice: Option<elzevir_web_templates::Notice>,
) -> Response {
    let Some(notes) = state.loan_words.notes.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let at = match work_at(
        state,
        session,
        ask.branch,
        Permission::CirculationBackOffice,
    )
    .await
    {
        Ok(at) => at,
        Err(response) => return response,
    };
    let ask = NotesAsk {
        branch: at.branch,
        ..ask
    };
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, CirculationDeskError>((notes.taken()?, notes.staff_notes(ask)?))
    });
    let Ok(Ok((taken, found))) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let shown = NotesAsk {
        page: found.page,
        ..ask
    };
    let last = found.total.div_ceil(PAGE).max(1);
    let turned = |page| address(NotesAsk { page, ..shown }, None);
    let branches = crate::active_branch::branches(state, session)
        .await
        .into_iter()
        .map(|branch| DeskOption {
            selected: ask.branch == Some(BranchId(branch.id)),
            id: branch.id,
            name: branch.name,
        })
        .collect();
    let named = found.notes.iter().filter_map(|note| note.patron.as_ref());
    let named = named.map(|(id, _)| *id).collect();
    let elsewhere = match Elsewhere::among(state, session, named).await {
        Ok(elsewhere) => elsewhere,
        Err(status) => return status.into_response(),
    };
    let zone = &state.inner.config.time_zone;
    let links = Links {
        items: crate::item_status::marks_items(state, session),
        patrons: crate::patrons::sees_patrons(session),
    };
    let status = match (found.total, ask.all) {
        (0, false) => t.get("loan-notes-none-new"),
        (0, true) => t.get("loan-notes-none"),
        (total, _) => t.get_numbers(
            "loan-notes-total",
            &[("count", u64::try_from(total).unwrap_or(u64::MAX))],
        ),
    };
    render(&StaffLoanNotes {
        t,
        csrf: &session.csrf,
        path: PATH,
        notice,
        off: !taken,
        all: ask.all,
        every: at.every(),
        branches,
        branch: ask.branch.map(|branch| branch.0),
        page: shown.page,
        status,
        rows: found
            .notes
            .iter()
            .map(|note| row(t, note, zone, links, &elsewhere))
            .collect(),
        previous_url: (shown.page > 1).then(|| turned(shown.page - 1)),
        next_url: (shown.page < last).then(|| turned(shown.page + 1)),
    })
}

/// Which pages the operator may open from a line.
#[derive(Clone, Copy)]
struct Links {
    items: bool,
    patrons: bool,
}

fn row(
    t: &I18n,
    line: &StaffNote,
    zone: &TimeZone,
    links: Links,
    elsewhere: &Elsewhere,
) -> LoanNoteRow {
    LoanNoteRow {
        mark: format!("{}:{}", line.loan.0, line.note.at.as_millisecond()),
        title: line.title.clone(),
        item_url: (links.items && !line.barcode.is_empty()).then(|| {
            format!(
                "/equipe/circulacao/exemplar?codigo={}",
                url_encode(&line.barcode)
            )
        }),
        barcode: line.barcode.clone(),
        note: line.note.text.clone(),
        day: day(t, line.note.at, zone),
        branch: line.branch.clone(),
        patron: line.patron.as_ref().map(|(id, name)| {
            let url = format!("/equipe/leitores/{}", id.0);
            let (name, url) = elsewhere.person(*id, name.clone(), url);
            (name, url.filter(|_| links.patrons))
        }),
        seen: line.seen,
    }
}

/// The day of the note in the library's time zone.
pub(crate) fn day(t: &I18n, at: Timestamp, zone: &TimeZone) -> String {
    crate::patrons::shown(t, at.to_zoned(zone.clone()).date())
}

/// One posted mark, `loan:moment`; `None` for anything else.
fn read_mark(value: &str) -> Option<NoteRead> {
    let (loan, at) = value.split_once(':')?;
    Some(NoteRead {
        loan: LoanId(loan.parse().ok()?),
        at: Timestamp::from_millisecond(at.parse().ok()?).ok()?,
    })
}

/// `POST /equipe/circulacao/notas`: marks the lines ticked (item 5).
///
/// Koha: `circ/checkout-notes.pl`
async fn mark(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, _) = match crate::patrons::open(&state, &headers, reads) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let field = |wanted: &str| {
        fields
            .iter()
            .find(|(name, _)| name == wanted)
            .map_or("", |(_, value)| value.as_str())
    };
    if !tokens_match(&session.csrf, field("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let seen = match field("acao") {
        "vista" => true,
        "nova" => false,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let chosen: Option<Vec<NoteRead>> = fields
        .iter()
        .filter(|(name, _)| name == "nota")
        .map(|(_, value)| read_mark(value))
        .collect();
    let Some(chosen) = chosen else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(notes) = state.loan_words.notes.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let ask = asked(field("mostrar"), field("biblioteca"), field("pagina"));
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || notes.mark_notes(actor, chosen, seen)).await {
        Ok(Ok(marked)) => Redirect::to(&address(ask, Some(marked))).into_response(),
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            let why = refused(state.inner.i18n.get(refusal.message_key()));
            let mut response = page(&state, &session, ask, Some(why)).await;
            if response.status() == StatusCode::OK {
                *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
            }
            response
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_name_only_what_differs_from_the_opening() {
        assert_eq!(address(asked("", "", ""), None), PATH);
        assert_eq!(address(asked("novas", "x", "0"), None), PATH);
        assert_eq!(
            address(asked("todas", "4", "3"), Some(2)),
            format!("{PATH}?mostrar=todas&biblioteca=4&pagina=3&marcadas=2")
        );
    }

    #[test]
    fn a_mark_names_the_loan_and_the_moment_of_its_note() {
        let read = read_mark("7:1700000000123").unwrap();
        assert_eq!(read.loan, LoanId(7));
        assert_eq!(read.at.as_millisecond(), 1_700_000_000_123);
        for bad in ["7", "7:", ":5", "x:5", "7:99999999999999999999"] {
            assert!(read_mark(bad).is_none(), "{bad}");
        }
    }
}
