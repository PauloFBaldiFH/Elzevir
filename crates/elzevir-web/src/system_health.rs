// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/saude`: how each part of the system is, what is wrong and what to do
//! (docs/specs/operations/system-health.md, items 1 to 13).

use axum::Router;
use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::clock_hold::{ClockHold, LoansInDoubt};
use elzevir_app::staff::Permission;
use elzevir_app::system_health::{
    ChannelNotices, ChannelSetUp, ChannelTrouble, DiskSpace, FiledNameOf, IndexCount, IndexMatch,
    IndexName, NOTICE_DAYS, REFUSAL_DAYS, Remade, SearchTrouble, ServerHealth, WriteQueue,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::clock::ClockDoubt;
use elzevir_domain::notice::Transport;
use elzevir_web_templates::{ClockLoan, HealthClock, HealthPart, I18n, StaffHealth, url_encode};
use jiff::Zoned;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::tasks::{self, TasksHealth, moment, now};
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/admin/saude";

/// The page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(page))
        .route("/equipe/admin/saude/data", post(confirm))
}

/// Whether the operator sees the page.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.server.health.is_some() && session.identity.can(Permission::Tasks)
}

/// `GET /equipe/admin/saude`.
///
/// Koha: `about.pl`, which tells versions and settings, not how the system is.
async fn page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    show(&state, &headers, false).await
}

/// The date the operator confirms.
#[derive(serde::Deserialize)]
struct Confirmed {
    /// Anti-forgery token.
    #[serde(default)]
    csrf: String,
}

/// `POST /equipe/admin/saude/data`: the date of the computer is right (clock.md, item 7).
async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Confirmed>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !session.identity.can(Permission::Tasks) {
        return crate::refusal::lacks(&[Permission::Tasks]);
    }
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(clock) = state.server.clock.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let staff = session.identity.id;
    let confirmed = tokio::task::spawn_blocking(move || clock.confirm(staff)).await;
    if confirmed.unwrap_or(false) {
        Redirect::to(PATH).into_response()
    } else {
        let mut response = show(&state, &headers, true).await;
        if response.status() == StatusCode::OK {
            *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
        }
        response
    }
}

/// The page; `failed` is whether an answer about the date could not be recorded.
async fn show(state: &AppState, headers: &HeaderMap, failed: bool) -> Response {
    let Some(session) = current_session(state, headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(reader) = state.server.health.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !session.identity.can(Permission::Tasks) {
        return crate::refusal::lacks(&[Permission::Tasks]);
    }
    let now = now(state);
    let tasks = tasks::health(state, &now).await;
    let watch = state.server.clock.clone();
    let read = move || {
        let hold = watch.as_ref().and_then(|watch| watch.held());
        let loans = hold.and_then(|hold| watch?.loans(&hold));
        (reader.read(), hold, loans)
    };
    let Ok((server, hold, loans)) = tokio::task::spawn_blocking(read).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let center = crate::staff_bar::circulates(state, &session);
    let opens_item = crate::item_status::marks_items(state, &session);
    let mut parts = parts(t, tasks.as_ref(), &server, (center, hold.as_ref()), &now);
    let keeps = crate::staff_api::offered(state, &session);
    parts.extend(system_keys(
        t,
        crate::staff_api::ending_keys(state).await,
        keeps,
    ));
    let troubled = parts.iter().filter(|part| !part.troubles.is_empty());
    render(&StaffHealth {
        t,
        troubled: u64::try_from(troubled.count()).unwrap_or(u64::MAX),
        parts,
        clock: hold.map(|hold| HealthClock {
            failed,
            ..in_doubt(t, (&session.csrf, opens_item), (&hold, loans), &now)
        }),
    })
}

/// The date in doubt, with the loans it dated.
fn in_doubt<'a>(
    t: &I18n,
    (csrf, opens_item): (&'a str, bool),
    (hold, loans): (&ClockHold, Option<LoansInDoubt>),
    now: &Zoned,
) -> HealthClock<'a> {
    let loans = loans.unwrap_or_default();
    HealthClock {
        csrf,
        why: doubt_text(t, hold, now),
        now: moment(t, now.timestamp(), now),
        failed: false,
        loans: (loans.total > 0).then(|| t.get_numbers("clock-loans", &[("count", loans.total)])),
        rows: loans
            .first
            .into_iter()
            .map(|loan| ClockLoan {
                url: loan
                    .barcode
                    .as_deref()
                    .filter(|_| opens_item)
                    .map(|code| format!("/equipe/circulacao/exemplar?codigo={}", url_encode(code))),
                barcode: loan.barcode.unwrap_or_else(|| t.get("loans-no-barcode")),
                title: loan.title,
                due: crate::return_when::moment(t, loan.due),
            })
            .collect(),
    }
}

