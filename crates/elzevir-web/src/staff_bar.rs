// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff header (interface §22): the header drawn into every staff screen from the
//! registry of staff screens (`data/elzevir/staff-screens.json`, item 5), and the search
//! dispatch behind it.
//!
//! Features from later roadmaps join the registry once their screens exist; until then they
//! have no entry, so nothing on the page points to a screen that is not there.

use askama::Template;
use axum::body::{Body, HttpBody};
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::advanced_search::RowField;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    AiButton, BarKey, BarLink, BarPin, BarScope, BarSearch, I18n, ScopeKind, StaffBar,
};
use jiff::Zoned;

use crate::catalog::CatalogParams;
use crate::facets;
use crate::generated::staff_screens::{
    HUBS, KEYS, MODULES, NEW_ENTRIES, SCOPES, SCREEN_KEYS, SCREENS,
};
use crate::personal_nav::Personal;
use crate::return_when::ReturnChoice;
use crate::screens::{HubEntry, LinkEntry, ScopeEntry, Screen};
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The catalog's scope, whose bar carries the advanced search's other rows and filters.
const CATALOG_SCOPE: &str = "acervo";

/// The Patrons scope, whose letter goes back to a service in progress.
const PATRONS_SCOPE: &str = "leitores";

/// The repository's scope: the catalog listing kept to Instances with a deposit
/// (docs/specs/repository/deposit.md, stage 5, item 15).
const REPOSITORY_SCOPE: &str = "repositorios";

pub(crate) fn any_staff(_: &AppState, _: &ActiveSession) -> bool {
    true
}

pub(crate) fn has_reports(state: &AppState, _: &ActiveSession) -> bool {
    state.reports.is_some()
}

pub(crate) fn sees_patrons(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some()
        && (session.identity.can(Permission::OperateDesk)
            || session.identity.can(Permission::SeePatrons))
}

pub(crate) fn circulates(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some()
        && state.loans.is_some()
        && session.identity.can(Permission::OperateDesk)
}

/// Whether the operator does the back office of circulation (staff-profiles.md, item 41).
pub(crate) fn backs_circulation(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some()
        && state.loans.is_some()
        && session.identity.can(Permission::CirculationBackOffice)
}

/// Whether the operator restricts patrons, at the desk (suspension.md, item 22).
pub(crate) fn restricts(state: &AppState, session: &ActiveSession) -> bool {
    circulates(state, session) && session.identity.can(Permission::ManageRestrictions)
}

/// Whether the operator posts manual charges and credits, at the desk (account.md, item 38).
pub(crate) fn charges(state: &AppState, session: &ActiveSession) -> bool {
    circulates(state, session) && session.identity.can(Permission::ManualCharges)
}

/// Whether the operator discounts charges, at the desk (account.md, item 45).
pub(crate) fn discounts(state: &AppState, session: &ActiveSession) -> bool {
    circulates(state, session) && session.identity.can(Permission::Discount)
}

/// Whether the operator gives back what was paid of a charge, at the desk (account.md, item
/// 46).
pub(crate) fn refunds(state: &AppState, session: &ActiveSession) -> bool {
    circulates(state, session) && session.identity.can(Permission::Refund)
}

pub(crate) fn waits_holds(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some()
        && state.loans.is_some()
        && crate::waiting_holds::sees_waiting_holds(session)
}

/// Whether the operator may move a hold in the queue of its title, on a page the holds
/// permission opens (docs/specs/circulation/holds.md, item 59).
pub(crate) fn reorders_holds(state: &AppState, session: &ActiveSession) -> bool {
    waits_holds(state, session) && session.identity.can(Permission::ReorderHolds)
}

pub(crate) fn catalogues(_: &AppState, session: &ActiveSession) -> bool {
    session.identity.can(Permission::Cataloguing)
}

/// Who changes Items in batches: with cataloguing, or only some of their fields.
pub(crate) fn changes_item_lists(_: &AppState, session: &ActiveSession) -> bool {
    elzevir_app::item_list::may_change_lists(&session.identity.permissions)
}

pub(crate) fn repository_staff(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.repository_desk().is_some() && catalogues(state, session)
}

pub(crate) fn imports(state: &AppState, session: &ActiveSession) -> bool {
    state.imports.is_some() && session.identity.can(Permission::Cataloguing)
}

pub(crate) fn patron_imports(state: &AppState, session: &ActiveSession) -> bool {
    state.imports.is_some() && session.identity.can(Permission::EditPatrons)
}

pub(crate) fn manages_staff(_: &AppState, session: &ActiveSession) -> bool {
    session.identity.can(Permission::StaffAccounts)
}

pub(crate) fn writes_contents(state: &AppState, session: &ActiveSession) -> bool {
    state.contents.is_some() && session.identity.can(Permission::NewsAndPages)
}

