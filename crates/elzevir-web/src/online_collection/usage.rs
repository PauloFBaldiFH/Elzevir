// SPDX-License-Identifier: GPL-3.0-or-later
//! The usage of a platform: its page, the page of the report it comes from, and the page of
//! a title (docs/specs/acquisitions/electronic-resources.md, section 9).

use std::collections::{BTreeMap, BTreeSet};

use axum::Form;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::online_collection::platforms::{Platform, PlatformId};
use elzevir_app::online_collection::usage::{
    LoadState, USAGE_SLICE, UsageCommand, UsageCommandRefusal, UsageDone, UsageEnd, UsageHead,
    UsageLoad, UsageLoadId, UsagePage, UsageQuery, UsageYear, UsedTitleId, UsedTitleSheet,
    keyed_usage, read_usage_file,
};
use elzevir_app::online_collection::{
    OnlineCollection, OnlineCommand, OnlineError, OnlineOutput, OnlineRefusal,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::counter::{Metric, UsageRefusal};
use elzevir_web_templates::{
    I18n, Notice, OnlineFile, OnlineFilePage, OnlineInput, OnlineListPage, OnlineOption, OnlineRow,
    OnlineSaid, OnlineUsageTable, OnlineUsedTitlePage,
};
use jiff::civil::Date;

use super::forms::Typed;
use super::titles::{WAITS, changes, ok, refused, sent};
use super::usage_words::{
    missing_months, numbers, problem, report_name, said_months, said_of_usage, unread_report,
};
use super::{Asked, PLATFORMS, Port, SEES, counted, failed, found, go, notice, now, opened, with};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Who may send a report (item 51).
const NEEDED: [Permission; 1] = [Permission::OnlinePackages];

/// The usage of the platform.
pub(super) fn address(platform: PlatformId) -> String {
    format!("{PLATFORMS}/{}/uso", platform.0)
}

fn file_address(platform: PlatformId) -> String {
    format!("{PLATFORMS}/{}/uso/arquivo", platform.0)
}

fn title_address(title: UsedTitleId) -> String {
    format!("/equipe/acervo-online/uso/{}", title.0)
}

fn to_usage(t: &I18n, platform: PlatformId) -> OnlineSaid {
    OnlineSaid {
        href: Some(address(platform)),
        text: t.get("online-usage"),
    }
}

/// The value of a year of a report in the filter: `TR_J1-2025`.
fn year_value(year: &UsageYear) -> String {
    format!("{}-{}", year.report, year.year)
}

/// The year of a report and the kind of use that `asked` names, or the first there are.
fn chosen<'a>(years: &'a [UsageYear], asked: &Asked) -> Option<(&'a UsageYear, Metric)> {
    let year = years
        .iter()
        .find(|year| year_value(year) == asked.relatorio)
        .or_else(|| years.first())?;
    let metric = Metric::named(&asked.uso)
        .filter(|metric| year.metrics.contains(metric))
        .or_else(|| year.metrics.first().copied())
        .unwrap_or(Metric::UniqueItemRequests);
    Some((year, metric))
}