/// Why the date is in doubt, or that it came right after somebody worked with the wrong one.
/// The header of every staff page says it too.
pub(crate) fn doubt_text(t: &I18n, hold: &ClockHold, now: &Zoned) -> String {
    let name = match hold.doubt(now.timestamp()) {
        Some(ClockDoubt::Back) => "clock-back",
        Some(ClockDoubt::Ahead) => "clock-ahead",
        None => "clock-came-right",
    };
    let (last, found) = (moment(t, hold.last, now), moment(t, hold.found, now));
    let now = moment(t, now.timestamp(), now);
    t.get_texts(name, &[("now", &now), ("last", &last), ("found", &found)])
}

/// The date in doubt for the header of the staff pages, with where to confirm it for who may.
pub(crate) fn warning(
    state: &AppState,
    session: &ActiveSession,
) -> Option<(String, Option<&'static str>)> {
    let hold = state.server.clock.as_ref()?.held()?;
    let page = offered(state, session).then_some("/equipe/admin/saude#data");
    Some((doubt_text(&state.inner.i18n, &hold, &now(state)), page))
}

/// How many parts need attention, for the hub's "Pending" section (item 18), without the
/// tasks, which have a line of their own; `None` when the server could not be read.
pub(crate) async fn troubled_count(state: &AppState) -> Option<u64> {
    let reader = state.server.health.clone()?;
    let now = now(state);
    let tasks = tasks::health(state, &now).await;
    let server = tokio::task::spawn_blocking(move || reader.read())
        .await
        .ok()?;
    let t = &state.inner.i18n;
    let hold = state.server.clock.as_ref().and_then(|clock| clock.held());
    let mut parts = parts(t, tasks.as_ref(), &server, (false, hold.as_ref()), &now);
    parts.extend(system_keys(
        t,
        crate::staff_api::ending_keys(state).await,
        false,
    ));
    // The first part is of the tasks.
    let troubled = parts
        .iter()
        .skip(1)
        .filter(|part| !part.troubles.is_empty());
    u64::try_from(troubled.count()).ok()
}

/// A part, by the name its texts begin with.
fn part(t: &I18n, name: &str, now: Vec<String>, troubles: Vec<String>) -> HealthPart {
    HealthPart {
        name: t.get(&format!("health-{name}")),
        about: t.get(&format!("health-{name}-about")),
        now,
        troubles,
        link: None,
    }
}

/// A part that could not be read (item 4).
fn unread(t: &I18n, name: &str) -> HealthPart {
    part(t, name, Vec::new(), vec![t.get("health-unread")])
}

/// The keys of other systems that end within the month (staff-api.md, item 6); nothing while
/// none does. `keeps` is whether the operator may open their page.
fn system_keys(t: &I18n, ending: Option<u64>, keeps: bool) -> Option<HealthPart> {
    let ending = ending.filter(|ending| *ending > 0)?;
    let trouble = t.get_numbers("health-system-keys-ending", &[("keys", ending)]);
    let mut part = part(t, "system-keys", Vec::new(), vec![trouble]);
    if keeps {
        let page = crate::staff_api::LIST.to_owned();
        part.link = Some((page, t.get("system-accounts-title")));
    }
    Some(part)
}

/// Every part, in the order of the page; `center` is whether the operator may open the
/// notice center, and `hold` the date in doubt.
fn parts(
    t: &I18n,
    tasks: Option<&TasksHealth>,
    server: &ServerHealth,
    (center, hold): (bool, Option<&ClockHold>),
    now: &Zoned,
) -> Vec<HealthPart> {
    let mut parts = vec![automatic(t, tasks), copies(t, tasks), database(t, tasks)];
    parts.push(search(t, server, now));
    parts.push(indexes(t, server));
    parts.extend(harvest(t, &server.unharvested));
    parts.push(notices(t, server, center, now));
    parts.push(
        server
            .queue
            .map_or_else(|| unread(t, "writes"), |queue| writes(t, queue, now)),
    );
    parts.push(
        server
            .disk
            .map_or_else(|| unread(t, "disk"), |disk| space(t, disk)),
    );
    parts.push(clock(t, server, hold, now));
    parts.extend(names(t, server));
    parts.extend((!server.has_certificates).then(|| {
        let trouble = t.get("health-certificates-none");
        part(t, "certificates", Vec::new(), vec![trouble])
    }));
    parts.extend(trail(t, server));
    let since = moment(t, server.up_since, now);
    let mut version = vec![
        t.get_with("health-version-now", "version", &server.version),
        t.get_with("health-version-since", "since", &since),
    ];
    if !server.has_file {
        version.push(t.get("health-version-no-file"));
    }
    parts.push(part(t, "version", version, Vec::new()));
    parts
}

