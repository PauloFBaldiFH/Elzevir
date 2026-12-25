// SPDX-License-Identifier: GPL-3.0-or-later
//! The capture station of a new family (docs/specs/catalog/capture-station.md): each
//! answer of the draft sources as it comes, and the drafts it found kept in memory until approved.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::draft_lines::{Completeness, DraftLines, LineRecord, LinesChanged, Part};
use elzevir_app::drafts::{
    DRAFTS_PER_PAGE, Draft, DraftField, DraftQuery, DraftQueryError, DraftSource, DraftSummary,
    MAX_DRAFT_PAGE, SourceOutcome, SourceResult, TypedQuery, approved,
};
use elzevir_app::duplicates::Sources;
use elzevir_app::in_library::{InLibrary, Tie, in_library};
use elzevir_app::server_test::TestStep;
use elzevir_app::source_health::{Misconfigured, PauseReason};
use elzevir_app::source_search::NoAnswer;
use elzevir_app::source_servers::ServerId;
use elzevir_app::staff::{Permission, StaffId, StaffIdentity};
use elzevir_web_templates::{
    DraftAnswer, DraftLine, DraftOutcome, I18n, JoinedLine, JoinedLines, JoinedRecord, LibraryNote,
    LibraryOffer,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::content_history::saved_text;
use crate::editing::family_page;
use crate::security::random_token;
use crate::source_stream::{Asker, told};
use crate::staff::current_session;
use crate::{AppState, render};

/// How long a found draft can still be approved (item 14).
const KEPT_FOR: Duration = Duration::from_hours(2);
/// Most drafts kept at once; the oldest goes first (item 14).
const MOST_KEPT: usize = 4000;
/// Most searches whose lines are kept at once; the oldest goes first.
const MOST_SEARCHES: usize = 200;

/// The servers each operator's search asks (docs/specs/catalog/copy-cataloging.md, item 4a).
pub(crate) type DraftSourcesOf = Arc<dyn Fn(StaffId) -> Arc<dyn DraftSource> + Send + Sync>;

/// The institution's draft sources and the drafts they found lately.
pub(crate) struct Drafts {
    source: DraftSourcesOf,
    kept: Mutex<VecDeque<Kept>>,
    searches: Mutex<VecDeque<KeptSearch>>,
}

/// The lines of one search, which its next pages join (docs/specs/catalog/
/// copy-cataloging.md, items 23 to 24b).
struct KeptSearch {
    key: String,
    at: Instant,
    lines: DraftLines,
}

struct Kept {
    key: String,
    at: Instant,
    draft: Draft,
}

impl Drafts {
    pub(crate) fn new(source: DraftSourcesOf) -> Self {
        Self {
            source,
            kept: Mutex::new(VecDeque::new()),
            searches: Mutex::default(),
        }
    }

    /// The search kept under `key`, or a new one when there is none (any more).
    pub(crate) fn search(&self, key: &str) -> Option<String> {
        let now = Instant::now();
        // A poisoned list still holds whole entries: each push and pop is one step.
        let mut searches = self.searches.lock().unwrap_or_else(PoisonError::into_inner);
        searches.retain(|search| now.duration_since(search.at) <= KEPT_FOR);
        if searches.iter().any(|search| search.key == key) {
            return Some(key.to_owned());
        }
        if searches.len() >= MOST_SEARCHES {
            searches.pop_front();
        }
        let key = random_token().ok()?;
        searches.push_back(KeptSearch {
            key: key.clone(),
            at: now,
            lines: DraftLines::default(),
        });
        Some(key)
    }

    /// Joins the drafts of one answer to the lines of the search `key`: what changed.
    fn join(&self, key: &str, answer: &Answered, found: Vec<Draft>) -> LinesChanged {
        let server = (answer.server, answer.name.as_str());
        let records = found
            .into_iter()
            .filter_map(|draft| {
                let approval = self.keep(draft.clone())?;
                LineRecord::of(server, answer.page, approval, &draft)
            })
            .collect();
        let instead_of = answer.again.then_some((answer.server, answer.page));
        let mut searches = self.searches.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = searches
            .iter_mut()
            .find(|search| search.key == key)
            .map(|search| search.lines.join(records, instead_of));
        changed.unwrap_or_default()
    }

    /// The servers `staff` asks, without adding results to the approval queue.
    pub(crate) fn of(&self, staff: StaffId) -> Arc<dyn DraftSource> {
        (self.source)(staff)
    }

    /// Keeps `draft` under a new random key; `None` when no key can be drawn.
    fn keep(&self, draft: Draft) -> Option<String> {
        let key = random_token().ok()?;
        let now = Instant::now();
        // A poisoned list still holds whole entries: each push and pop is one step.
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        while kept
            .front()
            .is_some_and(|oldest| now.duration_since(oldest.at) > KEPT_FOR)
            || kept.len() >= MOST_KEPT
        {
            kept.pop_front();
        }
        kept.push_back(Kept {
            key: key.clone(),
            at: now,
            draft,
        });
        Some(key)
    }

    /// The draft kept under `key`, while it has not expired.
    pub(crate) fn kept(&self, key: &str) -> Option<Draft> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.iter()
            .find(|entry| entry.key == key && entry.at.elapsed() <= KEPT_FOR)
            .map(|entry| entry.draft.clone())
    }
}

