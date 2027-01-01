// SPDX-License-Identifier: GPL-3.0-or-later
//! The stations where patrons serve themselves (docs/specs/circulation/self-service.md): the
//! screens of a station here, and the ones the library keeps them with in [`stations`].
//!
//! Koha: `opac/sco/sco-main.pl` and `opac/sci/sci-main.pl`.

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::policy::CirculationPolicies;
use elzevir_app::self_check::SelfCheck;
use elzevir_app::self_service::{
    Accepted, AtStationError, Counter, Handed, LendAnswer, MOST_IN_ONE_GO, NotRenewed, NotTaken,
    Place, SelfService, Station, StationCommand, StationError, StationRefusal, StationSecret, Why,
};
use elzevir_domain::catalog::Money;
use elzevir_domain::hold::Found;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    I18n, StationAnswer, StationAsk, StationBatch, StationBook, StationCode, StationEnd,
    StationHold, StationStart, StationVisit,
};
use jiff::Zoned;
use serde::Deserialize;

use crate::circulation::{due_text, money, now};
use crate::patron_login::{Attempts, NotSignedIn, no_store, visitor};
use crate::security::{random_token, tokens_match};
use crate::staff::{cookie, expired_cookie, session_cookie, set_cookie};
use crate::{AppState, render};

pub(crate) mod own_device;
pub(crate) mod stations;
mod visits;

use visits::{Visit, Visits};

/// The address of a station.
pub(crate) const PATH: &str = "/autoatendimento";
/// What the browser of a station keeps.
const KEY_COOKIE: &str = "elzevir_station";
/// The visit in front of a station.
const VISIT_COOKIE: &str = "elzevir_station_visit";
/// For how long a browser keeps being the station, in seconds: as long as browsers let.
const KEY_LASTS: u32 = 400 * 24 * 60 * 60;
/// Wrong codes from one address that make it wait (item 3).
const MOST_CODES: u32 = 10;

/// What the stations read and write with.
#[derive(Clone)]
pub struct SelfServiceDesk {
    /// The register, and what is done at a station.
    register: Arc<dyn SelfService>,
    /// The Items by barcode.
    items: Arc<dyn SelfCheck>,
    /// The policy in force for a patron.
    policies: Arc<dyn CirculationPolicies>,
    visits: Arc<Visits>,
    codes: Arc<Attempts>,
}

impl SelfServiceDesk {
    /// The stations over these ports.
    #[must_use]
    pub fn new(
        register: Arc<dyn SelfService>,
        items: Arc<dyn SelfCheck>,
        policies: Arc<dyn CirculationPolicies>,
    ) -> Self {
        Self {
            register,
            items,
            policies,
            visits: Arc::default(),
            codes: Arc::new(Attempts::of(MOST_CODES)),
        }
    }
}

/// The addresses of this module; the History is with the others.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/autoatendimento", get(show))
        .route("/autoatendimento/autorizar", post(authorize))
        .route("/autoatendimento/entrar", post(enter))
        .route("/autoatendimento/exemplar", post(read))
        .route("/autoatendimento/exemplares", post(read_several))
        .route("/autoatendimento/sair", post(leave))
        .merge(own_device::routes())
        .merge(stations::routes())
}

/// A station in front of somebody.
struct Here {
    desk: SelfServiceDesk,
    station: Station,
    /// What the browser keeps.
    key: String,
}

impl Here {
    /// The anti-forgery token of its forms, which only this browser and the server can tell.
    fn csrf(&self) -> String {
        StationSecret::of_key(&format!("form {}", self.key))
            .bytes()
            .map(|byte| format!("{byte:02x}"))
            .concat()
    }

    fn visit(&self, headers: &HeaderMap) -> Option<(String, Visit)> {
        let id = cookie(headers, VISIT_COOKIE)?;
        let visit = self.desk.visits.touch(&id, self.station.id)?;
        Some((id, visit))
    }
}