/// The date, the time and the time zone of the computer (items 12 and 12b).
fn clock(t: &I18n, server: &ServerHealth, hold: Option<&ClockHold>, now: &Zoned) -> HealthPart {
    let says = moment(t, now.timestamp(), now);
    let mut lines = vec![t.get_with("health-clock-says", "now", &says)];
    lines.push(match (&server.zone.name, server.zone.chosen) {
        (Some(name), true) => t.get_with("health-clock-zone-chosen", "zone", name),
        (Some(name), false) => t.get_with("health-clock-zone-computer", "zone", name),
        (None, _) => t.get("health-clock-zone-unnamed"),
    });
    let mut troubles = Vec::new();
    if let Some(hold) = hold {
        troubles.push(doubt_text(t, hold, now));
    } else if let Some(last) = server
        .last_change
        .filter(|_| server.clock_is_behind(now.timestamp()))
    {
        let last = moment(t, last, now);
        troubles.push(t.get_with("health-clock-behind", "last", &last));
    }
    if server.zone.is_missing() {
        troubles.push(t.get("health-clock-no-zone"));
    }
    let mut row = part(t, "clock", lines, troubles);
    row.link = hold.map(|_| ("#data".to_owned(), t.get("health-clock-see")));
    row
}

/// The lines the History lost, only when there are any (item 12d).
fn trail(t: &I18n, server: &ServerHealth) -> Option<HealthPart> {
    let Some(lost) = server.lines_lost else {
        return Some(unread(t, "trail"));
    };
    let trouble = || t.get_numbers("health-trail-lost", &[("lines", lost)]);
    (lost > 0).then(|| part(t, "trail", Vec::new(), vec![trouble()]))
}

/// The names of the server's file that the registers no longer have, only when there is one
/// of something the library uses now (item 12a).
fn names(t: &I18n, server: &ServerHealth) -> Option<HealthPart> {
    let Some(gone) = &server.names_gone else {
        return Some(unread(t, "names"));
    };
    let portal = t.portal();
    let troubles: Vec<String> = gone
        .iter()
        .filter(|filed| match filed.of {
            FiledNameOf::RegistrationCategory | FiledNameOf::RegistrationBranch => {
                portal.self_registration
            }
            FiledNameOf::SuggestionsCategory => portal.suggestions,
            FiledNameOf::OpacAddress => true,
        })
        .map(|filed| {
            let text = match filed.of {
                FiledNameOf::RegistrationCategory => "health-names-registration-category",
                FiledNameOf::RegistrationBranch => "health-names-registration-branch",
                FiledNameOf::SuggestionsCategory => "health-names-suggestions-category",
                FiledNameOf::OpacAddress => "health-names-opac-address",
            };
            t.get_with(text, "name", &filed.name)
        })
        .collect();
    (!troubles.is_empty()).then(|| part(t, "names", Vec::new(), troubles))
}

/// The automatic tasks (item 6).
fn automatic(t: &I18n, tasks: Option<&TasksHealth>) -> HealthPart {
    let mut row = tasks.map_or_else(
        || unread(t, "tasks"),
        |tasks| {
            let behind = (tasks.behind > 0)
                .then(|| t.get_numbers("health-tasks-behind", &[("count", tasks.behind)]));
            part(
                t,
                "tasks",
                vec![t.get_numbers("health-tasks-now", &[("count", tasks.total)])],
                behind.into_iter().collect(),
            )
        },
    );
    row.link = Some((tasks::PATH.to_owned(), t.get("health-tasks-see")));
    row
}

/// The backup and the copy that leaves the computer (item 7).
fn copies(t: &I18n, tasks: Option<&TasksHealth>) -> HealthPart {
    let Some(tasks) = tasks else {
        return unread(t, "backup");
    };
    let (backup, remote) = (&tasks.backup, &tasks.remote);
    let mut troubles = Vec::new();
    if let Some(why) = &backup.behind {
        troubles.push(why.clone());
    } else if !backup.ever {
        troubles.push(t.get("health-backup-never"));
    }
    if remote.off {
        troubles.push(t.get("health-backup-stays"));
    } else if let Some(why) = &remote.behind {
        troubles.push(why.clone());
    }
    if let Some(why) = &tasks.rehearsal.behind {
        troubles.push(why.clone());
    } else if !tasks.rehearsal.off && !tasks.rehearsal.ever {
        troubles.push(t.get("health-backup-unrehearsed"));
    }
    let mut now = vec![t.get_with("health-backup-now", "last", &backup.last)];
    if !remote.off {
        now.push(t.get_with("health-backup-remote", "last", &remote.last));
    }
    if !tasks.rehearsal.off {
        now.push(t.get_with("health-backup-rehearsal", "last", &tasks.rehearsal.last));
    }
    if backup.ever || remote.ever {
        now.push(t.get("health-backup-open"));
    }
    part(t, "backup", now, troubles)
}

