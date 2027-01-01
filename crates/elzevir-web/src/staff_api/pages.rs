// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/contas-de-sistema`: the accounts of other systems, their keys, and what they
//! called (docs/specs/operations/staff-api.md, sections 1, 2 and 5).
//!
//! Koha: `members/apikeys.pl`, where the keys belong to a patron.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse as _, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::catalog::Named;
use elzevir_app::password_recovery::key_hash;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileError, ProfileId, Reach, StaffProfile, StaffProfiles,
};
use elzevir_app::system_accounts::{
    CALLS_PER_PAGE, CallLine, Calls, KeyLife, MOST_KEYS, NewKey, SystemAccount,
    SystemAccountCommand, SystemAccountError, SystemAccountRefusal, SystemAccounts, SystemKey,
};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    BranchBox, DeskOption, I18n, KeyLifeOption, NewSystemAccountPage, Notice, SystemAccountPage,
    SystemAccountRow, SystemAccountsPage, SystemAddress, SystemCallRow, SystemCallsView,
    SystemKeyMade, SystemKeyRow, SystemReach,
};
use jiff::Zoned;
use jiff::civil::Date;
use serde::Deserialize;

use super::OPERATIONS;
use super::form::{Action, Asked, Problem, Typed};
use super::gate::Needs;
use crate::after_post::{self, Kept};
use crate::circulation::{ok, refused};
use crate::security::{random_token, tokens_match};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The address of the list.
pub(crate) const LIST: &str = "/equipe/admin/contas-de-sistema";
/// The address of a new one.
const NEW: &str = "/equipe/admin/contas-de-sistema/nova";
/// Most pages of calls asked for.
const MAX_PAGE: usize = 100_000;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/admin/contas-de-sistema", get(list))
        .route(
            "/equipe/admin/contas-de-sistema/nova",
            get(new).post(create),
        )
        .route(
            "/equipe/admin/contas-de-sistema/{account}",
            get(show).post(change),
        )
}

/// The page of an account.
pub(crate) fn page_of(account: StaffId) -> String {
    format!("{LIST}/{}", account.0)
}

/// Whether the operator keeps the accounts of other systems.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.staff_api().is_some() && session.identity.can(Permission::StaffAccounts)
}

/// How many keys end within the month, for the page of the server's health (item 6).
pub(crate) async fn ending_keys(state: &AppState) -> Option<u64> {
    let accounts = Arc::clone(&state.modules.staff_api()?.accounts);
    let today = crate::patrons::today(state);
    let read = tokio::task::spawn_blocking(move || accounts.accounts(today)).await;
    let ending = read
        .ok()?
        .ok()?
        .iter()
        .filter(|account| account.active)
        .flat_map(|account| &account.keys)
        .filter(|key| key.ends_soon(today))
        .count();
    u64::try_from(ending).ok()
}

/// What the page works with.
struct Opened {
    session: ActiveSession,
    accounts: Arc<dyn SystemAccounts>,
    profiles: Arc<dyn StaffProfiles>,
}

fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let (session, profiles) = crate::staff_profiles::open(state, headers)?;
    let Some(api) = state.modules.staff_api() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok(Opened {
        session,
        accounts: Arc::clone(&api.accounts),
        profiles,
    })
}

fn unavailable() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

/// Reads or writes away from the async threads.
async fn away<T, E>(
    what: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<Result<T, E>, Box<Response>>
where
    T: Send + 'static,
    E: Send + 'static,
{
    tokio::task::spawn_blocking(what)
        .await
        .map_err(|_| Box::new(unavailable()))
}

async fn read(opened: &Opened, today: Date) -> Result<Vec<SystemAccount>, Box<Response>> {
    let accounts = Arc::clone(&opened.accounts);
    away(move || accounts.accounts(today))
        .await?
        .map_err(|_| Box::new(unavailable()))
}

async fn profiles(opened: &Opened) -> Result<Vec<StaffProfile>, Box<Response>> {
    let profiles = Arc::clone(&opened.profiles);
    away(move || profiles.profiles())
        .await?
        .map_err(|_| Box::new(unavailable()))
}

async fn branches(state: &AppState) -> Result<Vec<Named<BranchId>>, Box<Response>> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let codes = away(move || catalog.codes()).await?;
    codes
        .map(|codes| codes.branches)
        .map_err(|_| Box::new(unavailable()))
}

