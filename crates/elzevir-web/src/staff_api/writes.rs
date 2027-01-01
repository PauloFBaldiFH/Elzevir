// SPDX-License-Identifier: GPL-3.0-or-later
//! The patrons another system registers and changes (docs/specs/operations/staff-api.md, items
//! 11 to 15, 21 and 22). Each write is the command of the screen, sent by the account of the
//! system.
//!
//! Koha: `Koha::REST::V1::Patrons::add` and `update`.

use axum::body::Bytes;
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse as _, Json, Response};
use elzevir_app::account_messages::AccountMessage;
use elzevir_app::circulation_rules::CirculationRefusal;
use elzevir_app::commands::WriteCommand;
use elzevir_app::password_recovery::key_hash;
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patron_fields::SensitiveFields;
use elzevir_app::patrons::{
    NewAlike, Patron, PatronCommand, PatronDeskError, PatronRefusal, PatronUpdate, TypedPerson,
};
use elzevir_app::staff::StaffId;
use elzevir_app::system_accounts::{Caller, Words};
use elzevir_app::system_requests::{Made, Once, OnceError, RequestKey};
use elzevir_domain::patron::{PatronFieldId, PatronId};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::fields::{Lists, Sent};
use super::gate::OpenedPatrons;
use super::refusals::{refused, refused_as};
use super::{StaffApi, unavailable};
use crate::AppState;
use crate::api::error;
use crate::category_move::{Answer, Settled};

/// The header with the key of a request (item 15).
const REQUEST_KEY: &str = "idempotency-key";

/// How many times a write over what somebody else just changed is tried again.
const TRIES: usize = 3;

pub(super) fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "not_found")
}

pub(super) fn bad_request() -> Response {
    error(StatusCode::BAD_REQUEST, "bad_request")
}

/// What `body` asks. It is an object: a list would be read as its fields in order.
pub(super) fn asked<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Box<Response>> {
    let first = body.iter().find(|byte| !byte.is_ascii_whitespace());
    if first != Some(&b'{') {
        return Err(Box::new(bad_request()));
    }
    serde_json::from_slice(body).map_err(|_| Box::new(bad_request()))
}

/// What a write answers with: how the record is now, in what the other system needs to go on.
#[derive(Serialize)]
struct Written {
    patron: i64,
    card: String,
    expires: Option<String>,
    /// What was charged for the enrolment, in cents.
    #[serde(skip_serializing_if = "Option::is_none")]
    fee: Option<i64>,
}

/// The answer about `patron` as the record is now, with the version the next change sends
/// back; `Err` with the answer when there is none to give.
async fn written(
    state: &AppState,
    actor: StaffId,
    patron: PatronId,
    status: StatusCode,
) -> Result<(Patron, Response), Response> {
    let found = seen(state, actor, patron).await?;
    let body = Written {
        patron: patron.0,
        card: found.fields.cardnumber.clone(),
        expires: found.fields.expires.map(|day| day.to_string()),
        fee: None,
    };
    Ok((found, (status, Json(body)).into_response()))
}

fn finished(mut response: Response, patron: &Patron) -> Response {
    if let Ok(tag) = HeaderValue::from_str(&format!("\"{}\"", patron.row_version)) {
        response.headers_mut().insert(header::ETAG, tag);
    }
    response
        .extensions_mut()
        .insert(OpenedPatrons(vec![patron.id]));
    response
}

/// The patron, when the account sees them (item 12).
pub(super) async fn seen(
    state: &AppState,
    actor: StaffId,
    id: PatronId,
) -> Result<Patron, Response> {
    let Some(desk) = state.patrons.clone() else {
        return Err(unavailable());
    };
    let read = tokio::task::spawn_blocking(move || {
        if desk.out_of_sight(actor, id)?.is_some() {
            return Ok(None);
        }
        desk.patron(id)
    });
    match read.await {
        Ok(Ok(Some(patron))) => Ok(patron),
        Ok(Ok(None)) => Err(not_found()),
        Ok(Err(_)) | Err(_) => Err(unavailable()),
    }
}

/// What a change by another system leaves covered, for the History
/// (patron-attributes.md, item 29).
fn still_covered(covered: Vec<PatronFieldId>) -> SensitiveFields {
    SensitiveFields {
        covered,
        ..SensitiveFields::default()
    }
}

/// The key of the request, which each write that creates something asks for.
fn request_key(headers: &HeaderMap) -> Option<RequestKey> {
    let mut sent = headers.get_all(REQUEST_KEY).iter();
    match (sent.next(), sent.next()) {
        (Some(one), None) => one.to_str().ok().and_then(RequestKey::read),
        _ => None,
    }
}

