// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/perfil-da-biblioteca`: applying the profile of a kind of library, with
//! what it changes shown before, and undoing it
//! (docs/specs/operations/library-profiles.md, items 9 to 20).

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::circulation_rules::RuleBook;
use elzevir_app::circulation_settings::{
    CirculationSettingsCommand, CirculationSettingsError, CirculationSettingsRefusal,
    CirculationSettingsStore, Policies,
};
use elzevir_app::library_profiles::{
    Now, ProfileAnswer, ProfileApplication, ProfileChange, Standing, answers, undoable,
};
use elzevir_app::staff::Permission;
use elzevir_data::RuleKind;
use elzevir_data::library_profile::LibraryProfile;
use elzevir_domain::circulation_rules::CirculationRule;
use elzevir_domain::policy::Source;
use elzevir_web_templates::{
    I18n, LibraryProfilePage, ProfileAnswerGroup, ProfileAnswerRow, ProfileOffer, ProfilePreview,
    ProfileUndo, TrailChange,
};
use serde::Deserialize;

use crate::circulation_choices::{refusal_text, value_text};
use crate::circulation_rules::label;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The address of the page.
const PAGE: &str = "/equipe/admin/perfil-da-biblioteca";

/// The page; its History is with the choices'.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/admin/perfil-da-biblioteca", get(show).post(change))
}

/// Whether the operator opens the page.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.circulation_settings.is_some()
        && state.rules.is_some()
        && session.identity.can(Permission::CirculationPolicy)
}

/// The name of a profile.
fn name(t: &I18n, profile: LibraryProfile) -> String {
    t.get(&format!("profile-{}", profile.info().key))
}

fn offer(t: &I18n, profile: LibraryProfile) -> ProfileOffer {
    ProfileOffer {
        key: profile.info().key,
        name: name(t, profile),
        about: t.get(&format!("profile-{}-about", profile.info().key)),
    }
}

/// Where the page reads from.
#[derive(Clone)]
struct Ports {
    settings: Arc<dyn CirculationSettingsStore>,
    rules: Arc<dyn RuleBook>,
}

/// What the library has now.
struct Library {
    policies: Policies,
    rules: Vec<CirculationRule>,
    applications: Vec<ProfileApplication>,
}

impl Ports {
    async fn read(&self) -> Result<Library, Box<Response>> {
        let ports = self.clone();
        let read = tokio::task::spawn_blocking(move || {
            Some(Library {
                policies: ports.settings.policies_in_force().ok()?,
                rules: ports.rules.rules().ok()?,
                applications: ports.settings.profile_applications().ok()?,
            })
        });
        match read.await {
            Ok(Some(library)) => Ok(library),
            Ok(None) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
        }
    }
}

/// The signed-in operator and the ports, or the answer that ends the request.
fn open(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Ports), Box<Response>> {
    let needed = [Permission::CirculationPolicy];
    let (session, rules) = crate::circulation_rules::open_for(state, headers, &needed)?;
    let Some(settings) = state.circulation_settings.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, Ports { settings, rules }))
}

/// The question a change answers, as its own page asks it.
fn question(t: &I18n, change: &ProfileChange) -> String {
    match change {
        ProfileChange::Choice { choice, .. } => t.get(choice.0.info().question),
        ProfileChange::Rule { rule, .. } => {
            RuleKind::from_koha_name(rule).map_or_else(|| rule.clone(), |kind| label(t, kind))
        }
    }
}

/// What was saved before a change and what is after it, as read.
fn sides(t: &I18n, change: &ProfileChange) -> (String, String) {
    match change {
        ProfileChange::Choice {
            choice,
            before,
            after,
        } => (
            value_text(t, choice.0, before.clone()),
            value_text(t, choice.0, after.clone()),
        ),
        ProfileChange::Rule { before, after, .. } => {
            let text =
                |value: &Option<String>| value.clone().unwrap_or_else(|| t.get("profile-no-rule"));
            (text(before), text(after))
        }
    }
}

/// The changes of a profile, as its line in the History lists them (item 19).
pub(crate) fn trail(t: &I18n, changes: &[ProfileChange]) -> Vec<TrailChange> {
    changes
        .iter()
        .map(|change| TrailChange {
            part: question(t, change),
            values: Some(sides(t, change)),
        })
        .collect()
}