/// Where the other systems call, when the library declared the address of the server.
fn address(state: &AppState) -> SystemAddress {
    let address = (state.inner.config.staff_address.as_deref())
        .map(|address| format!("{}{}", address.trim_end_matches('/'), super::PREFIX));
    SystemAddress {
        in_the_open: address
            .as_deref()
            .is_some_and(|address| !address.starts_with("https://")),
        address,
    }
}

fn options(profiles: &[StaffProfile], chosen: Option<ProfileId>) -> Vec<DeskOption> {
    profiles
        .iter()
        .map(|profile| DeskOption {
            id: profile.id.0,
            name: profile.name.clone(),
            selected: chosen == Some(profile.id),
        })
        .collect()
}

fn reach_view(reach: Option<&Reach>, branches: &[Named<BranchId>]) -> SystemReach {
    let ticked =
        |branch: BranchId| matches!(reach, Some(Reach::Only(only)) if only.contains(&branch));
    SystemReach {
        chosen: match reach {
            None => "",
            Some(Reach::Everywhere) => "everywhere",
            Some(Reach::Only(_)) => "only",
        },
        branches: branches
            .iter()
            .map(|branch| BranchBox {
                id: branch.id.0,
                name: branch.name.clone(),
                ticked: ticked(branch.id),
            })
            .collect(),
    }
}

/// How the list opens.
#[derive(Debug, Default, Deserialize)]
struct ListParams {
    /// `sumiu` when an account was not there.
    #[serde(default)]
    feito: String,
}

/// `GET /equipe/admin/contas-de-sistema`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let now = crate::patrons::now(&state);
    let accounts = match read(&opened, now.date()).await {
        Ok(accounts) => accounts,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let count = u64::try_from(accounts.len()).unwrap_or(u64::MAX);
    render(&SystemAccountsPage {
        t,
        csrf: &opened.session.csrf,
        notice: (params.feito == "sumiu").then(|| refused(t.get("system-account-gone"))),
        total: t.get_numbers("system-accounts-total", &[("count", count)]),
        new: NEW.to_owned(),
        address: address(&state),
        rows: accounts.iter().map(|one| row(t, one, &now)).collect(),
    })
}

fn row(t: &I18n, account: &SystemAccount, now: &Zoned) -> SystemAccountRow {
    let ending = account.keys.iter().any(|key| key.ends_soon(now.date()));
    let last = account.keys.iter().filter_map(|key| key.last_used).max();
    let first_end = account.keys.iter().map(|key| key.until).min();
    SystemAccountRow {
        url: page_of(account.id),
        name: account.login.clone(),
        purpose: account.described.purpose.as_str().to_owned(),
        profile: (account.profile.as_ref())
            .map_or_else(|| t.get("staff-profiles-own"), |(_, name)| name.clone()),
        standing: t.get(if account.active {
            "system-account-active"
        } else {
            "system-account-inactive"
        }),
        keys: first_end.map_or_else(
            || t.get("system-keys-none"),
            |end| t.get_with("system-keys-until", "day", &crate::patrons::shown(t, end)),
        ),
        warned: account.active && (ending || account.keys.is_empty()),
        last_used: last.map_or_else(
            || t.get("system-key-never-used"),
            |at| crate::tasks::moment(t, at, now),
        ),
    }
}

/// `GET /equipe/admin/contas-de-sistema/nova`.
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match new_page(&state, &opened, &Typed::default(), None).await {
        Ok(response) | Err(response) => *response,
    }
}

async fn new_page(
    state: &AppState,
    opened: &Opened,
    typed: &Typed,
    refused: Option<String>,
) -> Result<Box<Response>, Box<Response>> {
    let (profiles, branches) = (profiles(opened).await?, branches(state).await?);
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let page = render(&NewSystemAccountPage {
        t: &state.inner.i18n,
        csrf: &opened.session.csrf,
        list: LIST,
        url: NEW.to_owned(),
        refused,
        form: typed.view(),
        profiles: options(&profiles, typed.profile),
        reach: reach_view(typed.reach().as_ref(), &branches),
    });
    Ok(Box::new((status, page).into_response()))
}