/// Whether the operator may work the purchase suggestions (suggestions.md, item 23).
pub(crate) fn works_suggestions(state: &AppState, session: &ActiveSession) -> bool {
    state.suggestions.is_some() && session.identity.can(Permission::PurchaseSuggestions)
}

/// Whether the operator sees what the installation did, such as the Koha switch report
/// (docs/specs/operations/staff-profiles.md, item 43d).
pub(crate) fn runs_system(_: &AppState, session: &ActiveSession) -> bool {
    session.identity.can(Permission::System)
}

/// Whether the operator may change the calendar (item 43d).
pub(crate) fn sets_calendar(state: &AppState, session: &ActiveSession) -> bool {
    state.calendar.is_some() && session.identity.can(Permission::CirculationPolicy)
}

/// Whether the operator may change some circulation rule: those that charge or suspend are
/// the policy of money and patron blocks (item 43d).
pub(crate) fn sets_rules(state: &AppState, session: &ActiveSession) -> bool {
    state.rules.is_some() && sets_policy(session)
}

/// The permissions that open the page of the choices: each choice needs its own.
pub(crate) const CHOICES: [Permission; 5] = [
    Permission::CirculationPolicy,
    Permission::MoneyPolicy,
    Permission::System,
    Permission::PrivacyPolicy,
    Permission::CatalogPolicy,
];

/// Whether the operator may change the circulation policy or the one of money and patron
/// blocks, which share the pages of the rules.
pub(crate) fn sets_policy(session: &ActiveSession) -> bool {
    POLICIES.iter().any(|policy| session.identity.can(*policy))
}

/// The two permissions that [`sets_policy`] takes, either of which opens those pages.
pub(crate) const POLICIES: [Permission; 2] =
    [Permission::CirculationPolicy, Permission::MoneyPolicy];

/// Why this account cannot change what needs `permission`, for a field of a page it may
/// otherwise use; `None` when it can (docs/specs/operations/staff-profiles.md, item 43d).
pub(crate) fn locked(t: &I18n, session: &ActiveSession, permission: Permission) -> Option<String> {
    (!session.identity.can(permission)).then(|| {
        t.get_with(
            "policy-locked",
            "permission",
            &t.get(&format!("staff-permission-{}", permission.as_str())),
        )
    })
}

/// Whether the operator may change the notices (item 43d).
pub(crate) fn sets_notices(state: &AppState, session: &ActiveSession) -> bool {
    state.rules.is_some() && session.identity.can(Permission::NoticesPolicy)
}

/// Whether the Administration page has anything for this operator (§22 items 17 and 19).
pub(crate) fn opens_administration(state: &AppState, session: &ActiveSession) -> bool {
    crate::hub_pages::opens("administration", state, session)
}

pub(crate) fn creates_subscriptions(state: &AppState, session: &ActiveSession) -> bool {
    state.subscriptions.is_some()
        && state.serials.is_some()
        && session.identity.can(Permission::CreateSubscriptions)
}

pub(crate) fn sets_appearance(state: &AppState, session: &ActiveSession) -> bool {
    state.appearance.is_some() && session.identity.can(Permission::OpacAppearance)
}

pub(crate) fn sets_serials(state: &AppState, session: &ActiveSession) -> bool {
    state.serials.is_some() && session.identity.can(Permission::SerialSettings)
}

pub(crate) fn receives_payments(state: &AppState, session: &ActiveSession) -> bool {
    circulates(state, session) && session.identity.can(Permission::ReceivePayments)
}

pub(crate) fn chooses_due_date(state: &AppState, session: &ActiveSession) -> bool {
    circulates(state, session) && session.identity.can(Permission::ChooseDueDate)
}

pub(crate) fn manages_patrons(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some() && session.identity.can(Permission::EditPatrons)
}

/// The entries this operator may use, as the templates draw them. Placeholders are open to
/// everyone, since they lead nowhere yet.
fn links<'a>(
    entries: impl IntoIterator<Item = &'a LinkEntry>,
    state: &AppState,
    session: &ActiveSession,
) -> Vec<BarLink> {
    entries
        .into_iter()
        .filter(|entry| (entry.allowed)(state, session))
        .map(|entry| BarLink {
            label_key: entry.label_key,
            icon: entry.icon,
            tone: entry.tone,
            href: entry.href,
        })
        .collect()
}

/// What the "New" menu offers this operator: first what the hub of the current screen
/// creates, then the rest, both in registry order (§22 item 4).
fn new_entries(
    hub: Option<&HubEntry>,
    state: &AppState,
    session: &ActiveSession,
) -> (Vec<BarLink>, Vec<BarLink>) {
    let (here, others): (Vec<&LinkEntry>, Vec<&LinkEntry>) = NEW_ENTRIES
        .iter()
        .partition(|entry| hub.is_some_and(|hub| hub.key == entry.hub));
    (links(here, state, session), links(others, state, session))
}