/// `GET /equipe/acervo-online/plataformas/{platform}/uso`.
pub(super) async fn all(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(platform): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = PlatformId(platform);
    let (words, offset) = (asked.words(), asked.offset());
    let wanted = asked.clone();
    let read = with(&port, move |port| {
        let Some(platform) = port.platform(id)? else {
            return Ok(None);
        };
        let years = port.usage_years(id)?;
        let page = match chosen(&years, &wanted) {
            None => UsagePage::default(),
            Some((year, metric)) => {
                let query = UsageQuery {
                    report: year.report.clone(),
                    year: year.year,
                    metric,
                    words,
                    offset,
                };
                port.usage(id, &query)?
            }
        };
        Ok(Some((platform, years, page, port.last_usage_load(id)?)))
    });
    let (platform, years, page, last) = match found(read.await) {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let url = address(id);
    let notice = notice(&state, &headers, &session, &url);
    let sends = changes(&session);
    render(&list(
        t,
        (&platform, &years, &page),
        (&asked, last),
        (notice, sends),
    ))
}

fn list<'a>(
    t: &'a I18n,
    (platform, years, page): (&Platform, &[UsageYear], &UsagePage),
    (asked, last): (&Asked, Option<UsageLoad>),
    (notice, sends): (Option<Notice>, bool),
) -> OnlineListPage<'a> {
    let url = address(platform.id);
    let total = usize::try_from(page.total).unwrap_or(usize::MAX);
    let (previous, next) = asked.around(&url, total);
    let chosen = chosen(years, asked);
    let mut typed = Typed::default();
    let mut filters = Vec::new();
    let mut hint = t.get("online-usage-hint");
    if let Some((year, metric)) = chosen {
        typed.put("relatorio", year_value(year));
        typed.put("uso", metric.name());
        let options = years.iter().map(|year| OnlineOption {
            value: year_value(year),
            label: t.get_texts(
                "online-usage-year",
                &[
                    ("report", &report_name(t, &year.report)),
                    ("year", &year.year.to_string()),
                ],
            ),
        });
        let options = OnlineInput::Choice(options.collect());
        filters.push(typed.field(t, "relatorio", "online-usage-report", options));
        let kinds = year.metrics.iter().map(|metric| OnlineOption {
            value: metric.name().to_owned(),
            label: t.get(&format!("online-metric-{}", metric.name())),
        });
        let kinds = OnlineInput::Choice(kinds.collect());
        filters.push(typed.field(t, "uso", "online-usage-kind", kinds));
        if let Some(missing) = missing_months(t, year) {
            hint = format!("{hint} {missing}");
        }
    }
    OnlineListPage {
        t,
        notice,
        back: OnlineSaid {
            href: Some(format!("{PLATFORMS}/{}", platform.id.0)),
            text: platform.details.name.clone(),
        },
        warning: last
            .filter(|load| sends && load.state != LoadState::Used)
            .map(|load| OnlineSaid {
                href: Some(file_address(platform.id)),
                text: t.get_with(
                    if load.state == LoadState::Reading {
                        "online-file-reading"
                    } else {
                        "online-file-waits"
                    },
                    "file",
                    &load.head.file,
                ),
            }),
        title: t.get_with("online-usage-of", "name", &platform.details.name),
        hint,
        asked: asked.words(),
        filters,
        new: sends.then(|| OnlineSaid {
            href: Some(file_address(platform.id)),
            text: t.get("online-usage-send"),
        }),
        act: None,
        total: format!(
            "{} · {}",
            counted(t, "online-titles-total", total),
            t.get_numbers("online-usage-total", &[("count", page.uses)])
        ),
        order: t.get("online-usage-order"),
        columns: ["online-numbers", "online-usage-uses"]
            .map(|key| t.get(key))
            .to_vec(),
        rows: page
            .lines
            .iter()
            .map(|line| OnlineRow {
                href: title_address(line.id),
                name: line.title.title.clone(),
                cells: vec![numbers(&line.title), line.uses.to_string()],
            })
            .collect(),
        none: t.get(if chosen.is_none() {
            "online-usage-empty"
        } else {
            "online-titles-none"
        }),
        previous,
        next,
        url,
    }
}

/// Sends one command, waiting a little for the writer when its queue is full.
fn send(
    port: &dyn OnlineCollection,
    actor: StaffId,
    command: &UsageCommand,
) -> Result<UsageDone, OnlineError> {
    let (times, pause) = WAITS;
    for _ in 0..times {
        match port.change_online(actor, OnlineCommand::Usage(command.clone())) {
            Err(OnlineError::Busy) => std::thread::sleep(pause),
            Ok(OnlineOutput::Usage(done)) => return Ok(done),
            Ok(_) => return Err(OnlineError::Unavailable("another answer".to_owned())),
            Err(error) => return Err(error),
        }
    }
    Err(OnlineError::Busy)
}

/// Cleans, a slice at a time, what is not in use any more (item 49).
fn clean(
    port: &dyn OnlineCollection,
    actor: StaffId,
    platform: PlatformId,
) -> Result<(), OnlineError> {
    while !send(port, actor, &UsageCommand::Clean { platform })?.is_finished {}
    Ok(())
}

/// What went wrong with a report: it cannot be read, or a command was refused.
enum Failure {
    NoReport(UsageRefusal),
    Online(OnlineError),
}

impl From<OnlineError> for Failure {
    fn from(error: OnlineError) -> Self {
        Self::Online(error)
    }
}