/// `POST /equipe/admin/contas-de-sistema/nova` (item 3).
async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(mut typed) = Typed::read(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&opened.session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let problem = match typed.open_command() {
        Ok(command) => match send(&opened, command).await {
            Ok(Ok(staff)) => {
                let kept = Kept::Notices(vec![ok(state.inner.i18n.get("system-account-created"))]);
                return go(&state, &headers, &opened.session, staff, kept);
            }
            Ok(Err(refusal)) => Problem::Refused(refusal),
            Err(response) => return *response,
        },
        Err(problem) => problem,
    };
    let text = typed.refuse(&state.inner.i18n, problem);
    match new_page(&state, &opened, &typed, Some(text)).await {
        Ok(response) | Err(response) => *response,
    }
}

/// Leaves `kept` for the page of `staff` and goes there.
fn go(
    state: &AppState,
    headers: &HeaderMap,
    session: &ActiveSession,
    staff: StaffId,
    kept: Kept,
) -> Response {
    let page = page_of(staff);
    // The session may end meanwhile; what was done stays done, and the page asks to sign in.
    after_post::see_other(state, (headers, session), (&page, &page), kept)
        .unwrap_or_else(|_| Redirect::to(&page).into_response())
}

async fn send(
    opened: &Opened,
    command: SystemAccountCommand,
) -> Result<Result<StaffId, SystemAccountRefusal>, Box<Response>> {
    let (accounts, actor) = (Arc::clone(&opened.accounts), opened.session.identity.id);
    match away(move || accounts.change(actor, command)).await? {
        Ok(staff) => Ok(Ok(staff)),
        Err(SystemAccountError::Refused(refusal)) => Ok(Err(refusal)),
        Err(SystemAccountError::Busy | SystemAccountError::Unavailable(_)) => {
            Err(Box::new(unavailable()))
        }
    }
}

/// The same for what changes as in any account.
async fn send_profile(
    opened: &Opened,
    staff: StaffId,
    command: ProfileCommand,
) -> Result<Result<StaffId, SystemAccountRefusal>, Box<Response>> {
    let (profiles, actor) = (Arc::clone(&opened.profiles), opened.session.identity.id);
    match away(move || profiles.change(actor, command)).await? {
        Ok(_) => Ok(Ok(staff)),
        Err(ProfileError::Refused(refusal)) => Ok(Err(refusal.into())),
        Err(ProfileError::Busy | ProfileError::Unavailable(_)) => Err(Box::new(unavailable())),
    }
}

/// How the page of an account opens.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Shown {
    pagina: Option<usize>,
    /// `recusadas` for only those.
    chamadas: String,
}

/// What the page says besides the account.
#[derive(Default)]
struct Said {
    notice: Option<Notice>,
    made: Option<SystemKeyMade>,
    /// What was typed and refused.
    typed: Option<Typed>,
    status: Option<StatusCode>,
}

/// `GET /equipe/admin/contas-de-sistema/{account}`.
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(account): Path<i64>,
    Query(shown): Query<Shown>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let staff = StaffId(account);
    let mut said = Said::default();
    match after_post::take(&state, &headers, &opened.session, &page_of(staff)) {
        Some(Kept::Notices(notices)) => said.notice = notices.into_iter().next(),
        Some(Kept::SystemKey(identifier, secret)) => {
            said.made = Some(SystemKeyMade { identifier, secret });
        }
        _ => {}
    }
    match page(&state, &opened, staff, &shown, said).await {
        Ok(response) | Err(response) => *response,
    }
}

fn gone() -> Response {
    Redirect::to(&format!("{LIST}?feito=sumiu")).into_response()
}