/// The hub whose work the screen at `path` is; `None` on the home, on an address no
/// screen covers, and on one of a module that is off.
fn hub_at(state: &AppState, path: &str) -> Option<&'static HubEntry> {
    let hub = closest_screen(path)?.hub;
    HUBS.iter()
        .find(|entry| entry.key == hub && state.modules.has_hub(hub))
}

/// The hubs of the home and the menu for this operator (§22 items 11 and 18), in the order
/// the account gave them (docs/specs/interface/personal-navigation.md, item 4).
pub(crate) fn modules(
    state: &AppState,
    session: &ActiveSession,
    personal: &Personal,
) -> Vec<BarLink> {
    let mut entries: Vec<_> = MODULES.iter().collect();
    entries.sort_by_key(|entry| personal.place(entry.hub));
    links(entries, state, session)
}

/// What the registry knows about a screen this operator may not use.
pub(crate) struct RefusedScreen {
    /// The Fluent key of the screen's name.
    pub(crate) label_key: &'static str,
    /// The permissions that, added alone to the operator's own, make the entry appear;
    /// empty when no single permission does.
    pub(crate) opened_by: Vec<Permission>,
}

/// The registry entry whose address covers `path`, when this operator may not use it: the
/// refusal page names the permission from the same test that hides the entry, so the page
/// and the menu cannot disagree (docs/specs/operations/staff-profiles.md, item 28). `None`
/// when no entry covers the path or the operator does see the entry.
pub(crate) fn screen_at(
    state: &AppState,
    session: &ActiveSession,
    path: &str,
) -> Option<RefusedScreen> {
    let screen = closest_screen(path)?;
    let (label_key, allowed) = (screen.name_key, screen.allowed);
    if allowed(state, session) {
        return None;
    }
    let opened_by = crate::refusal::opened_by(session, |session| allowed(state, session));
    Some(RefusedScreen {
        label_key,
        opened_by,
    })
}

/// The declared screen whose address covers `path` most closely: the one with the most
/// segments, then the most written out, so `/lotes/faixa` is closer to its path than
/// `/lotes/{id}`.
fn closest_screen(path: &str) -> Option<&'static Screen> {
    SCREENS
        .iter()
        .filter(|screen| covers(screen.route, path))
        .max_by_key(|screen| closeness(screen.route))
}

/// The declared screen at `route`, unless it is the home, which says nothing of where the
/// person is.
pub(crate) fn declared(route: &str) -> Option<&'static Screen> {
    SCREENS
        .iter()
        .find(|screen| screen.route == route && screen.route != "/equipe")
}

/// How closely `route` fits a path it covers: its segments, then those that are not a
/// `{…}` placeholder.
fn closeness(route: &str) -> (usize, usize) {
    let segments = route.split('/');
    let written = route.split('/').filter(|segment| !segment.starts_with('{'));
    (segments.count(), written.count())
}

/// Whether the screen at `route` covers `path`: the path is the route or under it, segment
/// by segment, with a `{…}` segment of the route standing for any one segment.
fn covers(route: &str, path: &str) -> bool {
    let mut segments = path.split('/');
    route.split('/').all(|expected| {
        segments.next().is_some_and(|segment| {
            segment == expected || (expected.starts_with('{') && !segment.is_empty())
        })
    })
}

/// The last value of the parameter `name`, empty when absent.
fn last(pairs: &[(String, String)], name: &str) -> String {
    pairs
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map_or_else(String::new, |(_, value)| value.clone())
}

/// On the catalog the bar is row 1 of the advanced search: its text, its field when not
/// "any", and the rest of the search as hidden fields (advanced-search.md, items 12 and 14).
fn catalog_search(pairs: &[(String, String)], state: &AppState) -> BarSearch {
    let t = &state.inner.i18n;
    let catalog = CatalogParams::from_pairs(pairs, state.has_repository());
    let asked = catalog.listing();
    let first = &asked.rows.first;
    BarSearch {
        query: first.text.clone(),
        field: (first.field != RowField::Any)
            .then(|| t.get_with("bar-field", "field", &t.get(facets::field_key(first.field)))),
        kept: asked.kept(),
    }
}

/// `GET /equipe/barra?escopo=`: the header fragment, with only what this operator may use.
pub(crate) async fn bar(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    // The page that asks for its header names itself, so the help lists its keys.
    let page = headers
        .get("hx-current-url")
        .and_then(|value| value.to_str().ok())
        .and_then(|url| url.parse::<axum::http::Uri>().ok());
    let at = Page {
        path: page.as_ref().map(axum::http::Uri::path),
        back: page
            .as_ref()
            .and_then(axum::http::Uri::path_and_query)
            .map_or("/equipe", axum::http::uri::PathAndQuery::as_str),
        posted: false,
        missing: false,
    };
    let around = Around::read(&state, &session).await;
    render(&header_of(&state, &session, &pairs, &at, around))
}

/// The page a header is drawn on: its path, when known, for the screen's keys, and its
/// address, where a change of branch goes back to.
struct Page<'a> {
    path: Option<&'a str>,
    back: &'a str,
    /// Whether the page answers a sent form.
    posted: bool,
    /// Whether the page says there is nothing at its address, which may be all a module that
    /// is off says (docs/specs/operations/modules.md).
    missing: bool,
}