/// Reads the report, a slice at a time (items 45 to 49).
fn load(
    port: &dyn OnlineCollection,
    actor: StaffId,
    platform: PlatformId,
    (file, bytes): (String, &[u8]),
    on: Date,
) -> Result<(), Failure> {
    let read = read_usage_file(bytes).map_err(Failure::NoReport)?;
    let head = UsageHead {
        platform,
        file,
        report: read.id,
        release: read.release,
        institution: read.institution,
        months: read.months,
        on,
    };
    let load = send(port, actor, &UsageCommand::Begin(head))?
        .load
        .ok_or_else(|| OnlineError::Unavailable("a report without a number".to_owned()))?;
    let usage = keyed_usage(read.usage);
    for slice in usage.chunks(USAGE_SLICE) {
        let command = UsageCommand::Read {
            load,
            usage: slice.to_vec(),
            end: None,
        };
        send(port, actor, &command)?;
    }
    // The end comes apart: a report with no use at all has one too.
    let end = UsageCommand::Read {
        load,
        usage: Vec::new(),
        end: Some(UsageEnd::of(read.problems, read.problem_count)),
    };
    send(port, actor, &end)?;
    clean(port, actor, platform)?;
    Ok(())
}

/// `POST /equipe/acervo-online/plataformas/{platform}/uso/arquivo`.
pub(super) async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(platform): Path<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    // Who may not send one is answered before a byte of it is kept in memory.
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(sent) = sent(&mut form).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = PlatformId(platform);
    let t = &state.inner.i18n;
    let said = if let Some(file) = sent.file.filter(|file| !file.is_empty()) {
        let actor = session.identity.id;
        let (today, _) = now(&state);
        let port = std::sync::Arc::clone(&port);
        let name = sent.name;
        let loaded =
            tokio::task::spawn_blocking(move || load(&*port, actor, id, (name, &file), today));
        match loaded.await {
            Ok(Ok(())) => {
                let said = ok(t.get("online-usage-read"));
                return go(&state, (&headers, &session), &file_address(id), said);
            }
            Ok(Err(Failure::NoReport(refusal))) => unread_report(t, &refusal),
            Ok(Err(Failure::Online(OnlineError::Refused(OnlineRefusal::Usage(refusal))))) => {
                if refusal == UsageCommandRefusal::UnknownPlatform {
                    return StatusCode::NOT_FOUND.into_response();
                }
                said_of_usage(t, &refusal)
            }
            Ok(Err(Failure::Online(error))) => return failed(&error, &NEEDED),
            Err(error) => {
                return failed(&OnlineError::Unavailable(error.to_string()), &NEEDED);
            }
        }
    } else {
        super::title_words::too_large(t)
    };
    file_page(&state, (&session, &port), id, Some(refused(said))).await
}

/// `GET /equipe/acervo-online/plataformas/{platform}/uso/arquivo`.
pub(super) async fn file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(platform): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = PlatformId(platform);
    let notice = notice(&state, &headers, &session, &file_address(id));
    file_page(&state, (&session, &port), id, notice).await
}

