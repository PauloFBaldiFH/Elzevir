// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's Privacy page and the download of their own data
//! (docs/specs/opac/patron-account.md, items 64 to 70; docs/specs/circulation/lgpd.md,
//! item 34), and the request to erase them (items 78 to 81).
//!
//! Koha: `opac/opac-privacy.pl`, which holds only the reading history choice.

use std::time::Instant;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::own_data::{KeptSection, MonthOpenings, kept, openings};
use elzevir_app::own_password::confirms;
use elzevir_app::patron_account::{PatronAccountError, PatronIdentity};
use elzevir_app::patron_erasure::{ErasureCommand, ErasureState, OwnErasure};
use elzevir_app::patrons::HistoryPart;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{I18n, OpacPrivacy, PrivacyErasure, PrivacyMonth, PrivacyProof};
use serde::Deserialize;
use serde_json::Value;

use crate::institutional_login::{Act, NotTheirs, refuses_patron_password, ways_to_confirm};
use crate::patron_login::{Place, current_patron, no_store};
use crate::security::tokens_match;
use crate::session::{Live, ProvedAgain};
use crate::{AppState, WebConfig, render};

/// The routes of the page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/conta/privacidade", get(page))
        .route("/conta/privacidade/exportar", post(download))
        .route("/conta/privacidade/esquecer", post(forget))
        .route("/conta/privacidade/apagar", post(ask_erasure))
        .route("/conta/privacidade/apagar/desistir", post(withdraw_erasure))
}

/// The message that names the export's section `key` (item 65).
fn section_message(key: &str) -> String {
    format!("opac-privacy-kept-{}", key.replace('_', "-"))
}

/// The name of a section of the export on the page (item 65).
fn section_name(t: &I18n, section: &KeptSection) -> String {
    let key = section_message(&section.key);
    if t.has(&key) {
        t.get(&key)
    } else {
        // A section the export gained before the page named it: still said (item 65).
        t.get_with("opac-privacy-kept-other", "key", &section.key)
    }
}

/// Whether the record says the patron keeps a reading history.
fn keeps_history(document: &Value) -> bool {
    document
        .get("patron")
        .and_then(|patron| patron.get("reading_history"))
        .and_then(Value::as_i64)
        == Some(1)
}

/// Whether someone with a record in the library answers for the patron: a guarantor outside it
/// has no card number in the export, and gets no notice.
fn has_guarantor_patron(document: &Value) -> bool {
    document
        .get("guarantors")
        .and_then(Value::as_array)
        .is_some_and(|guarantors| {
            guarantors
                .iter()
                .any(|guarantor| guarantor.get("cardnumber").is_some_and(Value::is_string))
        })
}

/// How many returned loans and ended holds of `document` still carry the patron's name.
fn kept_history(document: &Value) -> (u64, u64) {
    let rows = |key: &str| {
        (document.get(key).and_then(Value::as_array)).map_or(0, |rows| rows.len() as u64)
    };
    (rows("returned_loans"), rows("ended_holds"))
}

/// The sentences of "For how long", from the retention in force (item 66). `(loans, holds)`
/// is what still carries the patron's name, which outlives a consent taken back.
fn periods(
    t: &I18n,
    config: &WebConfig,
    keeps_history: bool,
    (loans, holds): (u64, u64),
) -> Vec<String> {
    let days = |key: &str, days: u32| t.get_numbers(key, &[("days", u64::from(days))]);
    let history = match (keeps_history, config.reading_history_days) {
        (true, Some(period)) => days("opac-privacy-history-kept-days", period),
        (true, None) => t.get("opac-privacy-history-kept"),
        (false, None) if loans + holds > 0 => t.get_numbers(
            "opac-privacy-history-left",
            &[("loans", loans), ("holds", holds)],
        ),
        (false, Some(period)) if loans + holds > 0 => t.get_numbers(
            "opac-privacy-history-left-days",
            &[("loans", loans), ("holds", holds), ("days", period.into())],
        ),
        (false, _) => t.get("opac-privacy-history-not-kept"),
    };
    let expired = config.anonymize_expired_days.map_or_else(
        || t.get("opac-privacy-expired-kept"),
        |period| days("opac-privacy-expired-days", period),
    );
    let suggestions = config.suggestions_days.map_or_else(
        || t.get("opac-privacy-suggestions-kept"),
        |period| days("opac-privacy-suggestions-days", period),
    );
    let mut said = vec![history, expired, suggestions, t.get("opac-privacy-account")];
    if config.notices_copied {
        said.push(t.get("opac-privacy-notices-copied"));
    }
    said
}