/// The sentence of that line, with the reason given.
pub(crate) fn said(t: &I18n, key: &str, profile: LibraryProfile, reason: &str) -> String {
    let line = t.get_with(key, "profile", &name(t, profile));
    if reason.is_empty() {
        line
    } else {
        line + " " + &t.get_with("choice-reason-said", "reason", reason)
    }
}

/// A mark of what the page read, so that a form over an older reading is not applied.
fn mark(answers: &[ProfileAnswer]) -> String {
    let mut hasher = DefaultHasher::new();
    format!("{answers:?}").hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// The permission the person lacks for a change, by name.
fn lacks(t: &I18n, session: &ActiveSession, change: &ProfileChange) -> Option<String> {
    let missing = change
        .needs()
        .into_iter()
        .find(|needed| !session.identity.can(*needed))?;
    Some(t.get_with(
        "profile-lacks",
        "permission",
        &t.get(&format!("staff-permission-{}", missing.as_str())),
    ))
}

/// One answer that differs, as a row.
fn row(
    t: &I18n,
    session: &ActiveSession,
    answer: &ProfileAnswer,
    marked: Option<&BTreeSet<String>>,
) -> ProfileAnswerRow {
    let (_, then) = sides(t, &answer.change);
    let answered = answer.standing == Standing::Answered;
    let (now, note) = match &answer.now {
        Now::Choice(value, source) => {
            let text = match &answer.change {
                ProfileChange::Choice { choice, .. } => {
                    value_text(t, choice.0, Some(value.clone()))
                }
                ProfileChange::Rule { .. } => String::new(),
            };
            let note = match source {
                Source::File(key) => Some(t.get_with("profile-in-file", "key", key)),
                Source::Institution { .. } | Source::Exception { .. } => {
                    Some(t.get("profile-answered"))
                }
                Source::KohaDefault => None,
            };
            (text, note)
        }
        Now::Rule { value, others } => {
            let text = value.clone().unwrap_or_else(|| t.get("profile-no-rule"));
            let mut notes = Vec::new();
            if answered {
                notes.push(t.get("profile-answered"));
            }
            if let Ok(others @ 1..) = u64::try_from(*others) {
                notes.push(t.get_numbers("profile-other-rules", &[("rules", others)]));
            }
            (text, (!notes.is_empty()).then(|| notes.join(" ")))
        }
    };
    let key = answer.change.name().to_owned();
    ProfileAnswerRow {
        what: question(t, &answer.change),
        now,
        then,
        // What the library already decided stays, unless the person marks it.
        marked: marked.map_or(!answered, |marked| marked.contains(&key)),
        lacks: lacks(t, session, &answer.change),
        note,
        key,
    }
}

/// What applying `profile` changes.
fn preview(
    t: &I18n,
    session: &ActiveSession,
    profile: LibraryProfile,
    found: &[ProfileAnswer],
    marked: Option<&BTreeSet<String>>,
) -> ProfilePreview {
    let mut groups: Vec<ProfileAnswerGroup> = Vec::new();
    let mut same = Vec::new();
    for answer in found {
        if answer.standing == Standing::Same {
            same.push(question(t, &answer.change));
            continue;
        }
        let heading = t.get(match &answer.change {
            ProfileChange::Choice { choice, .. } => choice.0.info().group,
            ProfileChange::Rule { .. } => "tool-rules",
        });
        let row = row(t, session, answer, marked);
        match groups.iter_mut().find(|group| group.heading == heading) {
            Some(group) => group.rows.push(row),
            None => groups.push(ProfileAnswerGroup {
                heading,
                rows: vec![row],
            }),
        }
    }
    let count = |standing| {
        let these = found.iter().filter(|answer| answer.standing == standing);
        u64::try_from(these.count()).unwrap_or(u64::MAX)
    };
    let (open, answered) = (count(Standing::Open), count(Standing::Answered));
    let mut summary = if open + answered == 0 {
        t.get("profile-nothing")
    } else {
        t.get_numbers("profile-summary", &[("changes", open + answered)])
    };
    if answered > 0 {
        summary.push(' ');
        summary += &t.get_numbers("profile-summary-answered", &[("answered", answered)]);
    }
    ProfilePreview {
        offer: offer(t, profile),
        summary,
        groups,
        same,
        read: mark(found),
    }
}

/// What the page shows besides what the library has.
#[derive(Default)]
struct Shown {
    profile: Option<LibraryProfile>,
    undo: bool,
    marked: Option<BTreeSet<String>>,
    reason: String,
    notice: Option<String>,
    refused: Option<(StatusCode, String)>,
}

/// The profile the library follows, and when it was applied.
fn current(t: &I18n, library: &Library) -> Option<String> {
    let last = library
        .applications
        .iter()
        .rfind(|application| application.undone.is_none())?;
    let away = last.undo_plan(&library.policies, &library.rules).left.len();
    let line = t.get_texts(
        if last.origin {
            "profile-started"
        } else {
            "profile-followed"
        },
        &[
            ("profile", &name(t, last.profile)),
            (
                "when",
                &crate::patrons::logged_text(t, &last.at.to_string()),
            ),
        ],
    );
    let away = u64::try_from(away).unwrap_or(u64::MAX);
    Some(if away == 0 {
        line
    } else {
        line + " " + &t.get_numbers("profile-away", &[("changes", away)])
    })
}

/// Draws the page.
fn page(state: &AppState, session: &ActiveSession, library: &Library, shown: Shown) -> Response {
    let t = &state.inner.i18n;
    let last = undoable(&library.applications);
    let undo = last.filter(|_| shown.undo).map(|last| {
        let plan = last.undo_plan(&library.policies, &library.rules);
        ProfileUndo {
            id: last.id,
            heading: t.get_with("profile-undo-heading", "profile", &name(t, last.profile)),
            back: plan
                .back
                .iter()
                .map(|change| {
                    let (now, then) = sides(t, change);
                    (question(t, change), now, then)
                })
                .collect(),
            left: plan.left.iter().map(|change| question(t, change)).collect(),
        }
    });
    let preview = shown.profile.map(|profile| {
        let found = answers(profile, &library.policies, &library.rules);
        preview(t, session, profile, &found, shown.marked.as_ref())
    });
    let (status, refused) = shown.refused.unzip();
    let body = render(&LibraryProfilePage {
        t,
        csrf: &session.csrf,
        current: current(t, library),
        undoable: last.map(|last| last.id),
        offers: LibraryProfile::ALL
            .into_iter()
            .map(|profile| offer(t, profile))
            .collect(),
        people: crate::library_people::offered(state, session),
        preview,
        undo,
        reason: shown.reason,
        notice: shown.notice,
        refused,
    });
    (status.unwrap_or(StatusCode::OK), body).into_response()
}

/// What the address asks for.
#[derive(Deserialize)]
struct Asked {
    /// The profile to look at.
    #[serde(default)]
    perfil: String,
    /// The application to undo.
    #[serde(default)]
    desfazer: String,
    /// What was just done.
    #[serde(default)]
    feito: String,
}

/// `GET /equipe/admin/perfil-da-biblioteca`: the profiles; `?perfil=` shows what one
/// changes, and `?desfazer=` what undoing the last one gives back.
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let library = match ports.read().await {
        Ok(library) => library,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let shown = Shown {
        profile: LibraryProfile::from_key(&asked.perfil),
        undo: undoable(&library.applications)
            .is_some_and(|last| last.id.to_string() == asked.desfazer),
        notice: match asked.feito.as_str() {
            "aplicado" => Some(t.get("profile-applied")),
            "desfeito" => Some(t.get("profile-undone")),
            _ => None,
        },
        ..Shown::default()
    };
    page(&state, &session, &library, shown)
}

/// The form as sent: the marked answers repeat one name.
struct Posted {
    csrf: String,
    profile: Option<LibraryProfile>,
    application: Option<i64>,
    read: String,
    reason: String,
    marked: BTreeSet<String>,
}

impl Posted {
    fn from(fields: Vec<(String, String)>) -> Self {
        let mut posted = Self {
            csrf: String::new(),
            profile: None,
            application: None,
            read: String::new(),
            reason: String::new(),
            marked: BTreeSet::new(),
        };
        for (field, value) in fields {
            match field.as_str() {
                "csrf" => posted.csrf = value,
                "perfil" => posted.profile = LibraryProfile::from_key(&value),
                "desfazer" => posted.application = value.parse().ok(),
                "lido" => posted.read = value,
                "reason" => value.trim().clone_into(&mut posted.reason),
                "marcar" => {
                    posted.marked.insert(value);
                }
                _ => {}
            }
        }
        posted
    }

    /// The command the form asks for over what the library has now, or why there is none.
    fn command(
        &self,
        library: &Library,
        at: jiff::Timestamp,
    ) -> Result<CirculationSettingsCommand, CirculationSettingsRefusal> {
        let reason = self.reason.clone();
        if let Some(id) = self.application {
            let last = undoable(&library.applications)
                .filter(|last| last.id == id)
                .ok_or(CirculationSettingsRefusal::NotUndoable)?;
            return Ok(CirculationSettingsCommand::UndoProfile {
                application: id,
                profile: last.profile,
                changes: last.undo_plan(&library.policies, &library.rules).back,
                reason,
                at,
            });
        }
        let profile = self
            .profile
            .ok_or(CirculationSettingsRefusal::NothingInProfile)?;
        let found = answers(profile, &library.policies, &library.rules);
        if mark(&found) != self.read {
            return Err(CirculationSettingsRefusal::Stale);
        }
        Ok(CirculationSettingsCommand::ApplyProfile {
            profile,
            changes: found
                .into_iter()
                .filter(|answer| answer.standing != Standing::Same)
                .filter(|answer| self.marked.contains(answer.change.name()))
                .map(|answer| answer.change)
                .collect(),
            origin: false,
            reason,
            at,
        })
    }
}

/// `POST /equipe/admin/perfil-da-biblioteca`: applies a profile, or undoes the last one.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = Posted::from(fields);
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let library = match ports.read().await {
        Ok(library) => library,
        Err(response) => return *response,
    };
    let at = crate::circulation::now(&state).timestamp();
    let command = match posted.command(&library, at) {
        Ok(command) => command,
        Err(refusal) => return refused(&state, &session, &ports, posted, refusal).await,
    };
    let missing = command
        .profile_changes()
        .unwrap_or_default()
        .iter()
        .flat_map(ProfileChange::needs)
        .find(|needed| !session.identity.can(*needed));
    if let Some(missing) = missing {
        return crate::refusal::lacks(&[missing]);
    }
    let (writer, actor) = (Arc::clone(&ports.settings), session.identity.id);
    let result = tokio::task::spawn_blocking(move || writer.change(actor, command))
        .await
        .unwrap_or_else(|error| Err(CirculationSettingsError::Unavailable(error.to_string())));
    match result {
        Ok(()) => {
            crate::access_limits::refresh(&state).await;
            let done = if posted.application.is_some() {
                "desfeito"
            } else {
                "aplicado"
            };
            Redirect::to(&format!("{PAGE}?feito={done}")).into_response()
        }
        Err(CirculationSettingsError::Refused(refusal)) => {
            refused(&state, &session, &ports, posted, refusal).await
        }
        Err(CirculationSettingsError::Busy | CirculationSettingsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The page over what is stored now, with why the form was refused and what was marked.
async fn refused(
    state: &AppState,
    session: &ActiveSession,
    ports: &Ports,
    posted: Posted,
    refusal: CirculationSettingsRefusal,
) -> Response {
    let library = match ports.read().await {
        Ok(library) => library,
        Err(response) => return *response,
    };
    let status = match refusal {
        CirculationSettingsRefusal::Stale | CirculationSettingsRefusal::NotUndoable => {
            StatusCode::CONFLICT
        }
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    let shown = Shown {
        profile: posted.profile.filter(|_| posted.application.is_none()),
        undo: posted.application.is_some(),
        marked: Some(posted.marked),
        reason: posted.reason,
        notice: None,
        refused: Some((status, refusal_text(&state.inner.i18n, refusal))),
    };
    page(state, session, &library, shown)
}
