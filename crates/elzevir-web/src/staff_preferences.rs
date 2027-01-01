// SPDX-License-Identifier: GPL-3.0-or-later
//! How each staff account likes its interface
//! (docs/specs/interface/account-preferences.md): the page to choose it, and what it does
//! at the sign-in and on every page. It never changes what the account may do: the first
//! screen passes its own access test at each sign-in.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::staff::StaffId;
use elzevir_app::staff_preferences::{
    Density, OpeningView, Preferences, PreferencesError, PreferencesSaved, Sound,
    StoredPreferences, sound_in_force,
};
use elzevir_domain::language::Language;
use elzevir_domain::staff_policy::FirstWeekday;
use elzevir_web_templates::StaffPreferences;
use serde::Deserialize;

use crate::patron_card::forget_zooms;
use crate::personal_nav::{name_of, offered, pinnable, screens_by_hub};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie, current_session};
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/preferencias";

/// The home, with the reason why the first screen the account chose did not open.
const HOME_INSTEAD: &str = "/equipe?inicial=1";

/// The page and its form.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PATH, get(page).post(save))
}

/// What is stored for the account; `None` without the port or when it cannot be read.
pub(crate) async fn stored(state: &AppState, staff: StaffId) -> Option<StoredPreferences> {
    let accounts = Arc::clone(state.staff_navigations.as_ref()?);
    tokio::task::spawn_blocking(move || accounts.preferences(staff))
        .await
        .ok()?
        .ok()
}

/// What a session starts with: the account's preferences, or the standard ones when they
/// cannot be read, since no preference is needed to work (item 4).
pub(crate) async fn starting(state: &AppState, staff: StaffId) -> Preferences {
    stored(state, staff).await.unwrap_or_default().preferences
}

/// Where the account goes after signing in (items 7 and 8).
pub(crate) fn first_page(state: &AppState, session: &ActiveSession) -> &'static str {
    let Some(chosen) = session.preferences.first_screen.as_deref() else {
        return "/equipe";
    };
    pinnable(chosen, |screen| (screen.allowed)(state, session))
        .map_or(HOME_INSTEAD, |screen| screen.route)
}

/// Why the first screen the account chose did not open, for the home that opened in its
/// place; `None` when it would open now, or when none was chosen.
pub(crate) fn why_home(state: &AppState, session: &ActiveSession) -> Option<String> {
    let chosen = session.preferences.first_screen.as_deref()?;
    if first_page(state, session) != HOME_INSTEAD {
        return None;
    }
    let t = &state.inner.i18n;
    let Some(screen) = pinnable(chosen, |_| true) else {
        return Some(t.get("prefs-first-gone"));
    };
    let name = t.get(screen.name_key);
    let missing: Vec<String> =
        crate::refusal::opened_by(session, |session| (screen.allowed)(state, session))
            .into_iter()
            .map(|permission| t.get(&format!("staff-permission-{}", permission.as_str())))
            .collect();
    Some(if missing.is_empty() {
        t.get_with("prefs-first-closed", "screen", &name)
    } else {
        t.get_texts(
            "prefs-first-refused",
            &[
                ("screen", &name),
                (
                    "permission",
                    &missing.join(&format!(" {} ", t.get("prefs-or"))),
                ),
            ],
        )
    })
}

/// The language the signed-in account chose; `None` for the library's (item 27). It is read
/// before any route runs, so it does not count as a request of the session.
pub(crate) fn language_of(state: &AppState, headers: &HeaderMap) -> Option<Language> {
    let id = cookie(headers, SESSION_COOKIE)?;
    state.inner.sessions.language(&id)
}

/// What the desk says by sound to the account (items 25 and 31).
pub(crate) fn sound(state: &AppState, preferences: &Preferences) -> Sound {
    let with_sounds = state.inner.desk_sounds.load(Ordering::Relaxed);
    sound_in_force(preferences.sound, with_sounds)
}

/// The day the library's calendars start the week on, for the accounts that chose nothing.
fn library_weekday(state: &AppState) -> FirstWeekday {
    let number = state.inner.first_weekday.load(Ordering::Relaxed);
    let day = FirstWeekday::ALL.get(usize::from(number)).copied();
    day.unwrap_or(FirstWeekday::Sunday)
}

/// The day the account's calendars start the week on (item 31).
pub(crate) fn first_weekday(state: &AppState, preferences: &Preferences) -> FirstWeekday {
    preferences
        .first_weekday
        .unwrap_or_else(|| library_weekday(state))
}

/// What the page's root element says for the style sheet (item 10) and for the sounds of
/// the desk (item 25), with its leading space.
pub(crate) fn root_attributes(preferences: &Preferences, sound: Sound) -> String {
    let density = match preferences.density {
        Some(Density::Compact) => r#" data-density="compact""#,
        Some(Density::Roomy) => r#" data-density="roomy""#,
        None => "",
    };
    match sound {
        Sound::Silence => density.to_owned(),
        Sound::Attention | Sound::Every => {
            format!(r#"{density} data-sound="{}""#, sound.as_str())
        }
    }
}

/// The script of the sounds, for the pages of an account that hears them.
pub(crate) const fn sound_script(sound: Sound) -> &'static str {
    match sound {
        Sound::Silence => "",
        Sound::Attention | Sound::Every => {
            r#"<script type="module" src="/static/elzevir-sound.js"></script>"#
        }
    }
}

/// `GET /equipe/preferencias`: the account's preferences, to change.
async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !offered(&state, &session) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(stored) = stored(&state, session.identity.id).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let mut form = drawn(&state, &session, &stored.preferences, stored.revision);
    let saved = pairs.iter().any(|(name, _)| name == "salvo");
    form.notice = saved.then(|| t.get("prefs-saved"));
    render(&form)
}