impl Page<'_> {
    /// The registry's screen the page is; none where the page says there is nothing.
    fn screen(&self) -> Option<&'static Screen> {
        self.path.filter(|_| !self.missing).and_then(closest_screen)
    }
}

/// Whether the header on `page` offers the way back to the patron being served (interface
/// §24.4, item 5): to whom may open the record, and not on that record itself, which also
/// answers the forms under its address.
fn returns_to_service(page: &Page<'_>, state: &AppState, session: &ActiveSession) -> bool {
    let Some(patron) = session.serving else {
        return false;
    };
    let record = format!("/equipe/leitores/{}", patron.0);
    let on_record = page
        .path
        .and_then(|path| path.strip_prefix(&record))
        .is_some_and(|rest| rest.is_empty() || (page.posted && rest.starts_with('/')));
    circulates(state, session) && !on_record
}

/// The button of the assistant, with the screen it is opened from, or of the help kept here.
fn ai_button(state: &AppState, session: &ActiveSession, page: &Page<'_>) -> AiButton {
    if !crate::assistant::offered(state, session) {
        return AiButton::LocalHelp;
    }
    let screen = page.path.and_then(closest_screen);
    AiButton::Conversation(
        screen
            .and_then(|screen| declared(screen.route))
            .map(|screen| (screen.route, state.inner.i18n.get(screen.name_key))),
    )
}

/// The header of this operator for the parameters of the header's address, on the page at
/// `page` when it is known.
fn header_of<'a>(
    state: &'a AppState,
    session: &'a ActiveSession,
    pairs: &[(String, String)],
    page: &Page<'_>,
    around: Around,
) -> StaffBar<'a> {
    let Around {
        branches,
        desks,
        returns,
        personal,
    } = around;
    let hub = page.path.and_then(|path| hub_at(state, path));
    let escopo = last(pairs, "escopo");
    let permitted: Vec<&ScopeEntry> = SCOPES
        .iter()
        .filter(|entry| {
            entry
                .only_in
                .is_none_or(|only| hub.is_some_and(|hub| hub.key == only))
                && (entry.allowed)(state, session)
        })
        .collect();
    // The screen's own scope, else its hub's; without either, or without the permission for
    // it, the bar starts on the first permitted scope (§22 item 7).
    let named = |key: &str| permitted.iter().find(|entry| entry.key == key);
    let chosen = named(&escopo)
        .or_else(|| hub.and_then(|hub| hub.scope).and_then(named))
        .or_else(|| permitted.first())
        .map(|entry| entry.key);
    let serving = returns_to_service(page, state, session);
    let mut after_search = false;
    let scopes: Vec<BarScope> = permitted
        .into_iter()
        .map(|entry| {
            let kind = match (entry.operation, after_search) {
                (false, _) => ScopeKind::Search,
                (true, true) => ScopeKind::FirstOperation,
                (true, false) => ScopeKind::Operation,
            };
            after_search = !entry.operation;
            BarScope {
                key: entry.key,
                label_key: entry.label_key,
                hint_key: entry.hint_key,
                icon: entry.icon,
                tone: entry.tone,
                // With a service in progress its letter goes back to the patron (§24.4).
                shortcut: entry
                    .shortcut
                    .filter(|_| !(serving && entry.key == PATRONS_SCOPE)),
                selected: Some(entry.key) == chosen,
                kind,
            }
        })
        .collect();
    let mut keys = keyboard_help(&scopes, &personal.pins, state, session);
    if serving {
        keys.insert(
            0,
            BarKey {
                keys: "Alt+U".to_owned(),
                label_key: "service-back",
            },
        );
    }
    let (new_here, new_entries) = new_entries(hub, state, session);
    StaffBar {
        code_limit: elzevir_app::code_list::LIMIT,
        clock: crate::system_health::warning(state, session),
        t: &state.inner.i18n,
        login: &session.identity.login,
        csrf: &session.csrf,
        kind: page.screen().map_or("", |screen| screen.kind),
        scopes,
        new_here,
        new_entries,
        modules: modules(state, session, &personal),
        pins: personal.pins,
        customize: own_pages(state, session),
        search: if chosen == Some(CATALOG_SCOPE) || chosen == Some(REPOSITORY_SCOPE) {
            catalog_search(pairs, state)
        } else {
            BarSearch::default()
        },
        focused: last(pairs, "foco") == "1",
        lists: crate::library_lists::keeps_library_lists(state, session),
        ai_button: ai_button(state, session, page),
        service: serving.then_some(crate::service::PATH),
        last_patrons: crate::last_patrons::offered(state, session)
            .then_some(crate::last_patrons::PATH),
        keys,
        screen_keys: page
            .path
            .map_or_else(Vec::new, |page| screen_help(page, state, session)),
        branches,
        desks,
        branch_changes: state.active_branches.is_some(),
        back: page.back.to_owned(),
        returns: returns
            .map(|(now, day)| ReturnChoice::of(pairs).shown(&state.inner.i18n, &now, day.as_ref())),
    }
}

