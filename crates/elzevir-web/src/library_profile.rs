// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/perfil-da-biblioteca`: applying the profile of a kind of library, with
//! what it changes shown before, and undoing it
//! (docs/specs/operations/library-profiles.md, items 9 to 20 and 29 to 38).

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::Arc;

use axum::extract::multipart::MultipartRejection;
use axum::extract::{DefaultBodyLimit, Multipart, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::circulation_rules::RuleBook;
use elzevir_app::circulation_settings::{
    CirculationSettingsCommand, CirculationSettingsError, CirculationSettingsRefusal,
    CirculationSettingsStore, Policies,
};
use elzevir_app::library_profiles::file::{FileUnread, MAX_FILE_BYTES, export, import};
use elzevir_app::library_profiles::{
    Applied, Now, OpenFines, ProfileAnswer, ProfileApplication, ProfileChange, Proposal, Standing,
    answers, undoable,
};
use elzevir_app::staff::Permission;
use elzevir_data::RuleKind;
use elzevir_data::library_profile::LibraryProfile;
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::policy::Source;
use elzevir_web_templates::{
    I18n, LibraryProfilePage, ProfileAnswerGroup, ProfileAnswerRow, ProfileOffer, ProfilePreview,
    ProfileUndo, TrailChange,
};
use serde::Deserialize;

use crate::circulation_choices::{refusal_text, value_text};
use crate::circulation_rules::{Names, label, names};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The address of the page.
const PAGE: &str = "/equipe/admin/perfil-da-biblioteca";

/// The most bytes of an upload: the file and the form around it.
const MAX_UPLOAD: usize = MAX_FILE_BYTES + 16 * 1024;

/// The page; its History is with the choices'.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/admin/perfil-da-biblioteca",
            get(show)
                .post(change)
                .layer(DefaultBodyLimit::max(4 * MAX_UPLOAD)),
        )
        .route(
            "/equipe/admin/perfil-da-biblioteca/arquivo",
            post(upload).layer(DefaultBodyLimit::max(MAX_UPLOAD)),
        )
        .route("/equipe/admin/perfil-da-biblioteca/baixar", get(download))
}

/// Whether the operator opens the page.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.circulation_settings.is_some()
        && state.rules.is_some()
        && session.identity.can(Permission::CirculationPolicy)
}

/// The name of a profile.
fn name(t: &I18n, profile: Applied) -> String {
    t.get(&format!("profile-{}", profile.key()))
}