/// The station this browser is, or the answer that ends the request: 404 with the module off,
/// and the screen that asks for a code when it is none (item 3).
async fn here(state: &AppState, headers: &HeaderMap) -> Result<Here, Box<Response>> {
    let Some(desk) = state.modules.self_service().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let Some(key) = cookie(headers, KEY_COOKIE) else {
        return Err(Box::new(code_page(state, None, StatusCode::OK)));
    };
    let secret = StationSecret::of_key(&key);
    let register = Arc::clone(&desk.register);
    match tokio::task::spawn_blocking(move || register.station_with(&secret)).await {
        Ok(Ok(Some(station))) if station.entry.active => Ok(Here { desk, station, key }),
        // Turned off for a while: the browser stays the station.
        Ok(Ok(Some(_))) => Err(Box::new(code_page(
            state,
            Some("station-off"),
            StatusCode::OK,
        ))),
        Ok(Ok(None)) => Err(Box::new(code_page(state, None, StatusCode::OK))),
        _ => Err(Box::new(unavailable())),
    }
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "1")],
    )
        .into_response()
}

/// The screen that asks for the code of a station.
fn code_page(state: &AppState, said: Option<&'static str>, status: StatusCode) -> Response {
    let csrf = crate::patron_login::form_token();
    let page = render(&StationCode {
        t: &state.inner.i18n,
        csrf: csrf.as_deref().unwrap_or_default(),
        off: said == Some("station-off"),
        said: said.map(|key| state.inner.i18n.get(key)),
    });
    crate::patron_login::with_panel_cookie(state, (status, page).into_response(), csrf.as_deref())
}

/// The form of a code.
#[derive(Deserialize)]
struct CodeForm {
    csrf: String,
    codigo: String,
}

/// `POST /autoatendimento/autorizar`: the browser becomes the station that waits for the code.
async fn authorize(
    State(state): State<AppState>,
    parts: Parts,
    Form(form): Form<CodeForm>,
) -> Response {
    let Some(desk) = state.modules.self_service().cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !crate::patron_login::form_token_matches(&parts.headers, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // The codes are counted by the network alone: nobody has a card here.
    let from = crate::patron_login::network(visitor(&parts))
        .map_or_else(|| "?".to_owned(), |from| from.to_string());
    let anywhere = crate::patron_login::Place::Network(None);
    if !desk.codes.begin(&from, Instant::now()) {
        let said = Some("station-code-wait");
        return code_page(&state, said, StatusCode::TOO_MANY_REQUESTS);
    }
    let Ok(key) = random_token() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let command = StationCommand::Authorize {
        code: Some(StationSecret::of_code(&form.codigo)),
        key: Some(StationSecret::of_key(&key)),
    };
    let register = Arc::clone(&desk.register);
    match tokio::task::spawn_blocking(move || register.change_stations(None, command)).await {
        Ok(Ok(_)) => {
            desk.codes.succeeded_from(&from, anywhere);
            let mut response = Redirect::to(PATH).into_response();
            keep_key(&state, &mut response, &key);
            response
        }
        Ok(Err(StationError::Refused(StationRefusal::WrongCode))) => {
            let said = Some("station-code-wrong");
            code_page(&state, said, StatusCode::UNPROCESSABLE_ENTITY)
        }
        _ => {
            desk.codes.unjudged_from(&from, anywhere);
            unavailable()
        }
    }
}

/// Has the browser keep being the station for as long as it may.
fn keep_key(state: &AppState, response: &mut Response, key: &str) {
    let kept = session_cookie(KEY_COOKIE, key, state.inner.config.secure_cookies);
    set_cookie(response, &format!("{kept}; Max-Age={KEY_LASTS}"));
}

/// Query string of the visit.
#[derive(Default, Deserialize)]
struct Asked {
    /// Whether the loans were asked for.
    #[serde(default)]
    emprestimos: Option<String>,
    /// Whether the holds were asked for.
    #[serde(default)]
    reservas: Option<String>,
}

/// What the screen of a visit shows besides the visit.
#[derive(Default)]
struct Shows {
    /// What was just done.
    said: Option<StationAnswer>,
    /// What came of the books read in one go.
    batch: Option<StationBatch>,
    /// The loans were asked for.
    loans: bool,
    /// The holds were asked for.
    holds: bool,
}

impl Shows {
    fn said(said: StationAnswer) -> Self {
        Self {
            said: Some(said),
            ..Self::default()
        }
    }
}

/// `GET /autoatendimento`: the visit, or the first screen.
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let here = match here(&state, &headers).await {
        Ok(here) => here,
        Err(response) => return *response,
    };
    match here.visit(&headers) {
        Some((id, visit)) => {
            let shows = Shows {
                loans: asked.emprestimos.is_some(),
                holds: asked.reservas.is_some(),
                ..Shows::default()
            };
            visit_page(&state, &here, &id, visit, shows).await
        }
        None => start_page(&state, &here, None),
    }
}