/// A request to write once, before the write is known.
pub(super) struct Asking {
    api: StaffApi,
    by: StaffId,
    key: RequestKey,
    content: String,
    at: jiff::Timestamp,
}

impl Asking {
    /// The request of `caller` for `path` with `body`; `Err` with the answer for one without
    /// a key.
    pub(super) fn read(
        state: &AppState,
        caller: &Caller,
        headers: &HeaderMap,
        (path, body): (&str, &str),
    ) -> Result<Self, Box<Response>> {
        let Some(api) = state.modules.staff_api().cloned() else {
            return Err(Box::new(not_found()));
        };
        let key = request_key(headers)
            .ok_or_else(|| Box::new(error(StatusCode::BAD_REQUEST, "idempotency_key")))?;
        Ok(Self {
            api,
            by: caller.staff,
            key,
            // The path has no line end, so no other pair makes the same text.
            content: key_hash(&format!("{path}\n{body}")),
            at: crate::circulation::now(state).timestamp(),
        })
    }

    /// What the same request made before; `Err` with the answer when its key was of another.
    pub(super) async fn earlier(&self) -> Result<Option<Made>, Response> {
        let (requests, by) = (std::sync::Arc::clone(&self.api.requests), self.by);
        let (key, at) = (self.key.clone(), self.at);
        let read = tokio::task::spawn_blocking(move || requests.earlier(by, &key, at)).await;
        match read {
            Ok(Ok(Some(earlier))) if earlier.content == self.content => Ok(Some(earlier.made)),
            Ok(Ok(Some(_))) => Err(refused_as("idempotency_key_reused")),
            Ok(Ok(None)) => Ok(None),
            Ok(Err(_)) | Err(_) => Err(unavailable()),
        }
    }

    /// Writes `command`, or finds what the same request made at the same time: whether it is
    /// this one that wrote, and what was made.
    pub(super) async fn write(&self, command: WriteCommand) -> Result<(bool, Made), WriteFailed> {
        let requests = std::sync::Arc::clone(&self.api.requests);
        let once = Once {
            by: self.by,
            key: self.key.clone(),
            content: self.content.clone(),
            at: self.at,
            command,
        };
        match tokio::task::spawn_blocking(move || requests.write(once)).await {
            Ok(Ok(made)) => Ok((true, made)),
            Ok(Err(OnceError::Repeated)) => match self.earlier().await {
                Ok(Some(made)) => Ok((false, made)),
                Ok(None) => Err(WriteFailed::Answer(Box::new(unavailable()))),
                Err(answer) => Err(WriteFailed::Answer(Box::new(answer))),
            },
            Ok(Err(OnceError::Refused(refusal))) => Err(WriteFailed::Refused(refusal)),
            Ok(Err(OnceError::Circulation(refusal))) => {
                Err(WriteFailed::Circulation(Box::new(refusal)))
            }
            Ok(Err(OnceError::Busy | OnceError::Unavailable(_))) | Err(_) => {
                Err(WriteFailed::Answer(Box::new(unavailable())))
            }
        }
    }
}

pub(super) enum WriteFailed {
    Refused(PatronRefusal),
    Circulation(Box<CirculationRefusal>),
    Answer(Box<Response>),
}

/// The refusal of a write on a record, whose absence is not told from being out of sight.
fn refusal(refusal: PatronRefusal, lists: &Lists) -> Response {
    match refusal {
        PatronRefusal::UnknownPatron => not_found(),
        PatronRefusal::Stale => error(StatusCode::PRECONDITION_FAILED, "changed"),
        other => refused(other, lists),
    }
}

/// `POST /api/v1/staff/patrons` (item 21).
pub(super) async fn register(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match registered(&state, &caller, &headers, &body).await {
        Ok(response) | Err(response) => response,
    }
}