/// Whose answer joins the lines of a search.
pub(crate) struct Answered {
    pub(crate) server: ServerId,
    pub(crate) name: String,
    pub(crate) page: u32,
    /// Whether it takes the place of the one this page had.
    pub(crate) again: bool,
}

/// The query string of one source's answer (item 7).
#[derive(Deserialize)]
pub(crate) struct StationParams {
    #[serde(default)]
    isbn: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    any: String,
    #[serde(default)]
    issn: String,
    #[serde(default)]
    year: String,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    lc_call_number: String,
    #[serde(default)]
    dewey: String,
    #[serde(default)]
    control_number: String,
    #[serde(default)]
    standard_identifier: String,
    page: Option<u32>,
    /// The search whose lines the answer joins.
    #[serde(default)]
    search: String,
    /// Asks the server itself, even when its answer is kept (copy-cataloging.md, item 16).
    again: Option<String>,
}

impl StationParams {
    /// The search, or why it cannot be made.
    fn query(&self, t: &I18n) -> Result<DraftQuery, String> {
        DraftQuery::new(&TypedQuery {
            isbn: &self.isbn,
            issn: &self.issn,
            title: &self.title,
            author: &self.author,
            any: &self.any,
            year: &self.year,
            subject: &self.subject,
            lc_call_number: &self.lc_call_number,
            dewey: &self.dewey,
            control_number: &self.control_number,
            standard_identifier: &self.standard_identifier,
        })
        .map_err(|error| {
            t.get(match error {
                DraftQueryError::Empty => "draft-query-empty",
                DraftQueryError::TooLong => "draft-query-long",
            })
        })
    }
}

