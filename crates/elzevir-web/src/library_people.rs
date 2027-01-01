// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/perfil-da-biblioteca/cadastros`: creating the staff profiles and the
//! patron categories of a kind of library
//! (docs/specs/operations/library-profiles.md, items 22 to 28).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::library_people::{Starter, create, guarantee, permissions, starters};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronOutput,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, ProfileError, ProfileName, StaffProfiles};
use elzevir_data::library_profile::{LibraryProfile, NETWORK_STAFF, StarterStaff};
use elzevir_web_templates::{I18n, LibraryPeoplePage, StarterGroup, StarterRow};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of the page.
const PAGE: &str = "/equipe/admin/perfil-da-biblioteca/cadastros";

/// The page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/equipe/admin/perfil-da-biblioteca/cadastros",
        get(show).post(change),
    )
}

/// Whether the operator opens the page: who creates one of the two.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.staff_profiles.is_some() && state.patrons.is_some() && creates(session)
}

fn creates(session: &ActiveSession) -> bool {
    session.identity.can(Permission::StaffAccounts) || session.identity.can(Permission::EditPatrons)
}

/// Where the page reads from and writes to.
#[derive(Clone)]
struct Ports {
    profiles: Arc<dyn StaffProfiles>,
    patrons: Arc<dyn PatronDesk>,
}

/// The names the library already uses, without regard to case.
struct Used {
    staff: BTreeSet<String>,
    categories: BTreeSet<String>,
}

impl Used {
    fn has(&self, starter: Starter, name: &str) -> bool {
        let names = match starter {
            Starter::Staff(_) => &self.staff,
            Starter::Category(_) => &self.categories,
        };
        names.contains(&name.to_lowercase())
    }
}

/// The signed-in operator and the ports, or the answer that ends the request.
fn open(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Ports), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !creates(&session) {
        return Err(Box::new(crate::refusal::lacking(&session, creates)));
    }
    let Some((profiles, patrons)) = state.staff_profiles.clone().zip(state.patrons.clone()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, Ports { profiles, patrons }))
}

/// The name the library reads, and the one the new record gets.
fn name(t: &I18n, starter: Starter) -> String {
    match starter {
        Starter::Staff(staff) => t.get(&format!("profile-staff-{}", staff.key)),
        Starter::Category(category) => t.get(&format!("profile-category-{}", category.key)),
    }
}

/// What a staff profile brings, permission by permission; `None` for one whose modules are
/// all off, which would only sign in.
fn brings(state: &AppState, staff: &StarterStaff) -> Option<Vec<String>> {
    let t = &state.inner.i18n;
    let there: Vec<String> = permissions(staff)
        .into_iter()
        .filter(|permission| state.modules.has_permission(permission.as_str()))
        .map(|permission| t.get(&format!("staff-permission-{}", permission.as_str())))
        .collect();
    (there.len() > 1 || permissions(staff).len() == 1).then_some(there)
}

/// The permissions of a profile a person should give knowingly.
fn risk(t: &I18n, staff: &StarterStaff) -> Option<String> {
    let given = permissions(staff);
    let names: Vec<String> = Permission::GIVEN_KNOWINGLY
        .into_iter()
        .chain([Permission::StaffAccounts])
        .filter(|permission| given.contains(permission))
        .map(|permission| t.get(&format!("staff-permission-{}", permission.as_str())))
        .collect();
    (!names.is_empty()).then(|| t.get_with("profile-people-risk", "permissions", &names.join("; ")))
}

