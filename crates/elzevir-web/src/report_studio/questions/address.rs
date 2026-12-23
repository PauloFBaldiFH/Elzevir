// SPDX-License-Identifier: GPL-3.0-or-later
//! `GET /api/v1/reports/{id}`: the whole result of a report by address
//! (docs/specs/operations/reports.md, "Reports by address"; docs/specs/opac/api.md, item 18).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::password_recovery::key_hash;
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::address::{Addressed, ByAddress, KeyId, Validity};
use elzevir_app::reports::compiler::{CompileError, Filled, Given};
use elzevir_app::reports::definition::{self, Asked, Checked};
use elzevir_app::reports::file::FileFormat;
use elzevir_app::reports::kept::{Keep, KeepError, KeptPage, OpenError, Origin, Whole};
use elzevir_app::reports::run::{Heads, RunError, Totals};
use elzevir_app::reports::studio::{Cell, Operation, PreviewError, Run, RunRevision};
use elzevir_domain::acquisitions::amount::DecimalMark;
use jiff::Timestamp;
use serde::Serialize;

use super::{Offered, Typed, files, given, kept, lists_of, offered, values, word};
use crate::AppState;
use crate::api::error;

/// The longest time a browser or a proxy keeps the answer of a public report without asking
/// again, in seconds, so that taking the mark away is soon seen.
const MOST_CACHED: i64 = 300;

/// Why there is no answer, as the API says it.
enum Refused {
    NotFound,
    Unauthorized,
    Forbidden,
    /// The parameter that is missing, wrong, or of no question.
    Question(String),
    TooLarge,
    TooSlow,
    Busy,
    Unavailable,
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        #[derive(Serialize)]
        struct Wrong {
            error: &'static str,
            question: String,
        }
        match self {
            Self::NotFound => error(StatusCode::NOT_FOUND, "not_found"),
            Self::Unauthorized => crate::api::unauthorized(),
            Self::Forbidden => error(StatusCode::FORBIDDEN, "forbidden"),
            Self::Question(question) => {
                let error = "bad_request";
                (StatusCode::BAD_REQUEST, Json(Wrong { error, question })).into_response()
            }
            Self::TooLarge => error(StatusCode::UNPROCESSABLE_ENTITY, "too_large"),
            Self::TooSlow => error(StatusCode::UNPROCESSABLE_ENTITY, "too_slow"),
            Self::Busy => error(StatusCode::TOO_MANY_REQUESTS, "busy"),
            Self::Unavailable => error(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
        }
    }
}

impl From<OpenError> for Refused {
    fn from(error: OpenError) -> Self {
        match error {
            OpenError::Unavailable(_) => Self::Unavailable,
            _ => Self::Forbidden,
        }
    }
}

impl From<RunError> for Refused {
    fn from(error: RunError) -> Self {
        match error {
            RunError::Refused(CompileError::Answers { .. } | CompileError::WrongAnswer(_))
            | RunError::Unavailable(_) => Self::Unavailable,
            RunError::NotAllowed | RunError::Refused(_) => Self::Forbidden,
            RunError::TooSlow { .. } => Self::TooSlow,
            RunError::TooWide { .. } => Self::TooLarge,
        }
    }
}

/// Runs a read away from the threads that answer.
async fn away<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, Refused> + Send + 'static,
) -> Result<T, Refused> {
    (tokio::task::spawn_blocking(read).await).unwrap_or(Err(Refused::Unavailable))
}

/// `GET /api/v1/reports/{id}`.
pub(crate) async fn report(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(asked): Query<Typed>,
) -> Response {
    let key = headers.contains_key(header::AUTHORIZATION);
    match answer(&state, &headers, &id, asked).await {
        Ok(answer) => answer.into_response(),
        // A program that did send its key is not told to send one.
        Err(refused) => {
            let mut response = refused.into_response();
            if key {
                private(&mut response);
            }
            response
        }
    }
}

fn private(response: &mut Response) {
    let no_store = HeaderValue::from_static("no-store");
    (response.headers_mut()).insert(header::CACHE_CONTROL, no_store);
}

/// The JSON of a result.
struct Answer {
    body: Vec<u8>,
    ran_at: Timestamp,
    /// How long it still answers, when it is for anybody.
    public: Option<Validity>,
}