fn offer(t: &I18n, profile: Applied) -> ProfileOffer {
    ProfileOffer {
        key: profile.key(),
        name: name(t, profile),
        about: t.get(&format!("profile-{}-about", profile.key())),
        kind: matches!(profile, Applied::Kind(_)),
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
    fines: OpenFines,
    /// The branches, categories and policies a rule may name.
    names: Names,
}

impl Ports {
    async fn read(&self, state: &AppState) -> Result<Library, Box<Response>> {
        let ports = self.clone();
        let unread = || Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response());
        let names = names(state).await.ok_or_else(unread)?;
        let read = tokio::task::spawn_blocking(move || {
            Some(Library {
                policies: ports.settings.policies_in_force().ok()?,
                rules: ports.rules.rules().ok()?,
                applications: ports.settings.profile_applications().ok()?,
                fines: ports.settings.open_fines().ok()?,
                names,
            })
        });
        match read.await {
            Ok(Some(library)) => Ok(library),
            Ok(None) | Err(_) => Err(unread()),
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

/// The question a change answers, as its own page asks it, with where a rule holds when it
/// does not hold everywhere.
fn question(t: &I18n, names: Option<&Names>, change: &ProfileChange) -> String {
    match change {
        ProfileChange::Choice { choice, .. } => t.get(choice.0.info().question),
        ProfileChange::Rule { rule, scope, .. } => {
            let what =
                RuleKind::from_koha_name(rule).map_or_else(|| rule.clone(), |kind| label(t, kind));
            if *scope == RuleScopeKey::default() {
                return what;
            }
            match names {
                Some(names) => {
                    let [branch, category, policy] = names.scope(t, scope);
                    t.get_texts(
                        "profile-rule-at",
                        &[
                            ("rule", &what),
                            ("branch", &branch),
                            ("category", &category),
                            ("policy", &policy),
                        ],
                    )
                }
                None => t.get_with("profile-rule-somewhere", "rule", &what),
            }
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
            part: question(t, None, change),
            values: Some(sides(t, change)),
        })
        .collect()
}

/// The sentence of that line, with the reason given.
pub(crate) fn said(t: &I18n, key: &str, profile: Applied, reason: &str) -> String {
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
    names: &Names,
    (profile, answer): (Applied, &ProfileAnswer),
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
    let key = answer.change.name();
    // Who asks for a library without fines asks for the end of each one.
    let asked = profile == Applied::WithoutFines && answer.change.as_rule().is_some();
    ProfileAnswerRow {
        what: question(t, Some(names), &answer.change),
        now,
        then,
        // What the library already decided stays, unless the person marks it.
        marked: marked.map_or(!answered || asked, |marked| marked.contains(&key)),
        lacks: lacks(t, session, &answer.change),
        note,
        key,
    }
}

/// What applying `profile` changes.
fn preview(
    t: &I18n,
    session: &ActiveSession,
    names: &Names,
    (profile, found): (Applied, &[ProfileAnswer]),
    marked: Option<&BTreeSet<String>>,
) -> ProfilePreview {
    let mut groups: Vec<ProfileAnswerGroup> = Vec::new();
    let mut same = Vec::new();
    for answer in found {
        if answer.standing == Standing::Same {
            same.push(question(t, Some(names), &answer.change));
            continue;
        }
        let heading = t.get(match &answer.change {
            ProfileChange::Choice { choice, .. } => choice.0.info().group,
            ProfileChange::Rule { .. } => "tool-rules",
        });
        let row = row(t, session, names, (profile, answer), marked);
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
        file: String::new(),
        unknown: Vec::new(),
        fines: None,
    }
}

/// What the page shows besides what the library has.
#[derive(Default)]
struct Shown {
    profile: Option<Applied>,
    /// The file of another library, when that is what is looked at.
    file: String,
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

/// What `profile` proposes to the library, and the names of its file that are not known.
fn propose(
    profile: Applied,
    file: &str,
    library: &Library,
) -> Result<(Proposal, Vec<String>), FileUnread> {
    match profile {
        Applied::Kind(kind) => Ok((Proposal::of(kind), Vec::new())),
        Applied::WithoutFines => Ok((Proposal::without_fines(&library.rules), Vec::new())),
        Applied::Imported => import(file).map(|read| (read.proposal, read.unknown)),
    }
}

/// What the file of this library's choices leaves out, when it leaves something.
fn left_out(t: &I18n, library: &Library) -> Option<String> {
    let file = export(&library.policies, &library.rules);
    let count = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    (!file.texts.is_empty() || file.rules > 0).then(|| {
        t.get_numbers(
            "profile-file-left-out",
            &[
                ("texts", count(file.texts.len())),
                ("rules", count(file.rules)),
            ],
        )
    })
}

/// The fines patrons still owe, which stay owed (item 31).
fn open_fines(t: &I18n, open: OpenFines) -> String {
    if open.fines == 0 {
        t.get("profile-fines-none")
    } else {
        t.get_numbers(
            "profile-fines-open",
            &[("fines", open.fines), ("patrons", open.patrons)],
        )
    }
}

/// Draws the page.
fn page(state: &AppState, session: &ActiveSession, library: &Library, shown: Shown) -> Response {
    let t = &state.inner.i18n;
    let last = undoable(&library.applications);
    let names = &library.names;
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
                    (question(t, Some(names), change), now, then)
                })
                .collect(),
            left: (plan.left.iter())
                .map(|change| question(t, Some(names), change))
                .collect(),
        }
    });
    let looked = shown
        .profile
        .and_then(|profile| Some((profile, propose(profile, &shown.file, library).ok()?)));
    let preview = looked.map(|(profile, (proposal, unknown))| {
        let found = answers(proposal, &library.policies, &library.rules);
        ProfilePreview {
            fines: (profile == Applied::WithoutFines).then(|| open_fines(t, library.fines)),
            unknown,
            file: shown.file,
            ..preview(t, session, names, (profile, &found), shown.marked.as_ref())
        }
    });
    let (status, refused) = shown.refused.unzip();
    let body = render(&LibraryProfilePage {
        t,
        csrf: &session.csrf,
        current: current(t, library),
        undoable: last.map(|last| last.id),
        offers: LibraryProfile::ALL
            .into_iter()
            .map(Applied::Kind)
            .chain([Applied::WithoutFines])
            .map(|profile| offer(t, profile))
            .collect(),
        people: crate::library_people::offered(state, session),
        left_out: left_out(t, library),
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
    let library = match ports.read(&state).await {
        Ok(library) => library,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let shown = Shown {
        // A file comes by its own form, never by the address.
        profile: Applied::from_key(&asked.perfil).filter(|profile| *profile != Applied::Imported),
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
    profile: Option<Applied>,
    file: String,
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
            file: String::new(),
            application: None,
            read: String::new(),
            reason: String::new(),
            marked: BTreeSet::new(),
        };
        for (field, value) in fields {
            match field.as_str() {
                "csrf" => posted.csrf = value,
                "perfil" => posted.profile = Applied::from_key(&value),
                "conteudo" => posted.file = value,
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
        let (proposal, _) = propose(profile, &self.file, library)
            .map_err(|_| CirculationSettingsRefusal::NothingInProfile)?;
        let found = answers(proposal, &library.policies, &library.rules);
        if mark(&found) != self.read {
            return Err(CirculationSettingsRefusal::Stale);
        }
        Ok(CirculationSettingsCommand::ApplyProfile {
            profile,
            changes: found
                .into_iter()
                .filter(|answer| answer.standing != Standing::Same)
                .filter(|answer| self.marked.contains(&answer.change.name()))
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
    let library = match ports.read(&state).await {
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
    let library = match ports.read(state).await {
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
        file: posted.file,
        undo: posted.application.is_some(),
        marked: Some(posted.marked),
        reason: posted.reason,
        notice: None,
        refused: Some((status, refusal_text(&state.inner.i18n, refusal))),
    };
    page(state, session, &library, shown)
}

/// The token and the file of an upload; the file is `None` when it is too big or not text.
async fn sent(form: &mut Multipart) -> Option<(String, Option<String>)> {
    let mut token = String::new();
    while let Ok(Some(field)) = form.next_field().await {
        match field.name() {
            Some("csrf") => {
                token = String::from_utf8(crate::patron_sheet::bytes(field, 256).await?).ok()?;
            }
            // The page writes the token before the file.
            Some("arquivo") => {
                let file = crate::patron_sheet::bytes(field, MAX_FILE_BYTES).await;
                return Some((token, file.and_then(|file| String::from_utf8(file).ok())));
            }
            _ => {}
        }
    }
    None
}

/// `POST /equipe/admin/perfil-da-biblioteca/arquivo`: what the choices of another library
/// would change here; nothing changes yet (item 35).
async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some((token, file)) = sent(&mut form).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let library = match ports.read(&state).await {
        Ok(library) => library,
        Err(response) => return *response,
    };
    let read = file.ok_or(FileUnread::NotOne);
    let shown = match read.and_then(|file| import(&file).map(|_| file)) {
        Ok(file) => Shown {
            profile: Some(Applied::Imported),
            file,
            ..Shown::default()
        },
        Err(why) => {
            let text = state.inner.i18n.get(match why {
                FileUnread::NotOne => "profile-file-not-one",
                FileUnread::Newer => "profile-file-newer",
                FileUnread::Nothing => "profile-file-nothing",
            });
            Shown {
                refused: Some((StatusCode::UNPROCESSABLE_ENTITY, text)),
                ..Shown::default()
            }
        }
    };
    page(&state, &session, &library, shown)
}

/// `GET /equipe/admin/perfil-da-biblioteca/baixar`: the library's choices as a file
/// (item 33).
async fn download(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (_, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let library = match ports.read(&state).await {
        Ok(library) => library,
        Err(response) => return *response,
    };
    let file = export(&library.policies, &library.rules);
    (
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"elzevir-choices.json\"",
            ),
        ],
        file.json,
    )
        .into_response()
}