fn row(
    state: &AppState,
    session: &ActiveSession,
    used: &Used,
    starter: Starter,
    marked: Option<&BTreeSet<String>>,
) -> Option<StarterRow> {
    let t = &state.inner.i18n;
    let label = name(t, starter);
    let (about, brings, risk) = match starter {
        Starter::Staff(staff) => (
            t.get(&format!("profile-staff-{}-about", staff.key)),
            brings(state, staff)?,
            risk(t, staff),
        ),
        Starter::Category(category) => {
            let mut about = t.get_numbers(
                "profile-people-months",
                &[("months", category.months.into())],
            );
            for key in guarantors(category) {
                about.push(' ');
                about += &t.get(key);
            }
            (about, Vec::new(), None)
        }
    };
    let there = used.has(starter, &label);
    let key = starter.name();
    Some(StarterRow {
        // The person chooses each: nothing is created because it was left marked.
        marked: !there && marked.is_some_and(|marked| marked.contains(&key)),
        lacks: (!session.identity.can(starter.needs())).then(|| {
            t.get_with(
                "profile-lacks",
                "permission",
                &t.get(&format!("staff-permission-{}", starter.needs().as_str())),
            )
        }),
        // An id holds no colon in a selector.
        id: key.replace(':', "-"),
        key,
        name: label,
        about,
        brings,
        risk,
        there,
    })
}

/// What the category says of guarantors, by message.
fn guarantors(category: &elzevir_data::library_profile::StarterCategory) -> Vec<&'static str> {
    use elzevir_data::library_profile::StarterGuarantors as Rule;
    let has = match category.guarantors {
        Rule::Never => None,
        Rule::Allowed => Some("profile-people-guarantors-allowed"),
        Rule::Required => Some("profile-people-guarantors-required"),
    };
    let is = category
        .may_guarantee
        .then_some("profile-people-may-guarantee");
    has.into_iter().chain(is).collect()
}

/// What the page shows besides what the library has.
#[derive(Default)]
struct Shown {
    marked: Option<BTreeSet<String>>,
    created: bool,
    refused: Option<(StatusCode, String)>,
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    ports: &Ports,
    profile: LibraryProfile,
    shown: Shown,
) -> Response {
    let reading = ports.clone();
    let read = tokio::task::spawn_blocking(move || {
        let lower = |name: String| name.to_lowercase();
        Some(Used {
            staff: (reading.profiles.profiles().ok()?.into_iter())
                .map(|profile| lower(profile.name))
                .collect(),
            categories: (reading.patrons.categories().ok()?.into_iter())
                .map(|category| lower(category.name))
                .collect(),
        })
    });
    let Ok(Some(used)) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let group = |heading: &str, starters: Vec<Starter>| StarterGroup {
        heading: t.get(heading),
        rows: starters
            .into_iter()
            .filter_map(|starter| row(state, session, &used, starter, shown.marked.as_ref()))
            .collect(),
    };
    let info = profile.info();
    let groups = vec![
        group(
            "profile-people-staff",
            info.staff.iter().map(Starter::Staff).collect(),
        ),
        group(
            "profile-people-network",
            NETWORK_STAFF.iter().map(Starter::Staff).collect(),
        ),
        group(
            "profile-people-categories",
            info.categories.iter().map(Starter::Category).collect(),
        ),
    ];
    let (status, refused) = shown.refused.unzip();
    let body = render(&LibraryPeoplePage {
        t,
        csrf: &session.csrf,
        profile: info.key,
        name: t.get(&format!("profile-{}", info.key)),
        others: LibraryProfile::ALL
            .into_iter()
            .filter(|other| *other != profile)
            .map(|other| {
                let key = other.info().key;
                (key, t.get(&format!("profile-{key}")))
            })
            .collect(),
        groups,
        policy: session.identity.can(Permission::CirculationPolicy),
        staff: session.identity.can(Permission::StaffAccounts),
        patrons: session.identity.can(Permission::EditPatrons),
        notice: shown.created.then(|| t.get("profile-people-created")),
        refused,
    });
    (status.unwrap_or(StatusCode::OK), body).into_response()
}

/// What the address asks for.
#[derive(Deserialize)]
struct Asked {
    /// The kind of library; the first one without it.
    #[serde(default)]
    perfil: String,
    /// What was just done.
    #[serde(default)]
    feito: String,
}

/// `GET /equipe/admin/perfil-da-biblioteca/cadastros`: what a kind of library may create.
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let profile = LibraryProfile::from_key(&asked.perfil).unwrap_or(LibraryProfile::ALL[0]);
    let shown = Shown {
        created: asked.feito == "criados",
        ..Shown::default()
    };
    page(&state, &session, &ports, profile, shown).await
}