async fn registered(
    state: &AppState,
    caller: &Caller,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<Response, Response> {
    let text = std::str::from_utf8(body).map_err(|_| bad_request())?;
    let sent: Sent = asked(body).map_err(|answer| *answer)?;
    let reason = (sent.accept_duplicate.as_ref()).map(|one| Words::new(&one.reason));
    let reason = reason.transpose().map_err(|_| bad_request())?;
    let asking =
        Asking::read(state, caller, headers, (super::PATRONS, text)).map_err(|answer| *answer)?;
    if let Some(made) = asking.earlier().await? {
        return created(state, caller.staff, &made).await;
    }
    let lists = Lists::read(state).await.map_err(|()| unavailable())?;
    let numbers = &state.inner.config.numbers;
    let fields = sent
        .new_patron(crate::patrons::today(state), &lists, numbers)
        .map_err(|problem| problem.answer(&lists))?;
    let command = if let Some(reason) = reason {
        PatronCommand::AddAlike(Box::new(NewAlike { fields, reason }))
    } else {
        let person = TypedPerson {
            surname: fields.surname.clone(),
            first_name: fields.first_name.clone(),
            date_of_birth: fields.date_of_birth,
        };
        if let Some(answer) = alike(state, caller.staff, person).await? {
            // The person found may be the one this same request, sent twice at once, just made.
            return match asking.earlier().await? {
                Some(made) => created(state, caller.staff, &made).await,
                None => Err(answer),
            };
        }
        PatronCommand::Add(Box::new(fields))
    };
    match asking.write(WriteCommand::Patrons(command)).await {
        Ok((wrote, made)) => {
            if wrote {
                crate::account_messages::tell(state, made.patron(), AccountMessage::Welcome).await;
            }
            created(state, caller.staff, &made).await
        }
        Err(WriteFailed::Refused(why)) => Err(refusal(why, &lists)),
        Err(WriteFailed::Answer(answer)) => Err(*answer),
        // Only a hold is refused so.
        Err(WriteFailed::Circulation(_)) => Err(unavailable()),
    }
}

/// The refusal that names who may be the same person, among those the account sees.
async fn alike(
    state: &AppState,
    actor: StaffId,
    person: TypedPerson,
) -> Result<Option<Response>, Response> {
    #[derive(Serialize)]
    struct Body {
        error: &'static str,
        reason: &'static str,
        patrons: Vec<i64>,
    }
    let Some(desk) = state.patrons.clone() else {
        return Err(unavailable());
    };
    let found = tokio::task::spawn_blocking(move || desk.possible_duplicates(actor, &person)).await;
    let Ok(Ok(found)) = found else {
        return Err(unavailable());
    };
    Ok((found.total > 0).then(|| {
        let body = Body {
            error: "refused",
            reason: "possible_duplicate",
            patrons: found.patrons.iter().map(|one| one.id.0).collect(),
        };
        (StatusCode::CONFLICT, Json(body)).into_response()
    }))
}

/// `201`, with where the record is.
async fn created(state: &AppState, actor: StaffId, made: &Made) -> Result<Response, Response> {
    let id = made.patron();
    let (patron, mut response) = written(state, actor, id, StatusCode::CREATED).await?;
    if let Ok(place) = HeaderValue::from_str(&format!("{}/{}", super::PATRONS, id.0)) {
        response.headers_mut().insert(header::LOCATION, place);
    }
    Ok(finished(response, &patron))
}

/// The version of the record the change was made over (item 14).
fn version(headers: &HeaderMap) -> Result<i64, Box<Response>> {
    let mut sent = headers.get_all(header::IF_MATCH).iter();
    let one = match (sent.next(), sent.next()) {
        (Some(one), None) => one,
        (None, _) => {
            return Err(Box::new(error(
                StatusCode::PRECONDITION_REQUIRED,
                "if_match",
            )));
        }
        _ => return Err(Box::new(bad_request())),
    };
    one.to_str()
        .ok()
        .and_then(|text| text.strip_prefix('"')?.strip_suffix('"')?.parse().ok())
        // A tag this record never had is an old one.
        .ok_or_else(|| Box::new(error(StatusCode::PRECONDITION_FAILED, "changed")))
}

/// `PATCH /api/v1/staff/patrons/{id}`: changes only the fields sent.
pub(super) async fn change(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match changed(&state, &caller, &id, &headers, &body).await {
        Ok(response) | Err(response) => response,
    }
}

async fn changed(
    state: &AppState,
    caller: &Caller,
    id: &str,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<Response, Response> {
    let id = id.parse().map(PatronId).map_err(|_| not_found())?;
    let sent: Sent = asked(body).map_err(|answer| *answer)?;
    if sent.accept_duplicate.is_some() {
        return Err(bad_request());
    }
    let row_version = version(headers).map_err(|answer| *answer)?;
    let stored = seen(state, caller.staff, id).await?;
    if stored.row_version != row_version {
        return Err(error(StatusCode::PRECONDITION_FAILED, "changed"));
    }
    let Some(desk) = state.patrons.clone() else {
        return Err(unavailable());
    };
    let lists = Lists::read(state).await.map_err(|()| unavailable())?;
    sent.leaves_covered(&stored.covered, &lists)
        .map_err(|problem| problem.answer(&lists))?;
    let mut fields = sent
        .over(&stored.fields, &lists, &state.inner.config.numbers)
        .map_err(|problem| problem.answer(&lists))?;
    // The screen asks what to take from the new category; here nobody answers, so it is what
    // the library has the question start with. What the form of the new category leaves out
    // is kept, the answer the screen marks (patron-form.md, item 29).
    let mut answer = Answer::default();
    let (notices, left_out) = loop {
        let settled = crate::category_move::settle(state, &desk, &stored, &mut fields, answer);
        match settled.await.map_err(|_| unavailable())? {
            Settled::Save { notices, erase } => break (notices, erase),
            Settled::Ask(questions) => {
                answer.category = fields.category.0;
                answer.taken.expiry = questions.expiry.is_some_and(|(proposed, _)| proposed);
                answer.taken.notices = questions.notices.unwrap_or_default();
                answer.erase_left = Some(false);
            }
        }
    };
    let mut erase = sent.erased(&lists);
    erase.extend(left_out);
    let update = PatronUpdate {
        patron: id,
        row_version,
        category_notices: notices,
        checked_on: Some(crate::patrons::today(state)),
        erase,
        sensitive: still_covered(stored.covered),
        fields,
    };
    let actor = caller.staff;
    let command = PatronCommand::Update(Box::new(update));
    match tokio::task::spawn_blocking(move || desk.apply(actor, command)).await {
        Ok(Ok(_)) => {
            let (patron, response) = written(state, actor, id, StatusCode::OK).await?;
            Ok(finished(response, &patron))
        }
        Ok(Err(PatronDeskError::Refused(why))) => Err(refusal(why, &lists)),
        Ok(Err(_)) | Err(_) => Err(unavailable()),
    }
}

/// The body of `POST /api/v1/staff/patrons/{id}/enrolment`: to a day, or by the category.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enrolling {
    #[serde(default)]
    until: Option<Date>,
}

/// `POST /api/v1/staff/patrons/{id}/enrolment` (item 22).
pub(super) async fn enrol(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match enrolled(&state, &caller, &id, &headers, &body).await {
        Ok(response) | Err(response) => response,
    }
}

async fn enrolled(
    state: &AppState,
    caller: &Caller,
    id: &str,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<Response, Response> {
    let id = id.parse().map(PatronId).map_err(|_| not_found())?;
    let text = std::str::from_utf8(body).map_err(|_| bad_request())?;
    let asked: Enrolling = asked(body).map_err(|answer| *answer)?;
    let path = format!("{}/{}/enrolment", super::PATRONS, id.0);
    let asking = Asking::read(state, caller, headers, (&path, text)).map_err(|answer| *answer)?;
    if let Some(made) = asking.earlier().await? {
        return renewed(state, caller.staff, &made).await;
    }
    let lists = Lists::read(state).await.map_err(|()| unavailable())?;
    let policy = crate::policy_in_force::read(state).await;
    let policy = policy.map_err(|_| unavailable())?;
    for left in (0..TRIES).rev() {
        let stored = seen(state, caller.staff, id).await?;
        let command = match asked.until {
            None => PatronCommand::Enrolment(EnrolmentCommand::Renew {
                patron: id,
                today: crate::patrons::today(state),
                base: policy.enrolment_renewal_base().value,
            }),
            Some(day) => {
                let mut fields = stored.fields;
                fields.expires = Some(day);
                PatronCommand::Update(Box::new(PatronUpdate {
                    patron: id,
                    row_version: stored.row_version,
                    category_notices: false,
                    checked_on: None,
                    erase: Vec::new(),
                    sensitive: still_covered(stored.covered),
                    fields,
                }))
            }
        };
        match asking.write(WriteCommand::Patrons(command)).await {
            Ok((_, made)) => return renewed(state, caller.staff, &made).await,
            // Somebody saved the record since it was read, and only the day is changed here.
            Err(WriteFailed::Refused(PatronRefusal::Stale)) if left > 0 => {}
            Err(WriteFailed::Refused(why)) => return Err(refusal(why, &lists)),
            Err(WriteFailed::Answer(answer)) => return Err(*answer),
            Err(WriteFailed::Circulation(_)) => return Err(unavailable()),
        }
    }
    Err(unavailable())
}

/// How the enrolment was left, and what it cost.
async fn renewed(state: &AppState, actor: StaffId, made: &Made) -> Result<Response, Response> {
    let patron = seen(state, actor, made.patron()).await?;
    let (expires, fee) = match made {
        Made::Enrolment { expires, fee, .. } => (Some(*expires), *fee),
        Made::Patron(_) | Made::Hold { .. } => (patron.fields.expires, None),
    };
    let body = Written {
        patron: patron.id.0,
        card: patron.fields.cardnumber.clone(),
        expires: expires.map(|day| day.to_string()),
        fee: fee.map(|fee| fee.0),
    };
    Ok(finished(Json(body).into_response(), &patron))
}