/// The page with `chosen`, over the revision a new saving replaces.
fn drawn<'a>(
    state: &'a AppState,
    session: &'a ActiveSession,
    chosen: &Preferences,
    revision: i64,
) -> StaffPreferences<'a> {
    let t = &state.inner.i18n;
    let first = chosen.first_screen.as_deref();
    // A stored screen that the account may not open now stays listed, so saving the rest of
    // the page does not lose it (item 8).
    let kept = first.filter(|route| {
        session.preferences.first_screen.as_deref() == Some(*route)
            && pinnable(route, |screen| (screen.allowed)(state, session)).is_none()
    });
    StaffPreferences {
        t,
        csrf: &session.csrf,
        revision,
        notice: None,
        refused: None,
        own_sign_in: crate::institutional_login::offers_own(state, session),
        kept_first: kept.map(|route| (route.to_owned(), name_of(t, route))),
        first_screen: first.unwrap_or_default().to_owned(),
        groups: screens_by_hub(state, session),
        density: chosen.density.map_or("", Density::as_str),
        opening_view: chosen.opening_view.map_or("", OpeningView::as_str),
        languages: Language::ALL
            .into_iter()
            .map(|one| (one.tag(), one.own_name(), chosen.language == Some(one)))
            .collect(),
        library_language: state.library_language().own_name(),
        sound: chosen.sound.map_or("", Sound::as_str),
        weekdays: FirstWeekday::ALL
            .into_iter()
            .map(|day| {
                let number = day.koha_name();
                let name = t.get(&format!("calendar-weekday-{number}"));
                (number, name, chosen.first_weekday == Some(day))
            })
            .collect(),
        library_weekday: t.get(&format!(
            "calendar-weekday-{}",
            library_weekday(state).koha_name()
        )),
        own_items: chosen.own_branch_items,
        library_own_items: state.inner.own_branch_items.load(Ordering::Relaxed),
        library_sounds: state.inner.desk_sounds.load(Ordering::Relaxed),
    }
}

/// The form as sent.
#[derive(Deserialize)]
struct Sent {
    csrf: String,
    /// The revision the form was drawn from.
    revisao: i64,
    #[serde(default)]
    tela: String,
    #[serde(default)]
    linhas: String,
    #[serde(default)]
    vista: String,
    #[serde(default)]
    lingua: String,
    #[serde(default)]
    som: String,
    #[serde(default)]
    semana: String,
    #[serde(default)]
    exemplares: String,
    /// Present on "Back to the standard".
    padrao: Option<String>,
}

impl Sent {
    /// The preferences sent, the screen not yet checked; refused when a field holds what the
    /// page's form never sends.
    fn preferences(&self) -> Result<Preferences, StatusCode> {
        if self.padrao.is_some() {
            return Ok(Preferences::default());
        }
        Ok(Preferences {
            first_screen: (!self.tela.is_empty()).then(|| self.tela.clone()),
            density: chosen(&self.linhas, Density::parse)?,
            opening_view: chosen(&self.vista, OpeningView::parse)?,
            language: chosen(&self.lingua, Language::from_tag)?,
            sound: chosen(&self.som, Sound::parse)?,
            first_weekday: chosen(&self.semana, FirstWeekday::from_koha)?,
            own_branch_items: chosen(&self.exemplares, crate::own_items::parse)?,
        })
    }
}

/// The value named by a list of the form, `None` for its standard line; refused when the
/// list does not offer it.
fn chosen<T>(name: &str, parse: impl Fn(&str) -> Option<T>) -> Result<Option<T>, StatusCode> {
    if name.is_empty() {
        return Ok(None);
    }
    parse(name).map(Some).ok_or(StatusCode::BAD_REQUEST)
}

/// `POST /equipe/preferencias`: stores the account's preferences, or clears them.
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(accounts) = state.staff_navigations.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let preferences = match sent.preferences() {
        Ok(preferences) => preferences,
        Err(status) => return status.into_response(),
    };
    let staff = session.identity.id;
    let t = &state.inner.i18n;
    let refused = |preferences: &Preferences, revision, message, status| {
        let mut form = drawn(&state, &session, preferences, revision);
        form.refused = Some(message);
        let mut response = render(&form);
        if response.status() == StatusCode::OK {
            *response.status_mut() = status;
        }
        response
    };
    if let Some(route) = preferences.first_screen.as_deref()
        && pinnable(route, |screen| (screen.allowed)(&state, &session)).is_none()
        && session.preferences.first_screen.as_deref() != Some(route)
    {
        return refused(
            &preferences,
            sent.revisao,
            t.get_with("prefs-first-unknown", "screen", &name_of(t, route)),
            StatusCode::UNPROCESSABLE_ENTITY,
        );
    }
    let saved = PreferencesSaved {
        staff,
        replaces: sent.revisao,
        preferences: preferences.clone(),
    };
    match tokio::task::spawn_blocking(move || accounts.save_preferences(saved)).await {
        Ok(Ok(())) => {
            state.inner.sessions.prefer(staff, &preferences);
            let mut response = Redirect::to("/equipe/preferencias?salvo=1").into_response();
            if preferences.opening_view != session.preferences.opening_view {
                forget_zooms(&mut response);
            }
            response
        }
        Ok(Err(PreferencesError::Changed)) => {
            let Some(now) = stored(&state, staff).await else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            // What was chosen stays, over the newer revision, so saving again is a choice.
            refused(
                &preferences,
                now.revision,
                t.get("prefs-changed"),
                StatusCode::CONFLICT,
            )
        }
        Ok(Err(PreferencesError::Storage(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