/// Who catalogs, in the session of `headers`.
pub(crate) fn cataloguer(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<StaffIdentity, StatusCode> {
    match current_session(state, headers) {
        None => Err(StatusCode::UNAUTHORIZED),
        Some(session) if !session.identity.can(Permission::Cataloguing) => {
            Err(StatusCode::FORBIDDEN)
        }
        Some(session) => Ok(session.identity),
    }
}

/// `GET /equipe/acervo/fontes/{id}`: what one server answers (items 5 and 7).
pub(crate) async fn answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(server): Path<i64>,
    Query(params): Query<StationParams>,
) -> Response {
    let Some(drafts) = state.drafts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let staff = match cataloguer(&state, &headers) {
        Ok(operator) => operator.id,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let query = match params.query(t) {
        Ok(query) => query,
        Err(why) => return (StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
    };
    let page = params.page.unwrap_or(1).clamp(1, MAX_DRAFT_PAGE);
    let server = ServerId(server);
    let again = params.again.is_some();
    match result(&drafts, staff, (server, again), query, page).await {
        Ok(Some(result)) => {
            let from = Answered {
                server,
                name: result.source,
                page,
                again,
            };
            let search = drafts.search(&params.search);
            let own = state.clone();
            // The lines ask the library what it has.
            let answered = tokio::task::spawn_blocking(move || {
                in_lines(&own, &drafts, search.as_deref(), &from, result.outcome)
            })
            .await;
            match answered {
                Ok((outcome, joined)) => render(&DraftAnswer { t, outcome, joined }),
                Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
            }
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(()) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// `GET /equipe/acervo/fontes`: the first page of every server the operator asks, each
/// answer told as it comes (docs/specs/catalog/copy-cataloging.md, items 13 to 15b).
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<StationParams>,
) -> Response {
    let Some(drafts) = state.drafts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let operator = match cataloguer(&state, &headers) {
        Ok(operator) => operator,
        Err(status) => return status.into_response(),
    };
    let query = match params.query(&state.inner.i18n) {
        Ok(query) => query,
        Err(why) => return (StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
    };
    let source = drafts.of(operator.id);
    let own = state.clone();
    let names: HashMap<ServerId, String> = source
        .sources()
        .into_iter()
        .map(|server| (server.id, server.name))
        .collect();
    let search = drafts.search("");
    told(
        Asker {
            state,
            headers,
            operator,
        },
        move |stop, hear| source.search_each(&query, 1, stop, hear),
        move |_, server, outcome| {
            let from = Answered {
                server,
                name: names.get(&server).cloned().unwrap_or_default(),
                page: 1,
                again: false,
            };
            in_lines(&own, &drafts, search.as_deref(), &from, outcome)
        },
    )
}

/// What `server`, one of those `staff` asks, answers to `query`, its drafts kept for
/// approval; `None` when it is not one of them. With `again` it is asked even when its
/// answer is kept.
pub(crate) async fn ask(
    state: &AppState,
    drafts: &Drafts,
    staff: StaffId,
    asked: (ServerId, bool),
    query: DraftQuery,
    page: u32,
) -> Result<Option<DraftOutcome>, ()> {
    let words = (&state.inner.i18n, &state.inner.config.time_zone);
    let result = result(drafts, staff, asked, query, page).await?;
    Ok(result.map(|result| shown(drafts, words, result.outcome, page)))
}

/// What the server itself, or its kept answer, says.
async fn result(
    drafts: &Drafts,
    staff: StaffId,
    (server, again): (ServerId, bool),
    query: DraftQuery,
    page: u32,
) -> Result<Option<SourceResult>, ()> {
    let source = drafts.of(staff);
    tokio::task::spawn_blocking(move || {
        if again {
            source.search_again(server, &query, page)
        } else {
            source.search_one(server, &query, page)
        }
    })
    .await
    .map_err(drop)
}

/// The station's view of an answer whose drafts join the lines of the search `key`, and
/// what changed in the lines. Without a search they stay with the answer.
pub(crate) fn in_lines(
    state: &AppState,
    drafts: &Drafts,
    key: Option<&str>,
    from: &Answered,
    mut outcome: SourceOutcome,
) -> (DraftOutcome, Option<JoinedLines>) {
    let words = (&state.inner.i18n, &state.inner.config.time_zone);
    let joined = match (&mut outcome, key) {
        (SourceOutcome::Found { drafts: found, .. }, Some(key)) => {
            let changed = drafts.join(key, from, std::mem::take(found));
            Some(joined_lines(words.0, key, changed, |record| {
                library_notes(state, drafts, record)
            }))
        }
        _ => None,
    };
    (shown(drafts, words, outcome, from.page), joined)
}

/// The changed lines, in the operator's words, with what `library` says of the record that
/// represents each one.
fn joined_lines(
    t: &I18n,
    search: &str,
    changed: LinesChanged,
    library: impl Fn(&LineRecord) -> Vec<LibraryNote>,
) -> JoinedLines {
    let id = |number: usize| format!("{search}-{number}");
    let lines = changed.lines.iter().filter_map(|line| {
        let count = |many: usize| u64::try_from(many).unwrap_or(u64::MAX);
        let numbers = [
            ("records", count(line.others().len().saturating_add(1))),
            ("sources", count(line.servers())),
        ];
        let best = line.best()?;
        Some(JoinedLine {
            id: id(line.number),
            points: best.completeness.points(),
            best: joined_record(t, best),
            library: library(best),
            others: line
                .others()
                .iter()
                .map(|record| joined_record(t, record))
                .collect(),
            sources: t.get_numbers("draft-line-sources", &numbers),
        })
    });
    JoinedLines {
        search: search.to_owned(),
        lines: lines.collect(),
        gone: changed.gone.into_iter().map(id).collect(),
    }
}

/// What the library has of `record` (items 26 to 28). A look-up that fails says nothing:
/// it is a suggestion, and never stands in the way.
fn library_notes(state: &AppState, drafts: &Drafts, record: &LineRecord) -> Vec<LibraryNote> {
    let sources = Sources {
        listing: &*state.inner.staff_ports.listing,
        index: &*state.inner.opac.index,
        catalog: &*state.inner.opac.catalog,
        lone: state.lone_works.as_deref(),
    };
    drafts
        .kept(&record.key)
        .and_then(|draft| approved(&draft).ok())
        .and_then(|record| in_library(sources, &record).ok())
        .unwrap_or_default()
        .into_iter()
        .map(library_note)
        .collect()
}

fn library_note(found: InLibrary) -> LibraryNote {
    let work = found.work.id.0;
    // A Work with no Instance has nothing to be compared or to stand beside.
    let instance = found.instance.map(|instance| instance.0);
    let comparison = instance.and_then(|instance| {
        let beside = format!("/equipe/acervo/instancia/{instance}/comparar");
        match found.tie {
            Tie::SameInstance => Some(beside),
            // Another Instance of the same Work: only the Work is one with it.
            Tie::SameWork | Tie::LanguageUnsaid | Tie::TitleOnly => {
                Some(format!("{beside}?so=obra"))
            }
            Tie::OtherLanguage => None,
        }
    });
    let (why_key, offer) = match found.tie {
        Tie::SameInstance => ("draft-tie-instance", None),
        Tie::SameWork => (
            "draft-tie-work",
            Some(LibraryOffer::Instance { work, likely: true }),
        ),
        Tie::LanguageUnsaid => (
            "draft-tie-language-unsaid",
            Some(LibraryOffer::Instance {
                work,
                likely: false,
            }),
        ),
        Tie::OtherLanguage => (
            "draft-tie-language",
            instance.map(|beside| LibraryOffer::Expression { beside }),
        ),
        Tie::TitleOnly => (
            "draft-tie-title",
            Some(LibraryOffer::Instance {
                work,
                likely: false,
            }),
        ),
    };
    LibraryNote {
        why_key,
        title: found.title,
        details: [found.work.agent, found.date]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        page: family_page(found.work.family),
        offer,
        comparison,
    }
}

fn joined_record(t: &I18n, record: &LineRecord) -> JoinedRecord {
    JoinedRecord {
        draft: draft_line(record.key.clone(), record.summary.clone()),
        source: record.server_name.clone(),
        completeness: completeness_words(t, &record.completeness),
    }
}

/// The sum and what it counts (item 24).
fn completeness_words(t: &I18n, said: &Completeness) -> String {
    let counted = [
        ("draft-has-contributors", said.contributors),
        ("draft-has-subjects", said.subjects),
    ];
    let parts: Vec<String> = counted
        .into_iter()
        .filter(|(_, many)| *many > 0)
        .map(|(key, many)| t.get_numbers(key, &[("count", u64::from(many))]))
        .chain(said.parts.iter().map(|part| {
            t.get(match part {
                Part::Edition => "draft-has-edition",
                Part::Language => "draft-has-language",
                Part::Extent => "draft-has-extent",
                Part::Classification => "draft-has-classification",
                Part::Rules => "draft-has-rules",
            })
        }))
        .collect();
    let numbers = [
        ("points", u64::from(said.points())),
        ("most", u64::from(Completeness::MOST)),
    ];
    let sum = t.get_numbers("draft-completeness", &numbers);
    if parts.is_empty() {
        sum
    } else {
        format!("{sum}: {}", parts.join(", "))
    }
}

/// A draft in the list, approved by `key`.
fn draft_line(key: String, summary: DraftSummary) -> DraftLine {
    let details = [summary.author, summary.edition, summary.publication]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" | ");
    DraftLine {
        key,
        title: summary.title,
        details,
        isbns: summary.isbns.join(", "),
        authority: None,
    }
}

/// Why a server did not answer, in the operator's words (docs/specs/catalog/
/// copy-cataloging.md, item 14).
pub(crate) fn silence(t: &I18n, why: NoAnswer) -> String {
    match why {
        NoAnswer::NoAddress => t.get("draft-no-address"),
        NoAnswer::NotListening => t.get("draft-not-listening"),
        NoAnswer::Insecure => t.get("draft-insecure"),
        NoAnswer::NotPublic => t.get("draft-not-public"),
        NoAnswer::Broken => t.get("draft-broken"),
        NoAnswer::TimedOut { step, limit } => {
            let key = match step {
                TestStep::Name => "draft-slow-name",
                TestStep::Connection | TestStep::Security => "draft-slow-connection",
                TestStep::Greeting | TestStep::Search | TestStep::Record => "draft-slow-answer",
            };
            t.get_numbers(key, &[("limit", NoAnswer::seconds(limit))])
        }
        NoAnswer::Paused { why, left } => {
            let why = t.get(match why {
                PauseReason::Failures => "draft-paused-failures",
                PauseReason::Blocked => "draft-paused-blocked",
                PauseReason::AskedForLess => "draft-paused-less",
            });
            let minutes = NoAnswer::minutes(left);
            let again = if minutes < 120 {
                t.get_numbers("draft-again-minutes", &[("minutes", minutes)])
            } else {
                t.get_numbers("draft-again-hours", &[("hours", minutes / 60)])
            };
            format!("{why} {again}")
        }
        NoAnswer::Misconfigured(what) => t.get(match what {
            Misconfigured::NoAddress => "draft-wrong-address",
            Misconfigured::NotListening => "draft-wrong-port",
            Misconfigured::Insecure => "draft-wrong-certificate",
        }),
    }
}

/// The words that say which fields the server does not search by, so that their words were
/// looked for in any field (copy-cataloging.md, item 16e).
pub(crate) fn loosened_words(t: &I18n, fields: &[DraftField]) -> Option<String> {
    let names: Vec<_> = fields.iter().map(|field| field_name(t, *field)).collect();
    (!names.is_empty()).then(|| t.get_with("draft-loosened", "fields", &names.join(", ")))
}

/// The name of a search field.
pub(crate) fn field_name(t: &I18n, field: DraftField) -> String {
    t.get(&format!("sources-index-{}", field.name().replace('_', "-")))
}

/// The words that say when a kept answer came.
pub(crate) fn kept_since(t: &I18n, zone: &TimeZone, kept: Option<Timestamp>) -> Option<String> {
    kept.map(|at| t.get_with("draft-kept", "when", &saved_text(t, zone, at)))
}

/// The station's view of an answer, keeping each draft for "Approve".
fn shown(
    drafts: &Drafts,
    (t, zone): (&I18n, &TimeZone),
    outcome: SourceOutcome,
    page: u32,
) -> DraftOutcome {
    match outcome {
        SourceOutcome::Found {
            total,
            drafts: found,
            skipped,
            missing,
            kept,
            loosened,
        } => {
            let kept = kept_since(t, zone, kept);
            let loosened = loosened_words(t, &loosened);
            if total == 0 && found.is_empty() && skipped == 0 {
                return DraftOutcome::Nothing { kept, loosened };
            }
            let lines = found
                .into_iter()
                .filter_map(|draft| {
                    let summary = draft.summary.clone();
                    Some(draft_line(drafts.keep(draft)?, summary))
                })
                .collect();
            let shown_so_far = u64::from(page).saturating_mul(u64::from(DRAFTS_PER_PAGE));
            DraftOutcome::Found {
                total: t.get_numbers("draft-found", &[("total", total)]),
                drafts: lines,
                skipped,
                missing,
                kept,
                loosened,
                next_page: (shown_so_far < total && page < MAX_DRAFT_PAGE).then_some(page + 1),
            }
        }
        SourceOutcome::NoResponse(why) => DraftOutcome::NoResponse(silence(t, why)),
        SourceOutcome::Refused(message) => DraftOutcome::Refused(message),
    }
}