/// The sentence on who returned an Item last, whose names go after `days`; zero for when later
/// returns take their place (docs/specs/circulation/lgpd.md, item 59).
fn last_borrowers(t: &I18n, days: u32) -> String {
    if days == 0 {
        t.get("opac-privacy-last-borrowers")
    } else {
        t.get_numbers(
            "opac-privacy-last-borrowers-days",
            &[("days", u64::from(days))],
        )
    }
}

/// A month of openings, named in the interface language (item 67).
fn month(t: &I18n, openings: &MonthOpenings) -> PrivacyMonth {
    PrivacyMonth {
        month: t.get_texts(
            "calendar-month-title",
            &[
                (
                    "month",
                    &t.get(&format!("calendar-month-{}", openings.month)),
                ),
                ("year", &openings.year.to_string()),
            ],
        ),
        opened: openings.opened,
        id_number_shown: openings.id_number_shown,
        sensitive_shown: openings.sensitive_shown,
        copied: openings.copied,
    }
}

/// What the page says after a form was sent.
#[derive(Default)]
struct Said {
    /// The download's refusal (item 68).
    download: Option<&'static str>,
    /// The forget form's refusal (item 73).
    forget: Option<&'static str>,
    /// What forgetting the history did (item 73).
    forgotten: Option<String>,
    /// The refusal of the request to erase, or of taking it back (items 80 and 81).
    erase: Option<&'static str>,
    /// What the request to erase did (items 80 and 81).
    erased: Option<&'static str>,
}

/// How the patron proves again who they are, for the acts that ask for it (item 68).
#[derive(Default)]
struct Proof {
    /// The password kept here does it.
    password: bool,
    /// The institution's sign-ins that do it for the download, and for the erasure.
    download: Vec<(String, String)>,
    erasure: Vec<(String, String)>,
    /// What was proved there and waits for its act.
    proved: Option<ProvedAgain>,
}

impl Proof {
    /// The ways of `session`. The password is not one of them while the library accepts only
    /// the institution's sign-in from this patron, nor when they have none
    /// (docs/specs/operations/institutional-login.md, item 36).
    async fn of(state: &AppState, session: &Live<PatronIdentity>) -> Self {
        let patron = session.identity.id;
        let download = ways_to_confirm(state, patron, Act::Baixar).await;
        let erasure = ways_to_confirm(state, patron, Act::Apagar).await;
        let password = download.is_empty() || {
            let refused = refuses_patron_password(state, patron).await;
            refused == Some(false) && has_password(state, patron).await
        };
        let sessions = &state.inner.patron_sessions;
        Self {
            password,
            download,
            erasure,
            proved: sessions.proved_again(&session.csrf, Instant::now()),
        }
    }

    fn part(&self, ways: &[(String, String)], act: &ProvedAgain) -> PrivacyProof {
        PrivacyProof {
            password: self.password,
            ways: ways.to_vec(),
            proved: self.proved.as_ref() == Some(act),
        }
    }
}

async fn has_password(state: &AppState, patron: PatronId) -> bool {
    let Some(passwords) = state.own_passwords.clone() else {
        return false;
    };
    let own = tokio::task::spawn_blocking(move || passwords.own_password(patron)).await;
    matches!(own, Ok(Ok(Some(own))) if own.password_hash.is_some())
}