/// The daily check of the database (item 7b).
fn database(t: &I18n, tasks: Option<&TasksHealth>) -> HealthPart {
    let Some(check) = tasks.map(|tasks| &tasks.database) else {
        return unread(t, "database");
    };
    let now = if check.ever || check.behind.is_some() {
        t.get_with("health-database-now", "last", &check.last)
    } else {
        t.get("health-database-soon")
    };
    part(
        t,
        "database",
        vec![now],
        check.behind.clone().into_iter().collect(),
    )
}

/// The changes on their way to the search (item 8).
fn search(t: &I18n, server: &ServerHealth, now: &Zoned) -> HealthPart {
    let Some(search) = server.search else {
        return unread(t, "search");
    };
    let waiting = search.changes.waiting;
    let mut lines = vec![t.get_numbers("health-search-now", &[("count", waiting)])];
    if let Some(oldest) = search.changes.oldest {
        lines.push(t.get_with("health-search-oldest", "since", &moment(t, oldest, now)));
    }
    let mut troubles = Vec::new();
    if !server.unread.is_empty() {
        troubles.push(numbered(t, "health-search-unread", &server.unread));
    }
    let trouble = search
        .trouble(server.up_since, now.timestamp())
        .map(|trouble| {
            t.get(match trouble {
                SearchTrouble::Failed => "health-search-failed",
                SearchTrouble::Late => "health-search-late",
            })
        });
    troubles.extend(trouble);
    part(t, "search", lines, troubles)
}

/// How many numbers the page writes; the log has them all.
const NUMBERS_SHOWN: usize = 10;

/// The records a harvest had to leave out (item 8b); only when there are any.
fn harvest(t: &I18n, unharvested: &[InstanceId]) -> Option<HealthPart> {
    (!unharvested.is_empty()).then(|| {
        let trouble = numbered(t, "health-harvest-left-out", unharvested);
        part(t, "harvest", Vec::new(), vec![trouble])
    })
}

/// The text `key` with how many `records` there are and the first numbers (items 8a and 8b).
fn numbered(t: &I18n, key: &str, records: &[InstanceId]) -> String {
    let numbers: Vec<String> = records
        .iter()
        .take(NUMBERS_SHOWN)
        .map(|instance| instance.0.to_string())
        .collect();
    let count = records.len().to_string();
    t.get_texts(key, &[("count", &count), ("numbers", &numbers.join(", "))])
}

/// What the index `name` holds, in words.
const fn holds(name: IndexName) -> &'static str {
    match name {
        IndexName::Records => "health-index-records",
        IndexName::LoneWorks => "health-index-lone-works",
        IndexName::Authorities => "health-index-authorities",
        IndexName::Subscriptions => "health-index-subscriptions",
        IndexName::Acquisitions => "health-index-acquisitions",
        IndexName::Pages => "health-index-pages",
        IndexName::LooseTitles => "health-index-loose-titles",
    }
}

/// What each index holds against the database (item 9).
fn indexes(t: &I18n, server: &ServerHealth) -> HealthPart {
    let waiting = server.waiting();
    let line = |count: &IndexCount| {
        let held = [
            ("documents", count.documents.unwrap_or(0)),
            ("rows", count.rows.unwrap_or(0)),
        ];
        let said = match count.matches(waiting) {
            IndexMatch::Complete => t.get_numbers("health-index-complete", &held),
            IndexMatch::Updating => t.get_numbers("health-index-updating", &held),
            IndexMatch::Differs | IndexMatch::LeftBehind => {
                t.get_numbers("health-index-differs", &held)
            }
            IndexMatch::Unread => t.get("health-index-unread"),
        };
        format!("{}: {said}", t.get(holds(count.index)))
    };
    let any = |wanted: IndexMatch| {
        let mut counts = server.indexes.iter();
        counts.any(|count| count.matches(waiting) == wanted)
    };
    let mut troubles = Vec::new();
    if any(IndexMatch::Differs) {
        troubles.push(t.get("health-index-trouble"));
    }
    if any(IndexMatch::Unread) {
        troubles.push(t.get("health-unread"));
    }
    let mut lines: Vec<String> = server.indexes.iter().map(line).collect();
    lines.extend(server.remade.iter().map(|(index, why)| {
        let said = match why {
            Remade::Damaged => "health-index-remade-damaged",
            Remade::Ahead => "health-index-remade-ahead",
        };
        format!("{}: {}", t.get(holds(*index)), t.get(said))
    }));
    part(t, "index", lines, troubles)
}