/// The first screen, with what was just said (item 6).
fn start_page(state: &AppState, here: &Here, said: Option<StationAnswer>) -> Response {
    let entry = &here.station.entry;
    let refused = said.as_ref().is_some_and(|said| said.refused);
    let page = render(&StationStart {
        t: &state.inner.i18n,
        csrf: &here.csrf(),
        name: &entry.name,
        lends: entry.lends,
        takes_back: entry.takes_back,
        asks_password: !entry.card_alone,
        // The answer of a book given back clears itself too.
        idle_seconds: said.is_some().then_some(entry.idle_seconds),
        starts_at_book: said.as_ref().is_some_and(|said| said.of_book) || !entry.lends,
        said,
    });
    let status = if refused {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let mut response = no_store((status, page).into_response());
    keep_key(state, &mut response, &here.key);
    set_cookie(&mut response, &expired_cookie(VISIT_COOKIE));
    response
}

/// The form of a card.
#[derive(Deserialize)]
struct CardForm {
    csrf: String,
    cartao: String,
    #[serde(default)]
    senha: String,
}

/// `POST /autoatendimento/entrar`: somebody identifies (item 7).
async fn enter(
    State(state): State<AppState>,
    parts: Parts,
    Form(form): Form<CardForm>,
) -> Response {
    let here = match here(&state, &parts.headers).await {
        Ok(here) => here,
        Err(response) => return *response,
    };
    if !tokens_match(&here.csrf(), &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !here.station.entry.lends {
        return start_page(&state, &here, None);
    }
    let card = form.cartao.trim();
    let found = if here.station.entry.card_alone {
        by_card(&state, card).await
    } else {
        crate::patron_login::checked(&state, card, form.senha, visitor(&parts))
            .await
            .map(|identity| (identity.id, identity.greeting))
    };
    let (patron, greeting) = match found {
        Ok(found) => found,
        Err(why) => {
            let key = match why {
                NotSignedIn::Locked => "station-card-wait",
                NotSignedIn::Invalid if here.station.entry.card_alone => "station-card-unknown",
                NotSignedIn::Invalid => "station-card-wrong",
                NotSignedIn::Unavailable => "station-unavailable",
            };
            return start_page(&state, &here, Some(refusal(&state.inner.i18n, key)));
        }
    };
    let (register, station) = (Arc::clone(&here.desk.register), here.station.id);
    let several =
        tokio::task::spawn_blocking(move || register.reads_several(station, patron)).await;
    let Ok(Ok(several)) = several else {
        return unavailable();
    };
    let visit = Visit::new(&here.station, patron, (greeting, several));
    let Ok(id) = here.desk.visits.start(visit.clone()) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut response = visit_page(&state, &here, &id, visit, Shows::default()).await;
    let kept = session_cookie(VISIT_COOKIE, &id, state.inner.config.secure_cookies);
    set_cookie(&mut response, &kept);
    response
}

/// The patron of a card, where the card alone identifies.
async fn by_card(state: &AppState, card: &str) -> Result<(PatronId, String), NotSignedIn> {
    let Some(accounts) = state.accounts.clone() else {
        return Err(NotSignedIn::Unavailable);
    };
    if card.is_empty() {
        return Err(NotSignedIn::Invalid);
    }
    let card = card.to_owned();
    let found = tokio::task::spawn_blocking(move || {
        let Some(found) = accounts.credentials(&card)? else {
            return Ok(None);
        };
        let name = accounts.account(found.id)?.map(|account| account.name);
        let first = name.as_deref().and_then(|name| name.split(' ').next());
        let first = first.unwrap_or_default().to_owned();
        Ok::<_, elzevir_app::patron_account::PatronAccountError>(Some((found.id, first)))
    });
    match found.await {
        Ok(Ok(Some(found))) => Ok(found),
        Ok(Ok(None)) => Err(NotSignedIn::Invalid),
        _ => Err(NotSignedIn::Unavailable),
    }
}

/// What is said of something not done.
fn refusal(t: &I18n, key: &str) -> StationAnswer {
    StationAnswer {
        text: t.get(key),
        detail: None,
        refused: true,
        of_book: false,
        ask: None,
    }
}

/// The form of a book read.
#[derive(Deserialize)]
struct BookForm {
    csrf: String,
    /// `emprestar`, `renovar` or `devolver`.
    acao: String,
    exemplar: String,
    /// The fee the patron accepts, in cents, as the screen told it.
    #[serde(default)]
    aceito: Option<i64>,
}

/// What was asked for with a book.
enum Act {
    Lend(PatronId, Option<Money>),
    LendSeveral(PatronId, Vec<(String, Option<Money>)>),
    Renew(PatronId),
    TakeBack,
}

/// What came of it.
enum Came {
    Lend(LendAnswer),
    Several(Vec<(String, LendAnswer)>),
    Renewed(Result<Handed, NotRenewed>),
    Back(Result<elzevir_app::self_service::TakenBack, NotTaken>),
}

/// `POST /autoatendimento/exemplar`: a book is read (items 8 to 12).
async fn read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<BookForm>,
) -> Response {
    let here = match here(&state, &headers).await {
        Ok(here) => here,
        Err(response) => return *response,
    };
    if !tokens_match(&here.csrf(), &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let visit = here.visit(&headers);
    let act = match (form.acao.as_str(), &visit) {
        ("devolver", _) => Act::TakeBack,
        ("emprestar", Some((_, visit))) => Act::Lend(visit.patron, form.aceito.map(Money)),
        ("renovar", Some((_, visit))) => Act::Renew(visit.patron),
        // The visit ended before the book was read.
        ("emprestar" | "renovar", None) => {
            let said = refusal(&state.inner.i18n, "station-visit-over");
            return start_page(&state, &here, Some(said));
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let came = match run(&state, &here, act, form.exemplar).await {
        Ok(came) => came,
        Err(response) => return *response,
    };
    if let (Some((id, _)), Came::Lend(LendAnswer::Lent { book, .. })) = (&visit, &came) {
        here.desk.visits.lent(id, book.clone());
    }
    if let (Some((id, _)), Came::Renewed(Ok(book))) = (&visit, &came) {
        here.desk.visits.renewed(id, book);
    }
    let said = said(&state.inner.i18n, here.station.entry.takes_back, came);
    match visit.and_then(|_| here.visit(&headers)) {
        Some((id, visit)) => visit_page(&state, &here, &id, visit, Shows::said(said)).await,
        None => start_page(&state, &here, Some(said)),
    }
}

/// The form of several books read in one go.
#[derive(Deserialize)]
struct BooksForm {
    csrf: String,
    /// The barcodes, one in each line or with spaces between.
    exemplares: String,
    /// What the patron accepts to pay for each, in cents and in the same order; empty the first
    /// time.
    #[serde(default)]
    aceitos: String,
}

impl BooksForm {
    /// Each barcode once, with what the patron accepts for it.
    fn reads(&self) -> Vec<(String, Option<Money>)> {
        let mut accepted = self
            .aceitos
            .split_whitespace()
            .map(|cents| cents.parse().ok());
        let mut reads: Vec<(String, Option<Money>)> = Vec::new();
        for barcode in self.exemplares.split_whitespace() {
            let cents = accepted.next().flatten().map(Money);
            if reads.iter().all(|(read, _)| read != barcode) {
                reads.push((barcode.to_owned(), cents));
            }
        }
        reads
    }
}

/// `POST /autoatendimento/exemplares`: several books are read to be lent (item 8a).
async fn read_several(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<BooksForm>,
) -> Response {
    let here = match here(&state, &headers).await {
        Ok(here) => here,
        Err(response) => return *response,
    };
    if !tokens_match(&here.csrf(), &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let Some((id, visit)) = here.visit(&headers) else {
        return start_page(&state, &here, Some(refusal(t, "station-visit-over")));
    };
    let reads = form.reads();
    if !visit.several || reads.is_empty() {
        return visit_page(&state, &here, &id, visit, Shows::default()).await;
    }
    if reads.len() > MOST_IN_ONE_GO {
        let limit = u64::try_from(MOST_IN_ONE_GO).unwrap_or(u64::MAX);
        let said = StationAnswer {
            text: t.get_numbers("station-several-many", &[("limit", limit)]),
            ..refusal(t, "station-unavailable")
        };
        return visit_page(&state, &here, &id, visit, Shows::said(said)).await;
    }
    let came = match run(
        &state,
        &here,
        Act::LendSeveral(visit.patron, reads),
        String::new(),
    )
    .await
    {
        Ok(Came::Several(came)) => came,
        Ok(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        Err(response) => return *response,
    };
    for (_, answer) in &came {
        if let LendAnswer::Lent { book, .. } = answer {
            here.desk.visits.lent(&id, book.clone());
        }
    }
    let batch = batch(t, came);
    let Some((id, visit)) = here.visit(&headers) else {
        return start_page(&state, &here, Some(refusal(t, "station-visit-over")));
    };
    let shows = Shows {
        batch: Some(batch),
        ..Shows::default()
    };
    visit_page(&state, &here, &id, visit, shows).await
}

/// What the screen says of several books: one line for each, and one question for all that cost
/// something.
fn batch(t: &I18n, came: Vec<(String, LendAnswer)>) -> StationBatch {
    let mut batch = StationBatch::default();
    let (mut total, mut cents) = (Money(0), Vec::new());
    for (barcode, answer) in came {
        if let LendAnswer::Costs { amount, .. } = &answer {
            total = Money(total.0.saturating_add(amount.0));
            cents.push(amount.0.to_string());
            batch.barcodes.push(barcode.clone());
        }
        let mut said = said(t, false, Came::Lend(answer));
        said.ask = None;
        if said.refused {
            // Of several, the patron must know which one.
            said.text = format!("{barcode}: {}", said.text);
        }
        batch.lines.push(said);
    }
    batch.accepted = cents.join(" ");
    batch.total = (!batch.barcodes.is_empty())
        .then(|| t.get_with("station-several-costs", "amount", &money(t, total)));
    batch
}

async fn run(
    state: &AppState,
    here: &Here,
    act: Act,
    barcode: String,
) -> Result<Came, Box<Response>> {
    let Some(loans) = state.loans.clone() else {
        return Err(Box::new(unavailable()));
    };
    let (desk, station, at) = (here.desk.clone(), here.station.clone(), now(state));
    let done = tokio::task::spawn_blocking(move || {
        let counter = Counter {
            place: Place::Station(station.id),
            branch: station.entry.branch,
            stations: &*desk.register,
            loans: &*loans,
            items: &*desk.items,
        };
        let barcode = barcode.trim();
        match act {
            Act::Lend(patron, accepted) => {
                let policy = desk
                    .policies
                    .circulation_policy_for(patron, station.entry.branch)?;
                // A debt over the limit goes to the desk here (item 20).
                let accepted = Accepted {
                    cost: accepted,
                    debt: false,
                };
                counter
                    .lend((patron, barcode), accepted, &policy, &at)
                    .map(Came::Lend)
            }
            Act::LendSeveral(patron, reads) => {
                let policy = desk
                    .policies
                    .circulation_policy_for(patron, station.entry.branch)?;
                counter
                    .lend_several(patron, &reads, &policy, &at)
                    .map(Came::Several)
            }
            Act::Renew(patron) => counter.renew((patron, barcode), &at).map(Came::Renewed),
            Act::TakeBack => counter.take_back(barcode, &at).map(Came::Back),
        }
    })
    .await;
    match done {
        Ok(Ok(came)) => Ok(came),
        Ok(Err(AtStationError::NotHere)) => {
            // It was changed in the library meanwhile: the screen starts again.
            Err(Box::new(Redirect::to(PATH).into_response()))
        }
        _ => Err(Box::new(start_page(
            state,
            here,
            Some(refusal(&state.inner.i18n, "station-unavailable")),
        ))),
    }
}

/// What the screen says of a book; `gives_back` where it may be given back, too.
fn said(t: &I18n, gives_back: bool, came: Came) -> StationAnswer {
    let answer = |text, refused| StationAnswer {
        text,
        detail: None,
        refused,
        of_book: true,
        ask: None,
    };
    let due = |key: &str, book: &Handed| {
        t.get_texts(
            key,
            &[("title", &book.title), ("due", &due_text(t, &book.due))],
        )
    };
    match came {
        Came::Lend(LendAnswer::Lent {
            book,
            shorter,
            had_before,
        }) => StationAnswer {
            detail: match (shorter, had_before) {
                (true, _) => Some(t.get("station-lent-shorter")),
                (false, true) => Some(t.get("station-lent-before")),
                (false, false) => None,
            },
            ..answer(due("station-lent", &book), false)
        },
        Came::Lend(LendAnswer::Yours(book)) => StationAnswer {
            ask: Some(StationAsk::Yours {
                barcode: book.barcode.clone(),
                gives_back,
            }),
            ..answer(due("station-yours", &book), false)
        },
        Came::Lend(LendAnswer::Costs {
            barcode,
            title,
            amount,
        }) => StationAnswer {
            ask: Some(StationAsk::Costs {
                barcode,
                cents: amount.0,
            }),
            ..answer(
                t.get_texts(
                    "station-costs",
                    &[("title", &title), ("amount", &money(t, amount))],
                ),
                false,
            )
        },
        Came::Lend(LendAnswer::WithDebt {
            barcode,
            title,
            amount,
        }) => StationAnswer {
            ask: Some(StationAsk::WithDebt {
                barcode,
                cents: amount.map(|amount| amount.0),
            }),
            ..answer(asks_with_debt(t, &title, amount), false)
        },
        Came::Lend(LendAnswer::Refused { title, why }) => match title {
            Some(title) => StationAnswer {
                detail: Some(t.get(why_key(why))),
                ..answer(t.get_with("station-not-lent", "title", &title), true)
            },
            None => answer(t.get(why_key(why)), true),
        },
        // Several books have a line each, which [`batch`] draws from the answer above.
        Came::Several(_) => answer(String::new(), false),
        Came::Renewed(Ok(book)) => answer(due("station-renewed", &book), false),
        Came::Renewed(Err(why)) => StationAnswer {
            detail: Some(t.get(match why {
                NotRenewed::NotYours => "station-renew-not-yours",
                NotRenewed::TooMany => "station-renew-too-many",
                NotRenewed::TooSoon => "station-renew-too-soon",
                NotRenewed::Waited => "station-renew-waited",
                NotRenewed::Lending(why) => why_key(why),
            })),
            ..answer(t.get("station-not-renewed"), true)
        },
        Came::Back(Ok(back)) => StationAnswer {
            detail: Some(t.get(if back.to_staff {
                "station-back-to-staff"
            } else {
                "station-back-to-shelf"
            })),
            ..answer(t.get_with("station-back", "title", &back.title), false)
        },
        Came::Back(Err(why)) => match why {
            NotTaken::Unknown => answer(t.get("station-why-unknown"), true),
            NotTaken::Elsewhere(Some(branch)) => answer(
                t.get_with("station-back-elsewhere", "branch", &branch),
                true,
            ),
            NotTaken::Elsewhere(None) | NotTaken::Staff => {
                answer(t.get("station-back-staff"), true)
            }
        },
    }
}

/// What is asked of who owes more than the limit, with what the loan costs.
fn asks_with_debt(t: &I18n, title: &str, amount: Option<Money>) -> String {
    match amount {
        Some(amount) => t.get_texts(
            "station-debt-costs",
            &[("title", title), ("amount", &money(t, amount))],
        ),
        None => t.get_with("station-debt", "title", title),
    }
}

const fn why_key(why: Why) -> &'static str {
    match why {
        Why::Unknown => "station-why-unknown",
        Why::OnLoan => "station-why-on-loan",
        Why::Held => "station-why-held",
        Why::NotForLoan => "station-why-not-for-loan",
        Why::InKit => "station-why-in-kit",
        Why::Limit => "station-why-limit",
        Why::Owes => "station-why-owes",
        Why::Late => "station-why-late",
        Why::Blocked => "station-why-blocked",
        Why::Staff => "station-why-staff",
    }
}

/// The screen of a visit, with the loans and the holds when the station shows them or they were
/// asked for.
async fn visit_page(
    state: &AppState,
    here: &Here,
    id: &str,
    visit: Visit,
    shows: Shows,
) -> Response {
    let t = &state.inner.i18n;
    let entry = &here.station.entry;
    let loans = if entry.shows_loans || shows.loans {
        match loans(state, here, visit.patron).await {
            Some(loans) => Some(loans),
            None => return unavailable(),
        }
    } else {
        None
    };
    let holds = if entry.shows_holds || shows.holds {
        match holds(state, visit.patron).await {
            Some(holds) => Some(holds),
            None => return unavailable(),
        }
    } else {
        None
    };
    let refused = (shows.said.as_ref()).is_some_and(|said| said.refused);
    let page = render(&StationVisit {
        t,
        csrf: &here.csrf(),
        name: &entry.name,
        greeting: &visit.greeting,
        idle_seconds: entry.idle_seconds,
        said: shows.said,
        batch: shows.batch,
        several: visit.several,
        lent: visit.lent.iter().map(|book| shown(t, book)).collect(),
        loans,
        holds,
        takes_back: entry.takes_back,
    });
    debug_assert!(!id.is_empty(), "a visit has a number");
    let status = if refused {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    no_store((status, page).into_response())
}

fn shown(t: &I18n, book: &Handed) -> StationBook {
    StationBook {
        barcode: book.barcode.clone(),
        title: book.title.clone(),
        due: due_text(t, &book.due),
        late: false,
        renews: false,
    }
}

/// The loans of the patron (item 11); `None` when they cannot be read.
async fn loans(state: &AppState, here: &Here, patron: PatronId) -> Option<Vec<StationBook>> {
    let loans = state.loans.clone()?;
    let (desk, station, at) = (here.desk.clone(), here.station.clone(), now(state));
    let moment: Zoned = at.clone();
    let found = tokio::task::spawn_blocking(move || {
        Counter {
            place: Place::Station(station.id),
            branch: station.entry.branch,
            stations: &*desk.register,
            loans: &*loans,
            items: &*desk.items,
        }
        .renewable(patron, &at)
    })
    .await
    .ok()?
    .ok()?;
    let t = &state.inner.i18n;
    Some(
        found
            .into_iter()
            .map(|(loan, renews)| StationBook {
                late: loan.due < moment,
                due: due_text(t, &loan.due),
                barcode: loan.barcode,
                title: loan.title,
                renews,
            })
            .collect(),
    )
}

/// The holds of the patron, as the staff reads them (item 11a); `None` when they cannot be read.
async fn holds(state: &AppState, patron: PatronId) -> Option<Vec<StationHold>> {
    let (loans, today) = (state.loans.clone()?, now(state).date());
    let holds = tokio::task::spawn_blocking(move || loans.holds(patron, today))
        .await
        .ok()?
        .ok()?;
    let rows = crate::patron_holds::hold_rows(&state.inner.i18n, &holds);
    Some(
        rows.into_iter()
            .zip(&holds)
            .map(|(row, hold)| StationHold {
                title: row.title,
                pickup: row.pickup,
                status: row.status,
                ready: hold.found == Some(Found::Waiting),
            })
            .collect(),
    )
}

/// The form of "Finish".
#[derive(Deserialize)]
struct EndForm {
    csrf: String,
}

/// `POST /autoatendimento/sair`: the visit ends, and the screen says what was lent (item 13).
async fn leave(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<EndForm>,
) -> Response {
    let here = match here(&state, &headers).await {
        Ok(here) => here,
        Err(response) => return *response,
    };
    if !tokens_match(&here.csrf(), &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ended = cookie(&headers, VISIT_COOKIE).and_then(|id| here.desk.visits.end(&id));
    let Some(visit) = ended.filter(|visit| !visit.lent.is_empty()) else {
        return start_page(&state, &here, None);
    };
    let t = &state.inner.i18n;
    let count = u64::try_from(visit.lent.len()).unwrap_or(u64::MAX);
    let page = render(&StationEnd {
        t,
        name: &here.station.entry.name,
        idle_seconds: here.station.entry.idle_seconds,
        total: t.get_numbers("station-end-total", &[("count", count)]),
        day: due_text(t, &now(&state)),
        lent: visit.lent.iter().map(|book| shown(t, book)).collect(),
    });
    let mut response = no_store(page.into_response());
    set_cookie(&mut response, &expired_cookie(VISIT_COOKIE));
    response
}