/// The form as sent: the marked names repeat one field.
fn posted(fields: Vec<(String, String)>) -> (String, Option<LibraryProfile>, BTreeSet<String>) {
    let (mut csrf, mut profile, mut marked) = (String::new(), None, BTreeSet::new());
    for (field, value) in fields {
        match field.as_str() {
            "csrf" => csrf = value,
            "perfil" => profile = LibraryProfile::from_key(&value),
            "criar" => {
                marked.insert(value);
            }
            _ => {}
        }
    }
    (csrf, profile, marked)
}

/// Why one was not created.
enum Failed {
    /// Its own page would refuse it too, for this reason.
    Refused(String),
    /// Storage failed.
    Unavailable,
}

/// Creates one, by the commands of its own page.
fn write(ports: &Ports, t: &I18n, actor: StaffId, starter: Starter) -> Result<(), Failed> {
    let label = name(t, starter);
    match starter {
        Starter::Staff(staff) => {
            let name = ProfileName::new(&label).map_err(|_| Failed::Unavailable)?;
            let command = ProfileCommand::Save {
                profile: None,
                name,
                permissions: permissions(staff),
                read: None,
                second_factor: None,
            };
            match ports.profiles.change(actor, command) {
                Ok(_) => Ok(()),
                Err(ProfileError::Refused(refusal)) => Err(Failed::Refused(
                    crate::staff_profiles::refusal_text(t, &refusal),
                )),
                Err(ProfileError::Busy | ProfileError::Unavailable(_)) => Err(Failed::Unavailable),
            }
        }
        Starter::Category(category) => {
            let apply = |change: CategoryChange| {
                let command = PatronCommand::ChangeCategory(change);
                ports
                    .patrons
                    .apply(actor, command)
                    .map_err(|error| match error {
                        PatronDeskError::Refused(refusal) => {
                            Failed::Refused(t.get(refusal.message_key()))
                        }
                        _ => Failed::Unavailable,
                    })
            };
            let PatronOutput::CategoryChanged(Some(id)) = apply(create(category, label))? else {
                return Err(Failed::Unavailable);
            };
            if let Some(change) = guarantee(category, id) {
                apply(change)?;
            }
            Ok(())
        }
    }
}

/// `POST /equipe/admin/perfil-da-biblioteca/cadastros`: creates what is marked, in the
/// order of the page, and stops at the first refusal; what was created before it stays.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (csrf, profile, marked) = posted(fields);
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(profile) = profile else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let chosen: Vec<Starter> = starters(profile)
        .filter(|starter| marked.contains(&starter.name()))
        .collect();
    if let Some(missing) = chosen
        .iter()
        .map(|starter| starter.needs())
        .find(|needed| !session.identity.can(*needed))
    {
        return crate::refusal::lacks(&[missing]);
    }
    if chosen.is_empty() {
        let text = state.inner.i18n.get("profile-people-nothing");
        let shown = Shown {
            refused: Some((StatusCode::UNPROCESSABLE_ENTITY, text)),
            ..Shown::default()
        };
        return page(&state, &session, &ports, profile, shown).await;
    }
    let (writer, writing, actor) = (ports.clone(), state.clone(), session.identity.id);
    let outcome = tokio::task::spawn_blocking(move || {
        let t = &writing.inner.i18n;
        chosen.into_iter().try_for_each(|starter| {
            write(&writer, t, actor, starter).map_err(|failed| (name(t, starter), failed))
        })
    })
    .await;
    match outcome {
        Ok(Ok(())) => {
            let key = profile.info().key;
            Redirect::to(&format!("{PAGE}?perfil={key}&feito=criados")).into_response()
        }
        Ok(Err((stopped, Failed::Refused(why)))) => {
            let text = state.inner.i18n.get_texts(
                "profile-people-stopped",
                &[("name", &stopped), ("why", &why)],
            );
            let shown = Shown {
                marked: Some(marked),
                refused: Some((StatusCode::CONFLICT, text)),
                ..Shown::default()
            };
            page(&state, &session, &ports, profile, shown).await
        }
        Ok(Err((_, Failed::Unavailable))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