/// The pages of the account itself, with the keys of their names.
fn own_pages(state: &AppState, session: &ActiveSession) -> Vec<(&'static str, &'static str)> {
    let mut pages = Vec::new();
    if crate::personal_nav::offered(state, session) {
        pages.push((crate::personal_nav::PATH, "nav-title"));
        pages.push((crate::staff_preferences::PATH, "prefs-title"));
    }
    if crate::staff_own_password::offered(state, session) {
        pages.push((crate::staff_own_password::PATH, "own-password-title"));
    }
    pages
}

/// What the header reads for the session beside the registry.
#[derive(Default)]
struct Around {
    /// The branches, the active one marked.
    branches: Vec<elzevir_web_templates::BarBranch>,
    /// The desks to choose from at the active branch, this browser's marked.
    desks: Vec<elzevir_web_templates::BarBranch>,
    /// For who checks in, the time and the return box's day at the active branch.
    returns: Option<(Zoned, Option<Zoned>)>,
    /// What the account puts first in its navigation.
    personal: Personal,
}

impl Around {
    async fn read(state: &AppState, session: &ActiveSession) -> Self {
        let branches = crate::active_branch::branches(state, session).await;
        let returns = returns_at(state, session, &branches).await;
        let desks = match branches.iter().find(|branch| branch.selected) {
            Some(at) => crate::branch_desks::offered(state, session, BranchId(at.id)).await,
            None => Vec::new(),
        };
        Self {
            branches,
            desks,
            returns,
            personal: crate::personal_nav::of(state, session).await,
        }
    }
}

/// The time and the return box's day at the active branch, for the Check-in scope's return
/// date; `None` for who has no such scope or when the day cannot be read, and the header
/// then checks in without one.
async fn returns_at(
    state: &AppState,
    session: &ActiveSession,
    branches: &[elzevir_web_templates::BarBranch],
) -> Option<(Zoned, Option<Zoned>)> {
    let desk = branches.iter().find(|branch| branch.selected)?;
    if !circulates(state, session) {
        return None;
    }
    let loans = state.loans.clone()?;
    let now = crate::circulation::now(state);
    let day = crate::return_when::box_date(&loans, BranchId(desk.id), &now)
        .await
        .ok()?;
    Some((now, day))
}

/// The keys of the screen at `page` that this operator may use, in registry order (§13):
/// the second part of the keyboard help, under the header's keys.
fn screen_help(page: &str, state: &AppState, session: &ActiveSession) -> Vec<BarKey> {
    let Some(screen) = closest_screen(page) else {
        return Vec::new();
    };
    SCREEN_KEYS
        .iter()
        .filter(|key| key.screen == screen.route && (key.allowed)(state, session))
        .map(|key| BarKey {
            keys: key.keys.to_owned(),
            label_key: key.label_key,
        })
        .collect()
}

/// The keyboard help of this operator: the letter of each scope that works, the letters the
/// account gave its pinned screens, then the header's own keys whose access test passes, in
/// registry order (§22 item 6).
fn keyboard_help(
    scopes: &[BarScope],
    pins: &[BarPin],
    state: &AppState,
    session: &ActiveSession,
) -> Vec<BarKey> {
    scopes
        .iter()
        .filter_map(|scope| {
            scope.shortcut.map(|letter| BarKey {
                keys: format!("Alt+{}", letter.to_ascii_uppercase()),
                label_key: scope.label_key,
            })
        })
        .chain(pins.iter().filter_map(|pin| {
            pin.keys().map(|keys| BarKey {
                keys,
                label_key: pin.link.label_key,
            })
        }))
        .chain(
            KEYS.iter()
                .filter(|key| (key.allowed)(state, session))
                .map(|key| BarKey {
                    keys: key.keys.to_owned(),
                    label_key: key.label_key,
                }),
        )
        .collect()
}

/// Whether the "New" menu holds anything for this operator, and so answers `Alt+N`.
pub(crate) fn opens_new(state: &AppState, session: &ActiveSession) -> bool {
    NEW_ENTRIES
        .iter()
        .any(|entry| (entry.allowed)(state, session))
}

/// How the short header of `staff_base.html` opens, up to the parameters of its address.
const SHORT_HEADER_OPEN: &str =
    r#"<header class="topbar staff-bar" id="staff-bar" hx-get="/equipe/barra?"#;

/// Where the page's head ends.
const HEAD_END: &str = "</head>";

/// How the page's root element opens, before its attributes.
const ROOT_ELEMENT: &str = "<html";

/// How the short header ends.
const SHORT_HEADER_CLOSE: &str = "</header>";

