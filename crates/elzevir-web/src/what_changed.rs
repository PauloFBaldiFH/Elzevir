// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/o-que-mudou`: the screens and choices an update brought or took away, and
//! the notice of it on the staff home (docs/specs/operations/what-changed.md, items 10 to 14).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::what_changed::{
    Changes, ChangesSeen, Entry, EntryKind, PhotographError, ReleaseHistory, compare,
};
use elzevir_data::policy_choice::{CatalogChoiceKey, ChoiceInfo, ChoiceKey, ChoiceType};
use elzevir_domain::catalog::Money;
use elzevir_domain::language::Language;
use elzevir_web_templates::{ChangeRow, ChangesNotice, I18n, StaffWhatChanged};
use serde::Deserialize;

use crate::generated::staff_screens::{HUBS, SCREENS};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The page's address.
const PATH: &str = "/equipe/admin/o-que-mudou";

/// The page and the button of the notice.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(page))
        .route("/equipe/admin/o-que-mudou/visto", post(seen))
}

/// Whether the operator answers for something that an update may change: a policy, or the
/// installation (item 10).
fn answers(session: &ActiveSession) -> bool {
    [
        Permission::System,
        Permission::Tasks,
        Permission::CirculationPolicy,
        Permission::MoneyPolicy,
        Permission::PrivacyPolicy,
        Permission::CatalogPolicy,
    ]
    .into_iter()
    .any(|permission| session.identity.can(permission))
}

/// Whether the operator sees the page.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.server.versions.is_some() && answers(session)
}

/// The versions of the installation and what differs between two of them.
struct Read {
    versions: Vec<String>,
    /// The version compared with the running one; `None` when there is none.
    since: Option<String>,
    changes: Changes,
}

impl Read {
    /// The versions before the running one, newest first.
    fn earlier(&self) -> impl Iterator<Item = &String> {
        self.versions.iter().rev().skip(1)
    }
}

/// Reads what changed since `asked`, or since the version before the running one.
fn read(history: &dyn ReleaseHistory, asked: Option<&str>) -> Result<Read, PhotographError> {
    let mut read = Read {
        versions: history.photographed_versions()?,
        since: None,
        changes: Changes::default(),
    };
    let found = read
        .earlier()
        .find(|version| asked.is_none_or(|asked| asked == version.as_str()))
        .cloned();
    let (Some(since), Some(running)) = (found, read.versions.last()) else {
        return Ok(read);
    };
    if let (Some(before), Some(now)) = (history.photograph(&since)?, history.photograph(running)?) {
        read.changes = compare(&before.entries, &now.entries);
        read.since = Some(since);
    }
    Ok(read)
}

/// The version from which `staff` has something to see: the one it saw last, or the oldest
/// kept for an account from before them all (item 13). `None` when nothing differs.
fn unseen(history: &dyn ReleaseHistory, staff: StaffId) -> Result<Option<Read>, PhotographError> {
    let versions = history.photographed_versions()?;
    let last = history
        .changes_seen(staff)?
        .or_else(|| versions.first().cloned());
    if last.is_none() || last.as_ref() == versions.last() {
        return Ok(None);
    }
    let read = read(history, last.as_deref())?;
    Ok((!read.changes.is_empty()).then_some(read))
}

/// The notice of the staff home; `None` when there is nothing new for the account, or when
/// it could not be read, since the home works without it.
pub(crate) async fn notice(state: &AppState, session: &ActiveSession) -> Option<ChangesNotice> {
    let history = state.server.versions.clone()?;
    if !answers(session) {
        return None;
    }
    let staff = session.identity.id;
    let read = tokio::task::spawn_blocking(move || unseen(history.as_ref(), staff))
        .await
        .ok()?
        .ok()??;
    let t = &state.inner.i18n;
    let count = |kind: EntryKind| {
        let new = read.changes.added.iter().filter(|new| new.kind == kind);
        u64::try_from(new.count()).unwrap_or(u64::MAX)
    };
    let gone = u64::try_from(read.changes.removed.len()).unwrap_or(u64::MAX);
    let lines = [
        ("changes-notice-screens", count(EntryKind::Screen)),
        ("changes-notice-choices", count(EntryKind::Choice)),
        ("changes-notice-gone", gone),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .map(|(key, count)| t.get_numbers(key, &[("count", count)]))
    .collect();
    Some(ChangesNotice {
        version: read.versions.last()?.clone(),
        since: read.since?,
        lines,
    })
}

/// `?desde=`: the version to compare with.
#[derive(Deserialize)]
struct Ask {
    desde: Option<String>,
}

/// `GET /equipe/admin/o-que-mudou`.
///
/// Koha: `about.pl` has the text of the release, the same for every library.
async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(ask): Query<Ask>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(history) = state.server.versions.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !answers(&session) {
        return crate::refusal::lacking(&session, answers);
    }
    let found =
        tokio::task::spawn_blocking(move || read(history.as_ref(), ask.desde.as_deref())).await;
    let Ok(Ok(found)) = found else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let row = |entry: &Entry| row(&state, &session, entry);
    let of = |entries: &[Entry], kind: EntryKind| {
        let these = entries.iter().filter(|entry| entry.kind == kind);
        these.map(row).collect::<Vec<_>>()
    };
    render(&StaffWhatChanged {
        t,
        version: found.versions.last().cloned().unwrap_or_default(),
        earlier: found.earlier().cloned().collect(),
        new_screens: of(&found.changes.added, EntryKind::Screen),
        new_choices: of(&found.changes.added, EntryKind::Choice),
        gone_screens: of(&found.changes.removed, EntryKind::Screen),
        gone_choices: of(&found.changes.removed, EntryKind::Choice),
        other_factory: found
            .changes
            .factory_changed
            .iter()
            .map(|change| row(&change.now))
            .collect(),
        since: found.since,
    })
}