/// What the page shows of the patron.
struct Own {
    /// How they prove again who they are.
    proof: Proof,
    /// The staff export's document.
    document: Value,
    /// The request to erase the data, while the library answers such requests.
    erasure: Option<OwnErasure>,
    /// Where the library's policy is answered, while patrons are asked.
    policy: Option<&'static str>,
    /// The library lets patrons correct their details in the account.
    corrects: bool,
    /// The library keeps who returned each Item last, and for how many days; zero until
    /// later returns take their place (lgpd.md, item 59).
    last_borrowers: Option<u32>,
    /// The library keeps the last day each patron was active (lgpd.md, item 64).
    last_active: bool,
    /// Whether the patron's notices also go to their guarantors (guarantors.md, item 21).
    to_guarantors: bool,
}

/// The "Erase my data" part (items 79 to 82).
fn erasure(state: &AppState, own: &OwnErasure, said: &Said) -> PrivacyErasure {
    let t = &state.inner.i18n;
    let zone = &state.inner.config.time_zone;
    let day = |at: jiff::Timestamp| crate::patrons::shown(t, at.to_zoned(zone.clone()).date());
    let asked = match &own.state {
        Some(ErasureState::Waiting { asked_at }) => Some((*asked_at, own.closed)),
        Some(ErasureState::Declined { .. }) | None => None,
    };
    let (waiting, declined) = match &own.state {
        Some(ErasureState::Waiting { asked_at }) => (Some(day(*asked_at)), None),
        Some(ErasureState::Declined {
            answered_at,
            answer,
        }) => (None, Some((day(*answered_at), answer.clone()))),
        None => (None, None),
    };
    PrivacyErasure {
        waiting,
        declined,
        loans: own.obstacles.loans,
        holds: own.obstacles.holds,
        owed: crate::patron_erasure::owed(t, &own.obstacles),
        closing: crate::policy_consent::closing(
            state,
            asked,
            own.reflection_days,
            [
                "opac-privacy-erase-closing-before",
                "opac-privacy-erase-closing-until",
                "opac-privacy-erase-closing-done",
            ],
        ),
        error: said.erase,
        done: said.erased,
    }
}

/// The page over `own`, with what the last form sent says.
fn view(state: &AppState, csrf: &str, own: &Own, said: Said, status: StatusCode) -> Response {
    let t = &state.inner.i18n;
    let document = &own.document;
    let mut response = render(&OpacPrivacy {
        t,
        csrf,
        purposes: elzevir_app::own_data::purposes(document),
        kept: kept(document)
            .iter()
            .map(|section| (section_name(t, section), section.rows))
            .collect(),
        periods: periods(
            t,
            &state.inner.config,
            keeps_history(document),
            kept_history(document),
        )
        .into_iter()
        .chain(own.last_borrowers.map(|days| last_borrowers(t, days)))
        .chain(own.last_active.then(|| t.get("opac-privacy-last-active")))
        .chain(
            (own.to_guarantors && has_guarantor_patron(document))
                .then(|| t.get("opac-privacy-notices-to-guarantors")),
        )
        .collect(),
        policy: own.policy,
        openings: openings(document, &state.inner.config.time_zone)
            .iter()
            .map(|openings| month(t, openings))
            .collect(),
        corrects: own.corrects,
        erasure: own.erasure.as_ref().map(|own| erasure(state, own, &said)),
        prove_download: own.proof.part(&own.proof.download, &ProvedAgain::Download),
        prove_erasure: own.proof.part(&own.proof.erasure, &ProvedAgain::Erasure),
        error: said.download,
        forget_error: said.forget,
        forgotten: said.forgotten,
    });
    *response.status_mut() = status;
    no_store(response)
}