async fn page(
    state: &AppState,
    opened: &Opened,
    staff: StaffId,
    shown: &Shown,
    said: Said,
) -> Result<Box<Response>, Box<Response>> {
    let now = crate::patrons::now(state);
    let mut accounts = read(opened, now.date()).await?.into_iter();
    let Some(account) = accounts.find(|account| account.id == staff) else {
        return Err(Box::new(gone()));
    };
    let (profiles, branches) = (profiles(opened).await?, branches(state).await?);
    let at = shown.pagina.unwrap_or(1).clamp(1, MAX_PAGE);
    let only_refused = shown.chamadas == "recusadas";
    let reader = Arc::clone(&opened.accounts);
    let calls = away(move || reader.calls(staff, only_refused, at))
        .await?
        .map_err(|_| Box::new(unavailable()))?;
    let t = &state.inner.i18n;
    let typed = said.typed.unwrap_or_else(|| Typed::of(&account));
    let mut response = render(&SystemAccountPage {
        t,
        csrf: &opened.session.csrf,
        list: LIST,
        url: page_of(staff),
        history: format!("/equipe/admin/perfis/contas/{}/historico", staff.0),
        name: account.login.clone(),
        active: account.active,
        notice: said.notice,
        made: said.made,
        keys: (account.keys.iter())
            .map(|key| key_row(t, key, &now))
            .collect(),
        another_key: account.active && account.keys.len() < MOST_KEYS,
        lives: KeyLife::ALL
            .into_iter()
            .map(|life| KeyLifeOption {
                value: life.as_str(),
                name: t.get(&format!("system-key-life-{}", life.as_str())),
                selected: life == KeyLife::default(),
            })
            .collect(),
        address: address(state),
        allowed: allowed(t, &account.permissions),
        profiles: options(&profiles, account.profile.as_ref().map(|(id, _)| *id)),
        reach: reach_view(Some(&account.reach), &branches),
        form: typed.view(),
        calls: calls_view(t, (&calls, at, only_refused), staff, &now),
    });
    if let Some(status) = said.status.filter(|_| response.status().is_success()) {
        *response.status_mut() = status;
    }
    // The page may hold the secret of a key.
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok(Box::new(response))
}

/// The permissions of the account that have an effect in the API, by name (item 4).
fn allowed(t: &I18n, granted: &BTreeSet<Permission>) -> Vec<String> {
    let used: BTreeSet<Permission> = OPERATIONS
        .iter()
        .filter_map(|operation| match operation.needs {
            Needs::Permission(permission) => Some(permission),
            Needs::Nothing | Needs::Key | Needs::Account => None,
        })
        .filter(|permission| granted.contains(permission))
        .collect();
    used.iter()
        .map(|permission| t.get(&format!("staff-permission-{}", permission.as_str())))
        .collect()
}

fn key_row(t: &I18n, key: &SystemKey, now: &Zoned) -> SystemKeyRow {
    let day = |day: Date| crate::patrons::shown(t, day);
    let used = key.last_used.map_or_else(
        || t.get("system-key-never-used"),
        |at| {
            t.get_with(
                "system-key-last-used",
                "when",
                &crate::tasks::moment(t, at, now),
            )
        },
    );
    SystemKeyRow {
        identifier: key.identifier.clone(),
        dates: format!(
            "{} {used}",
            t.get_texts(
                "system-key-dates",
                &[("made", &day(key.made_on)), ("until", &day(key.until))],
            )
        ),
        warning: (key.ends_soon(now.date())).then(|| t.get("system-key-ends-soon")),
    }
}

fn calls_view(
    t: &I18n,
    (calls, at, only_refused): (&Calls, usize, bool),
    staff: StaffId,
    now: &Zoned,
) -> SystemCallsView {
    let page = page_of(staff);
    let filter = if only_refused {
        "&chamadas=recusadas"
    } else {
        ""
    };
    let link = |number: usize| format!("{page}?pagina={number}{filter}#chamadas");
    let seen = u64::try_from(at.saturating_mul(CALLS_PER_PAGE)).unwrap_or(u64::MAX);
    SystemCallsView {
        total: t.get_numbers(
            if only_refused {
                "system-calls-refused-total"
            } else {
                "system-calls-total"
            },
            &[("count", calls.total)],
        ),
        only_refused,
        all: format!("{page}#chamadas"),
        refused: format!("{page}?chamadas=recusadas#chamadas"),
        rows: calls
            .lines
            .iter()
            .map(|line| call_row(t, line, now))
            .collect(),
        previous: (at > 1).then(|| link(at - 1)),
        next: (calls.total > seen).then(|| link(at + 1)),
    }
}