async fn file_page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    id: PlatformId,
    notice: Option<Notice>,
) -> Response {
    let read = with(port, move |port| {
        let Some(platform) = port.platform(id)? else {
            return Ok(None);
        };
        Ok(Some((platform, port.last_usage_load(id)?)))
    });
    let (platform, last) = match found(read.await) {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let is_refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = render(&OnlineFilePage {
        t,
        csrf: &session.csrf,
        url: file_address(id),
        back: to_usage(t, id),
        title: t.get_with("online-usage-file-of", "name", &platform.details.name),
        notice,
        sends: true,
        send: t.get("online-usage-send"),
        hint: t.get("online-usage-file-hint"),
        accepts: ".tsv,.csv,.txt,text/plain,text/csv,text/tab-separated-values",
        file: last.map(|load| shown(t, &load)),
    });
    if is_refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// What the page shows of the last report (item 47).
fn shown(t: &I18n, load: &UsageLoad) -> OnlineFile {
    let text = t.get_texts(
        &format!("online-usage-state-{}", load.state.name()),
        &[
            ("file", load.head.file.as_str()),
            ("day", &super::words::day(t, load.head.on)),
        ],
    );
    let mut said = vec![
        t.get_with(
            "online-usage-is",
            "report",
            &report_name(t, &load.head.report),
        ),
        t.get_with(
            "online-usage-months",
            "months",
            &said_months(t, &load.head.months),
        ),
    ];
    if !load.head.institution.is_empty() {
        said.push(t.get_with("online-usage-institution", "name", &load.head.institution));
    }
    if load.state != LoadState::Reading {
        said.push(t.get_numbers("online-file-total", &[("count", load.titles)]));
    }
    if !load.replaces.is_empty() {
        let months = said_months(t, &load.replaces);
        said.push(t.get_with("online-usage-replaces", "months", &months));
    }
    OnlineFile {
        id: load.id.0,
        text,
        said,
        groups: Vec::new(),
        problems: load.problems.iter().map(|one| problem(t, one)).collect(),
        problems_said: (load.problem_count > 0)
            .then(|| t.get_numbers("online-file-problems", &[("count", load.problem_count)])),
        use_label: (load.state == LoadState::Waiting).then(|| t.get("online-usage-use")),
        confirm: None,
        discards: matches!(load.state, LoadState::Waiting | LoadState::Reading),
    }
}

/// `POST /equipe/acervo-online/plataformas/{platform}/uso/arquivo/{load}`.
pub(super) async fn use_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((platform, load)): Path<(i64, i64)>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::sent(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &typed.text("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = PlatformId(platform);
    let load = UsageLoadId(load);
    let (key, command) = match typed.text("acao").as_str() {
        "usar" => ("online-usage-used", UsageCommand::Use { load }),
        "descartar" => ("online-usage-discarded", UsageCommand::Discard { load }),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let actor = session.identity.id;
    let done = with(&port, move |port| {
        let done = send(port, actor, &command)?;
        // What was replaced is out of use already: what this cannot clean, the next one does.
        drop(clean(port, actor, done.platform));
        Ok(())
    });
    let t = &state.inner.i18n;
    match done.await {
        Ok(()) => go(&state, (&headers, &session), &address(id), ok(t.get(key))),
        Err(OnlineError::Refused(OnlineRefusal::Usage(refusal))) => {
            let said = refused(said_of_usage(t, &refusal));
            file_page(&state, (&session, &port), id, Some(said)).await
        }
        Err(error) => failed(&error, &NEEDED),
    }
}

/// `GET /equipe/acervo-online/uso/{title}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(title): Path<i64>,
) -> Response {
    let (_, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = UsedTitleId(title);
    let sheet = match found(with(&port, move |port| port.used_title(id)).await) {
        Ok(sheet) => sheet,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let mut facts = Vec::new();
    for (key, value) in [
        ("online-usage-online-issn", &sheet.title.online_issn),
        ("online-usage-print-issn", &sheet.title.print_issn),
        ("online-usage-isbn", &sheet.title.isbn),
        ("online-usage-vendor-number", &sheet.title.vendor_id),
    ] {
        if !value.is_empty() {
            facts.push((t.get(key), value.clone()));
        }
    }
    render(&OnlineUsedTitlePage {
        t,
        back: to_usage(t, sheet.platform),
        title: sheet.title.title.clone(),
        facts,
        tables: tables(t, &sheet),
    })
}

/// The uses of each month, by number, of each kind of use.
type OfAYear = BTreeMap<Metric, BTreeMap<i8, u64>>;

/// A table for each year of each report, the last year first: a line for each kind of use,
/// a column for each month there is, and the sum.
fn tables(t: &I18n, sheet: &UsedTitleSheet) -> Vec<OnlineUsageTable> {
    let mut years: BTreeMap<(i16, &str), OfAYear> = BTreeMap::new();
    for one in &sheet.months {
        years
            .entry((-one.month.year, one.report.as_str()))
            .or_default()
            .entry(one.metric)
            .or_default()
            .insert(one.month.month, one.uses);
    }
    years
        .into_iter()
        .map(|((year, report), metrics)| {
            let months: BTreeSet<i8> = metrics.values().flat_map(BTreeMap::keys).copied().collect();
            OnlineUsageTable {
                title: t.get_texts(
                    "online-usage-year",
                    &[
                        ("report", &report_name(t, report)),
                        ("year", &(-year).to_string()),
                    ],
                ),
                months: months.iter().map(|month| format!("{month:02}")).collect(),
                rows: metrics
                    .into_iter()
                    .map(|(metric, uses)| {
                        let cells = months
                            .iter()
                            .map(|month| uses.get(month).copied().unwrap_or_default().to_string())
                            .collect();
                        let sum: u64 = uses.values().sum();
                        (
                            t.get(&format!("online-metric-{}", metric.name())),
                            cells,
                            sum.to_string(),
                        )
                    })
                    .collect(),
            }
        })
        .collect()
}