impl IntoResponse for Answer {
    fn into_response(self) -> Response {
        let mut response = self.body.into_response();
        let headers = response.headers_mut();
        let json = HeaderValue::from_static("application/json; charset=utf-8");
        headers.insert(header::CONTENT_TYPE, json);
        let ran_at = jiff::fmt::rfc2822::DateTimePrinter::new()
            .timestamp_to_rfc9110_string(&self.ran_at)
            .ok()
            .and_then(|day| HeaderValue::from_str(&day).ok());
        if let Some(ran_at) = ran_at {
            headers.insert(header::LAST_MODIFIED, ran_at);
        }
        let Some(validity) = self.public else {
            private(&mut response);
            return response;
        };
        let age = Timestamp::now().as_second() - self.ran_at.as_second();
        let left = (validity.minutes() * 60 - age).clamp(0, MOST_CACHED);
        if let Ok(cached) = HeaderValue::from_str(&format!("public, max-age={left}")) {
            headers.insert(header::CACHE_CONTROL, cached);
        }
        // Whatever page may read it: anybody can.
        let any = HeaderValue::from_static("*");
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, any);
        response
    }
}

async fn answer(
    state: &AppState,
    headers: &HeaderMap,
    id: &str,
    typed: Typed,
) -> Result<Answer, Refused> {
    let caller = Caller::of(state, headers, id).await?;
    let Caller {
        reader,
        key,
        addressed,
        ..
    } = &caller;
    let public = key.is_none().then_some(addressed.validity);
    let asking = Asking::read(state, &caller, typed).await?;
    let t = &state.inner.i18n;
    let today = crate::patrons::today(state);
    let since = addressed.validity.since(Timestamp::now());
    let (from, by, hash) = (Arc::clone(reader), addressed.clone(), asking.hash.clone());
    let kept = away(move || Ok(from.kept_answer(&by, &hash, since, today)?)).await?;
    if let Some(KeptPage {
        result,
        content: Some(content),
        ..
    }) = kept
    {
        // A page of a site asks every minute: only what is of a patron is noted each time.
        if !content.personal.is_empty() {
            let personal = content.personal.clone();
            caller.note(Operation::Kept, personal).await?;
        }
        let whole = (content.heads, content.lines, content.totals);
        return Ok(Answer {
            body: json(t, &asking.report, &content.name, whole)?,
            ran_at: result.ran_at.parse().map_err(|_| Refused::Unavailable)?,
            public,
        });
    }
    let whole = caller.run(state, &asking, public.is_some()).await?;
    caller
        .note(Operation::Address, whole.personal.clone())
        .await?;
    let title = &addressed.draft.name;
    Ok(Answer {
        body: json(
            t,
            &asking.report,
            title,
            (whole.heads, whole.lines, whole.totals),
        )?,
        ran_at: Timestamp::now(),
        public,
    })
}

fn json(
    t: &elzevir_web_templates::I18n,
    report: &Checked,
    title: &str,
    whole: (Heads, Vec<Vec<Option<Cell>>>, Option<Totals>),
) -> Result<Vec<u8>, Refused> {
    files::in_memory(t, report, title, FileFormat::Json, whole).map_err(|_| Refused::TooLarge)
}

/// Who asks, and the report that answers them.
struct Caller {
    reader: Arc<dyn ReportReader>,
    key: Option<KeyId>,
    addressed: Addressed,
}

impl Caller {
    async fn of(state: &AppState, headers: &HeaderMap, id: &str) -> Result<Self, Refused> {
        let reader = state.reports.clone().ok_or(Refused::NotFound)?;
        let hash = match headers.get(header::AUTHORIZATION) {
            Some(_) => {
                let key = crate::api::bearer_text(headers).ok_or(Refused::Unauthorized)?;
                Some(key_hash(key))
            }
            None => None,
        };
        let id = id.parse::<i64>().ok();
        let today = crate::patrons::today(state);
        away(move || {
            let unavailable = |_| Refused::Unavailable;
            let caller = match hash {
                Some(hash) => {
                    let key = reader.key_of(&hash, today).map_err(unavailable)?;
                    Some(key.ok_or(Refused::Unauthorized)?)
                }
                None => None,
            };
            let account = caller.map(|(_, account)| account);
            let addressed = match id {
                Some(id) => reader.addressed(id, account).map_err(unavailable)?,
                None => None,
            };
            let key = caller.map(|(key, _)| key);
            // Without a key, nothing is said of what there is.
            let missing = || match key {
                Some(_) => Refused::NotFound,
                None => Refused::Unauthorized,
            };
            let addressed = addressed.ok_or_else(missing)?;
            Ok(Self {
                reader,
                key,
                addressed,
            })
        })
        .await
    }