/// The notices, one line a channel (item 10).
fn notices(t: &I18n, server: &ServerHealth, center: bool, now: &Zoned) -> HealthPart {
    let Some(channels) = &server.notices else {
        return unread(t, "notices");
    };
    let name = |notices: &ChannelNotices| {
        t.get(match notices.channel {
            Transport::Email => "health-notices-email",
            Transport::Mobile => "health-notices-mobile",
            Transport::Print => "health-notices-print",
        })
    };
    let days = u64::try_from(NOTICE_DAYS).unwrap_or(0);
    let lines = channels.iter().map(|(notices, set_up)| {
        let said = if *set_up == ChannelSetUp::Off {
            t.get_numbers("health-notices-off", &[("waiting", notices.waiting)])
        } else {
            let counts = [
                ("sent", notices.sent),
                ("failed", notices.failed),
                ("waiting", notices.waiting),
                ("days", days),
            ];
            t.get_numbers("health-notices-now", &counts)
        };
        format!("{}: {said}", name(notices))
    });
    let troubles = channels.iter().filter_map(|(notices, set_up)| {
        let trouble = notices.trouble(set_up, now.timestamp())?;
        let why = match trouble {
            ChannelTrouble::NoSecret => {
                let keys = match set_up {
                    ChannelSetUp::NoSecret(keys) => keys.join(", "),
                    ChannelSetUp::Off | ChannelSetUp::On | ChannelSetUp::KeyRefused => {
                        String::new()
                    }
                };
                let texts = [("channel", name(notices)), ("keys", keys)];
                let texts = texts.each_ref().map(|(key, text)| (*key, text.as_str()));
                return Some(t.get_texts("health-notices-no-secret", &texts));
            }
            ChannelTrouble::KeyRefused => "health-notices-key-refused",
            ChannelTrouble::Stuck => "health-notices-stuck",
            ChannelTrouble::Failing => "health-notices-failing",
        };
        Some(t.get_with(why, "channel", &name(notices)))
    });
    let mut row = part(t, "notices", lines.collect(), troubles.collect());
    row.link = center.then(|| {
        let path = crate::notice_center::PATH.to_owned();
        (path, t.get("health-notices-see"))
    });
    row
}

/// The write queue, and what it refused (item 15).
fn writes(t: &I18n, queue: WriteQueue, now: &Zoned) -> HealthPart {
    let days = u64::try_from(REFUSAL_DAYS).unwrap_or(0);
    let refused = [("count", queue.refusals.refused), ("days", days)];
    let mut lines = vec![t.get_numbers("health-writes-refused", &refused)];
    if let Some(last) = queue.refusals.last {
        lines.push(t.get_with("health-writes-last", "last", &moment(t, last, now)));
    }
    let waited = [("peak", queue.peak), ("capacity", queue.capacity)];
    lines.push(t.get_numbers("health-writes-peak", &waited));
    let trouble = queue
        .refused_lately(now.timestamp())
        .then(|| t.get("health-writes-trouble"));
    part(t, "writes", lines, trouble.into_iter().collect())
}

/// The disk (item 11).
fn space(t: &I18n, disk: DiskSpace) -> HealthPart {
    let low = disk
        .is_low()
        .then(|| t.get_with("health-disk-low", "least", &size(disk.least())));
    let uncleaned = disk
        .uncleaned
        .then(|| t.get_with("health-disk-uncleaned", "least", &size(disk.least())));
    part(
        t,
        "disk",
        [
            t.get_with("health-disk-free", "size", &size(disk.free)),
            t.get_with("health-disk-database", "size", &size(disk.database)),
        ]
        .into_iter()
        .chain(uncleaned)
        .collect(),
        low.into_iter().collect(),
    )
}

/// Bytes as a person reads them, rounded down, in the units disks are sold by.
fn size(bytes: u64) -> String {
    const MEGABYTE: u64 = 1_000_000;
    const GIGABYTE: u64 = 1_000 * MEGABYTE;
    if bytes >= 10 * GIGABYTE {
        format!("{} GB", bytes / GIGABYTE)
    } else {
        format!("{} MB", bytes / MEGABYTE)
    }
}

#[cfg(test)]
#[path = "system_health_tests.rs"]
mod tests;