fn call_row(t: &I18n, line: &CallLine, now: &Zoned) -> SystemCallRow {
    let call = &line.call;
    let refused = call.status >= 400;
    let mut answer = t.get_numbers(
        if refused {
            "system-call-no"
        } else {
            "system-call-yes"
        },
        &[("status", call.status.into())],
    );
    if call.busy_before > 0 {
        answer.push(' ');
        answer.push_str(&t.get_numbers(
            "system-call-busy-before",
            &[("count", call.busy_before.into())],
        ));
    }
    SystemCallRow {
        at: crate::tasks::moment(t, call.at, now),
        operation: format!("{} {}", call.method, call.path),
        answer,
        refused,
        origin: call
            .origin
            .map_or_else(|| t.get("system-call-unknown"), |origin| origin.to_string()),
        key: (line.key.clone()).unwrap_or_else(|| t.get("system-call-unknown")),
        took: t.get_numbers("system-call-ms", &[("ms", call.took_ms.into())]),
    }
}

/// `POST /equipe/admin/contas-de-sistema/{account}`.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(account): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(asked) = Asked::read(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&opened.session.csrf, &asked.typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match changed(&state, &headers, &opened, StaffId(account), asked).await {
        Ok(response) | Err(response) => *response,
    }
}

async fn changed(
    state: &AppState,
    headers: &HeaderMap,
    opened: &Opened,
    staff: StaffId,
    asked: Asked,
) -> Result<Box<Response>, Box<Response>> {
    // The pages of a person's account are others: nothing of theirs changes here.
    let today = crate::patrons::today(state);
    if !(read(opened, today).await?.iter()).any(|account| account.id == staff) {
        return Err(Box::new(gone()));
    }
    let Asked { action, mut typed } = asked;
    let done = |key: &str| Kept::Notices(vec![ok(state.inner.i18n.get(key))]);
    let (outcome, kept) = match action {
        Action::Describe => match typed.described() {
            Ok(described) => {
                let command = SystemAccountCommand::Describe {
                    staff,
                    row_version: typed.row_version,
                    described,
                };
                let outcome = send(opened, command).await?;
                (
                    outcome.map_err(Problem::Refused),
                    done("system-account-saved"),
                )
            }
            Err(problem) => (Err(problem), done("system-account-saved")),
        },
        Action::NewKey(life) => {
            let (Ok(identifier), Ok(secret)) = (random_token(), random_token()) else {
                return Err(Box::new(unavailable()));
            };
            let identifier: String = identifier.chars().take(16).collect();
            let key = NewKey {
                identifier: format!("elz-{identifier}"),
                secret_hash: key_hash(&secret),
                made_on: today,
                until: life.until(today),
            };
            let kept = Kept::SystemKey(key.identifier.clone(), secret);
            let outcome = send(opened, SystemAccountCommand::AddKey { staff, key }).await?;
            (outcome.map_err(Problem::Refused), kept)
        }
        Action::EndKey(identifier) => {
            let outcome = send(opened, SystemAccountCommand::EndKey { staff, identifier }).await?;
            (outcome.map_err(Problem::Refused), done("system-key-ended"))
        }
        Action::Profile(profile) => {
            let command = ProfileCommand::Give { staff, profile };
            let outcome = send_profile(opened, staff, command).await?;
            (
                outcome.map_err(Problem::Refused),
                done("system-account-saved"),
            )
        }
        Action::Reach(reach) => {
            let command = ProfileCommand::SetReach { staff, reach };
            let outcome = send_profile(opened, staff, command).await?;
            (outcome.map_err(Problem::Refused), done("staff-reach-saved"))
        }
        Action::SetActive(active) => {
            let command = ProfileCommand::SetActive { staff, active };
            let outcome = send_profile(opened, staff, command).await?;
            (
                outcome.map_err(Problem::Refused),
                done("system-account-saved"),
            )
        }
    };
    let Err(problem) = outcome else {
        return Ok(Box::new(go(state, headers, &opened.session, staff, kept)));
    };
    let status = problem.status();
    let text = typed.refuse(&state.inner.i18n, problem);
    let said = Said {
        notice: Some(refused(text)),
        made: None,
        typed: typed.of_description.then_some(typed),
        status: Some(status),
    };
    page(state, opened, staff, &Shown::default(), said).await
}