/// The patron's export and request to erase, or the answer when there is no such patron
/// (item 70).
async fn own_data(state: &AppState, session: &Live<PatronIdentity>) -> Result<Own, Response> {
    let patron = session.identity.id;
    let Some(accounts) = state.accounts.clone() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    let corrects = state.details.is_some()
        && match crate::policy_in_force::read_opac(state).await {
            Ok(policy) => policy.patron_details().value,
            Err(status) => return Err(status.into_response()),
        };
    let (last_borrowers, last_active, to_guarantors) =
        match crate::policy_in_force::read(state).await {
            Ok(policy) => (
                (policy.last_borrowers().value > 0).then(|| policy.last_borrowers_days().value),
                !policy.patron_activity().value.is_empty(),
                policy.copy_to_guarantors().value,
            ),
            Err(status) => return Err(status.into_response()),
        };
    let erasures = state.erasures.clone();
    let read = move || {
        let Some(document) = accounts.own_data(patron)? else {
            return Ok(None);
        };
        let erasure = match erasures {
            Some(erasures) => erasures.own(patron)?,
            None => None,
        };
        Ok::<_, PatronAccountError>(Some((document, erasure)))
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(Some((document, erasure)))) => Ok(Own {
            proof: Proof::of(state, session).await,
            document,
            erasure,
            policy: crate::policy_consent::on_account(state, patron).await.link,
            corrects,
            last_borrowers,
            last_active,
            to_guarantors,
        }),
        Ok(Ok(None)) => Err(no_store(crate::opac::not_found(state))),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// Query string of the page after a request to erase.
#[derive(Deserialize)]
pub(crate) struct PageParams {
    /// What was done: `enviado` or `retirado`.
    pedido: Option<String>,
    /// The act that the patron went to the institution's sign-in for.
    confirma: Option<Act>,
    /// Why it was not confirmed there.
    nao: Option<NotTheirs>,
}

/// `GET /conta/privacidade` (items 64 to 67). Reading it is not logged.
async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    if state.accounts.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    match own_data(&state, &session).await {
        Ok(own) => {
            let not_confirmed = params.nao.map(NotTheirs::message_key);
            let of = |act| not_confirmed.filter(|_| params.confirma == Some(act));
            let said = Said {
                download: of(Act::Baixar),
                erase: of(Act::Apagar),
                erased: match params.pedido.as_deref() {
                    Some("enviado") => Some("opac-privacy-erase-asked"),
                    Some("retirado") => Some("opac-privacy-erase-withdrawn"),
                    _ => None,
                },
                ..Said::default()
            };
            view(&state, &session.csrf, &own, said, StatusCode::OK)
        }
        Err(response) => response,
    }
}