/// A screen or choice in words, with a link when this operator can open it. What this
/// version no longer has shows by the name it had.
fn row(state: &AppState, session: &ActiveSession, entry: &Entry) -> ChangeRow {
    let t = &state.inner.i18n;
    let mut line = ChangeRow {
        name: match t.language() {
            Language::English => entry.english.clone(),
            Language::Portuguese => entry.portuguese.clone(),
        },
        place: String::new(),
        factory: String::new(),
        href: None,
    };
    let screen = |route: &str| SCREENS.iter().find(|screen| screen.route == route);
    let opens = |route: &str| {
        screen(route).is_some_and(|s| crate::system_map::shown(s) && (s.allowed)(state, session))
    };
    match entry.kind {
        EntryKind::Screen => {
            let hub = screen(&entry.key).map_or("", |screen| screen.hub);
            if let Some(hub) = HUBS.iter().find(|entry| entry.key == hub) {
                line.place = t.get(hub.name_key);
            }
            line.href = opens(&entry.key).then(|| entry.key.clone());
        }
        EntryKind::Choice => {
            let choice = ChoiceKey::from_key(&entry.key);
            let catalog = CatalogChoiceKey::from_key(&entry.key);
            if let Some(info) = choice
                .map(ChoiceKey::info)
                .or_else(|| catalog.map(CatalogChoiceKey::info))
            {
                line.place = t.get(info.group);
                line.factory = factory_text(t, info);
            }
            line.href = choice
                .map(crate::circulation_choices::href)
                .filter(|href| opens(href.split('#').next().unwrap_or_default()));
        }
    }
    line
}

/// The factory value of a choice, as its own page names it.
fn factory_text(t: &I18n, info: &ChoiceInfo) -> String {
    let label = |name: &str| t.get(&format!("{}-{name}", info.question));
    match info.value {
        ChoiceType::Boolean { koha_default: true } => t.get("choice-yes"),
        ChoiceType::Boolean {
            koha_default: false,
        } => t.get("choice-no"),
        ChoiceType::MoneyLimit {
            koha_default_cents: None,
        } => t.get("choice-no-limit"),
        ChoiceType::MoneyLimit {
            koha_default_cents: Some(cents),
        } => crate::circulation::money(t, Money(cents)),
        ChoiceType::WholeNumber { koha_default } => koha_default.to_string(),
        ChoiceType::Options { koha_default, .. } => label(koha_default),
        ChoiceType::Text {
            koha_default: "", ..
        }
        | ChoiceType::OptionSet {
            koha_default: [], ..
        } => t.get("choice-none"),
        ChoiceType::Text { koha_default, .. } => koha_default.to_owned(),
        ChoiceType::OptionSet { koha_default, .. } => {
            let labels: Vec<_> = koha_default.iter().map(|name| label(name)).collect();
            labels.join(", ")
        }
    }
}

/// The notice's buttons: see the list, or only close it.
#[derive(Deserialize)]
struct Seen {
    csrf: String,
    /// The version the notice was drawn for: a newer one that started meanwhile stays new.
    versao: String,
    /// Where the list begins, for the button that opens it.
    desde: Option<String>,
}

/// `POST /equipe/admin/o-que-mudou/visto`: the notice does not come back to this account
/// (item 12).
async fn seen(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Seen>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(history) = state.server.versions.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !answers(&session) {
        return crate::refusal::lacking(&session, answers);
    }
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let seen = ChangesSeen {
        staff: session.identity.id,
        version: form.versao,
    };
    let Ok(Ok(())) = tokio::task::spawn_blocking(move || history.see_changes(seen)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match form.desde {
        Some(since) => {
            let query = serde_urlencoded::to_string([("desde", since)]).unwrap_or_default();
            Redirect::to(&format!("{PATH}?{query}")).into_response()
        }
        None => Redirect::to("/equipe").into_response(),
    }
}