/// Around every route: a staff page leaves the server with its full header already in
/// place of the short one, so the header does not change a moment after the page shows
/// (interface §22 item 15). Anything else passes untouched.
pub(crate) async fn draw_header(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let headers = request.headers().clone();
    let path = request.uri().path().to_owned();
    let posted = request.method() == axum::http::Method::POST;
    if let Some(kept) =
        crate::list_views::kept_order(&state, &headers, request.method(), request.uri())
    {
        return Redirect::to(&kept).into_response();
    }
    // A change of branch goes back to the screen; the answer to the header's own form is
    // not one, so it goes home.
    let address = if path == "/equipe/busca" {
        "/equipe".to_owned()
    } else {
        request
            .uri()
            .path_and_query()
            .map_or_else(|| path.clone(), |address| address.as_str().to_owned())
    };
    let response = next.run(request).await;
    let is_page = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.starts_with("text/html"));
    // A streamed answer has no known size and is never a staff page.
    if !is_page || response.body().size_hint().exact().is_none() {
        return response;
    }
    let Some(session) = current_session(&state, &headers) else {
        return response;
    };
    let missing = response.status() == StatusCode::NOT_FOUND;
    let (mut parts, body) = response.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, usize::MAX).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    // Only a page that has the short header pays for what the header reads.
    let short = std::str::from_utf8(&bytes)
        .ok()
        .filter(|page| page.contains(SHORT_HEADER_OPEN));
    let around = if short.is_some() {
        Around::read(&state, &session).await
    } else {
        Around::default()
    };
    let at = Page {
        path: Some(&path),
        back: &address,
        posted,
        missing,
    };
    let drawn = short.and_then(|page| with_header(page, &at, &state, &session, around));
    let drawn = drawn.map(|page| {
        let listed = crate::list_views::drawn(&page, &address, &state, &session);
        listed.unwrap_or(page)
    });
    let Some(page) = drawn else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    // The page changed size; the server states the new one.
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(page))
}

/// `page` with the operator's header in place of the short one, and with what the account's
/// preferences say on its root element; `None` when the page has
/// no short header or the header cannot be drawn, and the page then goes out as it is.
fn with_header(
    page: &str,
    at: &Page<'_>,
    state: &AppState,
    session: &ActiveSession,
    around: Around,
) -> Option<String> {
    let start = page.find(SHORT_HEADER_OPEN)?;
    let root = page.find(ROOT_ELEMENT)? + ROOT_ELEMENT.len();
    let sound = crate::staff_preferences::sound(state, &session.preferences);
    let attributes = crate::staff_preferences::root_attributes(&session.preferences, sound);
    let query_start = start + SHORT_HEADER_OPEN.len();
    let query = page.get(query_start..)?;
    let query = query.get(..query.find('"')?)?;
    let after_query = page.get(query_start + query.len()..)?;
    let end = query_start
        + query.len()
        + after_query.find(SHORT_HEADER_CLOSE)?
        + SHORT_HEADER_CLOSE.len();
    let pairs: Vec<(String, String)> = serde_urlencoded::from_str(&unescaped(query)).ok()?;
    let header = header_of(state, session, &pairs, at, around)
        .render()
        .ok()?;
    let sounds = crate::staff_preferences::sound_script(sound);
    let size = page.len() + attributes.len() + sounds.len() + header.len();
    let mut drawn = String::with_capacity(size);
    drawn.push_str(page.get(..root)?);
    drawn.push_str(&attributes);
    let (head, body) = page.get(root..start)?.split_once(HEAD_END)?;
    for part in [head, sounds, HEAD_END, body] {
        drawn.push_str(part);
    }
    drawn.push_str(&header);
    drawn.push_str(page.get(end..)?);
    Some(match at.path.zip(at.screen()) {
        Some((path, screen)) => {
            let drawn = crate::screen_trail::with_trail(drawn, path, screen, (state, session));
            crate::register_trail::with_history(drawn, screen, (state, session))
        }
        None => drawn,
    })
}

/// An attribute value as the template wrote it, with its character references read back.
fn unescaped(value: &str) -> String {
    value
        .replace("&#60;", "<")
        .replace("&#62;", ">")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&#38;", "&")
}

/// The scope called `key`; that of a module that is off is unknown
/// (docs/specs/operations/modules.md, item 18).
fn scope_named(state: &AppState, key: &str) -> Option<&'static ScopeEntry> {
    SCOPES
        .iter()
        .find(|entry| entry.key == key)
        .filter(|entry| entry.key != REPOSITORY_SCOPE || state.has_repository())
}

/// `GET /equipe/busca?escopo=&q=`: sends the search to the screen of its scope. An unknown
/// scope is a bad request; a scope this operator may not use is refused.
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let escopo = last(&pairs, "escopo");
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(entry) = scope_named(&state, &escopo) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !(entry.allowed)(&state, &session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    dispatch(entry, pairs, state.has_repository())
}