/// Whether the patron proved again who they are, for `act`: at the institution's sign-in, once,
/// or by the password `typed` (item 68).
async fn proved(
    state: &AppState,
    session: &Live<PatronIdentity>,
    act: &ProvedAgain,
    typed: String,
) -> Result<Result<(), (&'static str, StatusCode)>, Response> {
    let sessions = &state.inner.patron_sessions;
    let there = sessions.take_proved_again(&session.csrf, Instant::now(), |what| {
        (what == act).then_some(())
    });
    if there.is_some() {
        return Ok(Ok(()));
    }
    match refuses_patron_password(state, session.identity.id).await {
        Some(false) => checked_password(state, session.identity.id, typed).await,
        Some(true) => Ok(Err((
            "opac-confirm-needed",
            StatusCode::UNPROCESSABLE_ENTITY,
        ))),
        None => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The patron's password typed again (item 68): the refusal's message and status inside,
/// the whole answer outside when the patron or the storage is not there.
async fn checked_password(
    state: &AppState,
    patron: PatronId,
    typed: String,
) -> Result<Result<(), (&'static str, StatusCode)>, Response> {
    let Some(passwords) = state.own_passwords.clone() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    let own = match tokio::task::spawn_blocking(move || passwords.own_password(patron)).await {
        Ok(Ok(Some(own))) => own,
        Ok(Ok(None)) => return Err(no_store(crate::opac::not_found(state))),
        Ok(Err(_)) | Err(_) => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let attempts = &state.attempts;
    // Counted as a sign-in, so an open session cannot be used to guess (item 68).
    if !attempts.begin_from(&own.cardnumber, Place::Session, Instant::now()) {
        return Ok(Err(("opac-login-locked", StatusCode::TOO_MANY_REQUESTS)));
    }
    let card = own.cardnumber.clone();
    // Argon2 is blocking work.
    let confirmed = tokio::task::spawn_blocking(move || confirms(&own, &typed))
        .await
        .map_err(|_| {
            attempts.unjudged_from(&card, Place::Session);
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        })?;
    if !confirmed {
        return Ok(Err((
            "opac-privacy-wrong-password",
            StatusCode::UNPROCESSABLE_ENTITY,
        )));
    }
    attempts.succeeded_from(&card, Place::Session);
    Ok(Ok(()))
}

/// Fields of the download form.
#[derive(Deserialize)]
pub(crate) struct DownloadFields {
    csrf: String,
    #[serde(default)]
    senha: String,
}

/// `POST /conta/privacidade/exportar`: the patron's password again, then the staff
/// export's document as a download (items 68 and 69). Nothing is logged.
async fn download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<DownloadFields>,
) -> Response {
    if state.accounts.is_none() || state.own_passwords.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let password = match proved(&state, &session, &ProvedAgain::Download, fields.senha).await {
        Ok(password) => password,
        Err(response) => return response,
    };
    let own = match own_data(&state, &session).await {
        Ok(own) => own,
        Err(response) => return response,
    };
    if let Err((key, status)) = password {
        let said = Said {
            download: Some(key),
            ..Said::default()
        };
        return view(&state, &session.csrf, &own, said, status);
    }
    let Ok(body) = serde_json::to_string_pretty(&own.document) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"meus-dados.json\"",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

/// Fields of the forget form.
#[derive(Deserialize)]
pub(crate) struct ForgetFields {
    csrf: String,
    /// `emprestimos`, `reservas` or `tudo`.
    parte: String,
    /// The box that says it cannot be undone, ticked.
    confirmo: Option<String>,
}

/// The part named in the form, Koha's three choices (item 73).
fn part(code: &str) -> Option<HistoryPart> {
    match code {
        "emprestimos" => Some(HistoryPart::Loans),
        "reservas" => Some(HistoryPart::Holds),
        "tudo" => Some(HistoryPart::All),
        _ => None,
    }
}

/// `POST /conta/privacidade/esquecer`: the patron's name off their returned loans, ended
/// holds or both, with the box ticked (items 73 and 74).
async fn forget(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ForgetFields>,
) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let Some(part) = part(&fields.parte) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let patron = session.identity.id;
    let (said, status) = if fields.confirmo.is_some() {
        let done = tokio::task::spawn_blocking(move || accounts.forget_history(patron, part)).await;
        let Ok(Ok((loans, holds))) = done else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let number = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
        let forgotten = state.inner.i18n.get_numbers(
            "opac-privacy-forgotten",
            &[("loans", number(loans)), ("holds", number(holds))],
        );
        let said = Said {
            forgotten: Some(forgotten),
            ..Said::default()
        };
        (said, StatusCode::OK)
    } else {
        let said = Said {
            forget: Some("opac-privacy-forget-unconfirmed"),
            ..Said::default()
        };
        (said, StatusCode::UNPROCESSABLE_ENTITY)
    };
    // Read after the change, so the counts of "What we keep" already follow it.
    match own_data(&state, &session).await {
        Ok(own) => view(&state, &session.csrf, &own, said, status),
        Err(response) => response,
    }
}

/// Fields of the request to erase the data.
#[derive(Deserialize)]
pub(crate) struct EraseFields {
    csrf: String,
    #[serde(default)]
    senha: String,
    /// The box that says it cannot be undone, ticked.
    confirmo: Option<String>,
}

/// `POST /conta/privacidade/apagar`: the password again, then the box, then the request,
/// which waits for the staff (item 80).
async fn ask_erasure(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<EraseFields>,
) -> Response {
    if state.accounts.is_none() || state.erasures.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    let act = ProvedAgain::Erasure;
    let sessions = &state.inner.patron_sessions;
    // What was proved at the institution counts once, so it is not spent on an empty box.
    let waits = fields.confirmo.is_none()
        && sessions
            .proved_again(&session.csrf, Instant::now())
            .as_ref()
            == Some(&act);
    let password = if waits {
        Ok(())
    } else {
        match proved(&state, &session, &act, fields.senha).await {
            Ok(password) => password,
            Err(response) => return response,
        }
    };
    let refusal = match password {
        Err(refusal) => refusal,
        Ok(()) if fields.confirmo.is_none() => (
            "opac-privacy-forget-unconfirmed",
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        Ok(()) => {
            let at = jiff::Timestamp::now();
            match send(&state, ErasureCommand::Ask { patron, at }).await {
                Ok(None) => return done("enviado"),
                Ok(Some(key)) => (key, StatusCode::UNPROCESSABLE_ENTITY),
                Err(response) => return response,
            }
        }
    };
    erase_refused(&state, &session, refusal).await
}

/// Fields of taking the request back.
#[derive(Deserialize)]
pub(crate) struct WithdrawFields {
    csrf: String,
}

/// `POST /conta/privacidade/apagar/desistir`: takes back the request that waits (item 81).
async fn withdraw_erasure(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<WithdrawFields>,
) -> Response {
    if state.accounts.is_none() || state.erasures.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    match send(&state, ErasureCommand::Withdraw(patron)).await {
        Ok(None) => done("retirado"),
        Ok(Some(key)) => {
            let refusal = (key, StatusCode::UNPROCESSABLE_ENTITY);
            erase_refused(&state, &session, refusal).await
        }
        Err(response) => response,
    }
}

/// Sends the patron's own `command`; the message of its refusal, if refused.
async fn send(state: &AppState, command: ErasureCommand) -> Result<Option<&'static str>, Response> {
    let Some(erasures) = state.erasures.clone() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    match tokio::task::spawn_blocking(move || erasures.send(command)).await {
        Ok(Ok(Ok(_))) => Ok(None),
        Ok(Ok(Err(refusal))) => Ok(Some(refusal.message_key())),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// Back to the page's own part, which says what was done and takes the focus.
fn done(what: &str) -> Response {
    no_store(
        Redirect::to(&format!(
            "/conta/privacidade?pedido={what}#privacy-erase-title"
        ))
        .into_response(),
    )
}

/// The page with why the request was refused.
async fn erase_refused(
    state: &AppState,
    session: &Live<PatronIdentity>,
    (key, status): (&'static str, StatusCode),
) -> Response {
    match own_data(state, session).await {
        Ok(own) => {
            let said = Said {
                erase: Some(key),
                ..Said::default()
            };
            view(state, &session.csrf, &own, said, status)
        }
        Err(response) => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::own_data::SECTIONS;

    #[test]
    fn every_section_has_a_name_in_both_languages() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for key in SECTIONS {
                assert!(t.has(&section_message(key)), "{key}");
            }
            assert!(t.has("opac-privacy-kept-other"));
        }
    }

    #[test]
    fn the_periods_follow_the_retention_in_force() {
        let t = I18n::english().unwrap();
        let mut config = WebConfig::default();
        let open = periods(&t, &config, true, (2, 0));
        assert!(open[0].contains("until you ask to forget"), "{open:?}");
        // Taking the consent back erases nothing, and the page says so.
        let left = periods(&t, &config, false, (2, 1));
        assert!(
            left[0].contains("2 returned loans") && left[0].contains("1 ended hold still carry"),
            "{left:?}"
        );
        assert!(open[1].contains("until the library anonymizes it"));
        config.reading_history_days = Some(730);
        config.anonymize_expired_days = Some(1);
        config.suggestions_days = Some(90);
        let set = periods(&t, &config, true, (0, 0));
        assert!(set[0].contains("for 730 days"), "{set:?}");
        assert!(set[1].contains("anonymized 1 day after"), "{set:?}");
        assert!(set[2].contains("deleted 90 days after"), "{set:?}");
        let left = periods(&t, &config, false, (1, 0));
        assert!(left[0].contains("for 730 days"), "{left:?}");
        let not_kept = periods(&t, &config, false, (0, 0));
        assert!(not_kept[0].contains("without your name"), "{not_kept:?}");
    }
}