    /// Runs the whole report and keeps what it gives for the next who ask the same.
    async fn run(&self, state: &AppState, asking: &Asking, public: bool) -> Result<Whole, Refused> {
        let public = if public {
            let slot = Arc::clone(&state.inner.public_report_slot);
            Some(slot.try_acquire_owned().map_err(|_| Refused::Busy)?)
        } else {
            None
        };
        let slot = Arc::clone(&state.inner.report_slots);
        let slot = slot.try_acquire_owned().map_err(|_| Refused::Busy)?;
        let today = crate::patrons::today(state);
        let funds = state.inner.config.fund_values;
        let Addressed {
            operator, draft, ..
        } = &self.addressed;
        let operator = *operator;
        let keep = Keep {
            report_id: draft.id,
            revision: draft.revision,
            name: draft.name.clone(),
            body: draft.body.clone(),
            ran_on: today,
            answered: kept::answered(
                &state.inner.i18n,
                &asking.report,
                &asking.offered,
                &asking.typed,
            ),
            whole: Whole::default(),
            origin: Origin::Address(ByAddress {
                asked: asking.hash.clone(),
                key: self.key,
            }),
        };
        let reader = Arc::clone(&self.reader);
        let (report, answers) = (Arc::clone(&asking.report), asking.answers.clone());
        away(move || {
            let _slots = (slot, public);
            let filled = Filled {
                report: &report,
                answers: &answers,
                today,
                funds,
            };
            let whole = reader
                .read_whole(operator, filled)
                .map_err(|error| match error {
                    KeepError::Run(error) => error.into(),
                    KeepError::Lines | KeepError::Bytes | KeepError::Patrons => Refused::TooLarge,
                })?;
            let keep = Keep {
                whole: whole.clone(),
                ..keep
            };
            match reader.keep_result(operator, keep) {
                Ok(_) => Ok(whole),
                // A patron in it left while it ran: the next run is without them.
                Err(PreviewError::Refused | PreviewError::Told(_)) => Err(Refused::Busy),
                Err(PreviewError::Unavailable) => Err(Refused::Unavailable),
            }
        })
        .await
    }

    /// Notes the answer in the History before it leaves.
    async fn note(&self, operation: Operation, patron_fields: Vec<String>) -> Result<(), Refused> {
        let run = Run {
            sql: false,
            unsaved: false,
            operation,
            download: None,
            saved: Some(RunRevision {
                report_id: self.addressed.draft.id,
                revision: self.addressed.draft.revision,
            }),
            patron_fields,
        };
        let (reader, operator) = (Arc::clone(&self.reader), self.addressed.operator);
        away(move || (reader.record_run(operator, run)).map_err(|_| Refused::Unavailable)).await
    }
}

/// What is asked of the report.
struct Asking {
    report: Arc<Checked>,
    offered: Vec<Offered>,
    answers: Vec<Vec<Given>>,
    typed: Typed,
    /// The SHA-256 of the answers, by which a kept result is found.
    hash: String,
}

impl Asking {
    async fn read(state: &AppState, caller: &Caller, typed: Typed) -> Result<Self, Refused> {
        let (reader, addressed) = (Arc::clone(&caller.reader), caller.addressed.clone());
        let state = state.clone();
        away(move || {
            let t = &state.inner.i18n;
            let body = &addressed.draft.body;
            let report = definition::open_in(body, &|named| Some(t.get(word(named))))
                .map_err(|_| Refused::NotFound)?;
            let permissions = addressed.permissions;
            let open_to = move |asked: &Asked| asked.field.exposure.open_to(&permissions);
            let lists =
                lists_of(reader.as_ref(), &report, &open_to).map_err(|_| Refused::Unavailable)?;
            let offered = offered(t, &report, lists, &open_to);
            Self::checked(report, offered, typed)
        })
        .await
    }

    fn checked(report: Checked, offered: Vec<Offered>, typed: Typed) -> Result<Self, Refused> {
        let names: Vec<_> = (report.questions())
            .map(|(question, _)| super::field_of(question))
            .collect();
        // A word written wrong would otherwise pass for a report without that question.
        if let Some((unknown, _)) = typed.iter().find(|(name, _)| !names.contains(name)) {
            return Err(Refused::Question(unknown.clone()));
        }
        // The same numbers and days for every language of the interface.
        let answers = given(&report, &offered, &typed, DecimalMark::Point).map_err(|mistakes| {
            let wrong = names
                .iter()
                .zip(mistakes)
                .find(|(_, wrong)| wrong.is_some());
            Refused::Question(wrong.map_or_else(String::new, |(name, _)| name.clone()))
        })?;
        let asked: Vec<Vec<&str>> = (names.iter())
            .map(|name| values(&typed, name).map(str::trim).collect())
            .collect();
        let hash = key_hash(&serde_json::json!(asked).to_string());
        Ok(Self {
            report: Arc::new(report),
            offered,
            answers,
            typed,
            hash,
        })
    }
}