/// Sends the search to the screen of its scope: the destination of `GET /equipe/busca`,
/// and of the header's form in a search scope.
fn dispatch(entry: &ScopeEntry, pairs: Vec<(String, String)>, repository: bool) -> Response {
    let query = last(&pairs, "q");
    let (target, parameter) = entry.target;
    // On the catalog the bar is row 1 of the advanced search and carries the rest of it
    // (docs/specs/catalog/advanced-search.md, items 12 and 17). The Repository scope is the
    // same listing with a deposit filter, which the Catalog scope drops (deposit.md,
    // stage 5, item 15).
    if entry.key == CATALOG_SCOPE || entry.key == REPOSITORY_SCOPE {
        let pairs = scoped(pairs, entry.key == REPOSITORY_SCOPE);
        let catalog = CatalogParams::from_pairs(&pairs, repository);
        let asked = catalog.listing();
        if !asked.kept().is_empty() {
            return Redirect::to(&asked.url()).into_response();
        }
    }
    let query = query.trim();
    if query.is_empty() {
        return Redirect::to(target).into_response();
    }
    Redirect::to(&format!("{target}?{parameter}={}", query_value(query))).into_response()
}

/// The header's Check-in scope.
const CHECKIN_SCOPE: &str = "devolucao";

/// The header's Renewal scope.
const RENEWAL_SCOPE: &str = "renovacao";

/// `POST /equipe/busca`: the header's form (interface §22 item 2). In an operation scope
/// the first reading executes, at the session's active branch, and the answer is the
/// scope's desk with the result, so the page works without scripts; in a search scope it
/// goes where `GET /equipe/busca` goes.
pub(crate) async fn submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::Form(pairs): axum::Form<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !crate::security::tokens_match(&session.csrf, &last(&pairs, "csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let pairs: Vec<(String, String)> = pairs.into_iter().filter(|(key, _)| key != "csrf").collect();
    let escopo = last(&pairs, "escopo");
    let Some(entry) = scope_named(&state, &escopo) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let code = last(&pairs, "q");
    let code = code.trim();
    if !(entry.allowed)(&state, &session) {
        if entry.operation && crate::bar_strip::wanted(&headers) {
            return crate::bar_strip::not_allowed(&state, &session, code, entry.target.0).await;
        }
        return StatusCode::FORBIDDEN.into_response();
    }
    if !entry.operation {
        // The return date belongs to the Check-in scope only.
        let pairs = pairs
            .into_iter()
            .filter(|(key, _)| !ReturnChoice::owns(key))
            .collect();
        return dispatch(entry, pairs, state.has_repository());
    }
    if code.is_empty() {
        return Redirect::to(entry.target.0).into_response();
    }
    operate(&state, &headers, entry, code, ReturnChoice::of(&pairs)).await
}

/// Runs the operation of `entry` on `code` where the desk would, and answers with the line
/// of the header's result strip when the script asked for it, else with the desk.
async fn operate(
    state: &AppState,
    headers: &HeaderMap,
    entry: &ScopeEntry,
    code: &str,
    returns: ReturnChoice,
) -> Response {
    let (session, _, loans) = match crate::circulation::open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let in_place = crate::bar_strip::wanted(headers);
    match entry.key {
        CHECKIN_SCOPE => match crate::active_branch::active(state, &session).await {
            Some(desk) if in_place => {
                crate::bar_strip::checked_in(state, &session, loans, code, desk, &returns).await
            }
            Some(desk) => {
                let at = (desk, returns);
                let who = (headers, &session);
                crate::circulation::check_in_code(state, who, (loans, false), code, at).await
            }
            // No branch to return it at: the desk shows the code and asks (barcode-scan.md,
            // item 15).
            None => {
                let desk = format!("{}?codigo={}", entry.target.0, query_value(code));
                if in_place {
                    crate::bar_strip::elsewhere(&desk)
                } else {
                    Redirect::to(&desk).into_response()
                }
            }
        },
        RENEWAL_SCOPE if in_place => crate::bar_strip::renewed(state, &session, loans, code).await,
        RENEWAL_SCOPE => {
            crate::renewal_desk::renew_code(state, (headers, &session), loans, code).await
        }
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

/// The search's parameters for the catalog listing: in the Repository scope with a deposit
/// filter, `any` unless it names one; in the Catalog scope without one.
fn scoped(mut pairs: Vec<(String, String)>, repository: bool) -> Vec<(String, String)> {
    let deposit = |(name, value): &(String, String)| {
        name == facets::FILTER_PARAM && value.starts_with("deposit:")
    };
    if !repository {
        pairs.retain(|pair| !deposit(pair));
    } else if !pairs.iter().any(deposit) {
        pairs.push((
            facets::FILTER_PARAM.to_owned(),
            format!("deposit:{}", elzevir_app::search::ANY_DEPOSIT),
        ));
    }
    pairs
}

/// `value` percent-encoded for a query string: everything but the unreserved characters of
/// RFC 3986 is escaped, so the redirect can never carry a second parameter or a header break.
pub(crate) fn query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            for digit in [byte >> 4, byte & 0x0F] {
                encoded
                    .extend(char::from_digit(u32::from(digit), 16).map(|c| c.to_ascii_uppercase()));
            }
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_keys_and_shortcuts_are_unique_and_not_reserved() {
        // N opens "New" and K the advanced search; I and L stay reserved for the AI and
        // Lists tools of the draft.
        let reserved = ['i', 'k', 'l', 'n'];
        for (index, entry) in SCOPES.iter().enumerate() {
            let Some(letter) = entry.shortcut else {
                continue;
            };
            assert!(!reserved.contains(&letter), "{}", entry.key);
            for other in &SCOPES[index + 1..] {
                assert_ne!(entry.key, other.key);
                assert_ne!(Some(letter), other.shortcut);
            }
        }
    }

    #[test]
    fn each_module_appears_once_and_the_repository_keeps_the_catalog_tone() {
        for (index, entry) in MODULES.iter().enumerate() {
            for other in &MODULES[index + 1..] {
                assert_ne!(entry.label_key, other.label_key);
                assert_ne!(entry.icon, other.icon, "{}", entry.label_key);
            }
        }
        let tones = SCOPES
            .iter()
            .filter(|entry| entry.icon == "mod-repositories")
            .map(|entry| entry.tone)
            .chain(
                MODULES
                    .iter()
                    .chain(NEW_ENTRIES)
                    .filter(|entry| entry.icon == "mod-repositories")
                    .map(|entry| entry.tone),
            )
            .collect::<Vec<_>>();
        assert_eq!(tones, ["catalog"; 3]);
    }

    /// Every address and shortcut the header offers, in registry order: the registry may move
    /// or grow, but an approved address or shortcut does not change (W1-5a).
    #[test]
    fn addresses_and_shortcuts_do_not_change() {
        use std::fmt::Write as _;
        let mut out = String::new();
        for scope in SCOPES {
            let (path, name) = scope.target;
            let target = format!("{path}?{name}=");
            writeln!(
                out,
                "scope {} {} {} {} {} {} {target}{}",
                scope.key,
                scope.label_key,
                scope
                    .shortcut
                    .map_or_else(|| "(no key)".to_owned(), |letter| format!("Alt+{letter}")),
                scope.icon,
                scope.tone,
                scope.hint_key,
                if scope.operation { " operation" } else { "" }
            )
            .unwrap();
        }
        for (list, entries) in [("new", NEW_ENTRIES), ("module", MODULES)] {
            for entry in entries {
                writeln!(
                    out,
                    "{list} {} {} {} {}",
                    entry.label_key, entry.icon, entry.tone, entry.href
                )
                .unwrap();
            }
        }
        for key in KEYS {
            writeln!(out, "key {} {}", key.keys, key.label_key).unwrap();
        }
        insta::assert_snapshot!(out);
    }

    /// The keyboard help lists a scope letter and a header key side by side: none may be the
    /// other, or the help would promise one key for two things.
    #[test]
    fn header_keys_and_scope_letters_never_meet() {
        for key in KEYS {
            for letter in SCOPES.iter().filter_map(|scope| scope.shortcut) {
                assert_ne!(
                    key.keys,
                    format!("Alt+{}", letter.to_ascii_uppercase()),
                    "{}",
                    key.label_key
                );
            }
        }
    }

    #[test]
    fn a_screen_covers_its_address_and_what_is_under_it() {
        assert!(covers("/equipe/leitores", "/equipe/leitores"));
        assert!(covers("/equipe/leitores", "/equipe/leitores/7/historico"));
        assert!(!covers("/equipe/leitores", "/equipe/leitoresx"));
        assert!(covers("/equipe/leitores/{id}", "/equipe/leitores/7"));
        assert!(!covers("/equipe/leitores/{id}", "/equipe/leitores"));
        assert!(!covers("/equipe/leitores/{id}", "/equipe/leitores/"));
    }

    #[test]
    fn a_written_segment_is_closer_than_a_placeholder() {
        assert!(
            closeness("/equipe/etiquetas/lotes/faixa") > closeness("/equipe/etiquetas/lotes/{id}")
        );
        let path = "/equipe/etiquetas/lotes/faixa";
        let closest = SCREENS
            .iter()
            .filter(|screen| covers(screen.route, path))
            .max_by_key(|screen| closeness(screen.route))
            .map(|screen| screen.route);
        assert_eq!(closest, Some("/equipe/etiquetas/lotes/faixa"));
    }

    #[test]
    fn query_values_are_escaped() {
        assert_eq!(query_value("Dom Casmurro"), "Dom%20Casmurro");
        assert_eq!(query_value("a&escopo=x\r\n"), "a%26escopo%3Dx%0D%0A");
        assert_eq!(query_value("ção"), "%C3%A7%C3%A3o");
        assert_eq!(query_value("978-85_x.~"), "978-85_x.~");
    }
}
