// SPDX-License-Identifier: GPL-3.0-or-later
//! The page where the library switches its modules on and off
//! (docs/specs/operations/modules.md, items 21 to 26).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::modules::{
    AcademicDepositsUse, CashUse, CourseUse, ElectronicResourcesUse, InterlibraryUse,
    ModuleCommand, ModuleError, ModuleRefusal, ModuleSettings, ModuleState, ModuleUse, OfflineUse,
    RepositoryUse, StaffApiUse,
};
use elzevir_app::staff::Permission;
use elzevir_data::module::Module;
use elzevir_web_templates::{I18n, ModuleSwitchForm, ModuleView, ModulesPage};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of the page.
pub(crate) const PAGE: &str = "/equipe/admin/modulos";

/// The addresses of this page; the History is with the others.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/admin/modulos", get(show).post(change))
}

/// Whether the operator switches the modules.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.settings.is_some() && session.identity.can(Permission::System)
}

type Port = Arc<dyn ModuleSettings>;

/// The signed-in operator and the modules, or the answer that ends the request.
fn open(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.modules.settings.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::System) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::System])));
    }
    Ok((session, port))
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "1")],
    )
        .into_response()
}

/// The name of a module.
const fn name_key(module: Module) -> &'static str {
    match module {
        Module::Repository => "module-repository",
        Module::Offline => "module-offline",
        Module::Cash => "module-cash",
        Module::Sales => "module-sales",
        Module::Rotation => "module-rotation",
        Module::Edi => "module-edi",
        Module::HomeDelivery => "module-home-delivery",
        Module::ArticleCopies => "module-article-copies",
        Module::CourseReserves => "module-course-reserves",
        Module::InterlibraryLoan => "module-interlibrary-loan",
        Module::ElectronicResources => "module-electronic-resources",
        Module::Recalls => "module-recalls",
        Module::Bookings => "module-bookings",
        Module::StaffApi => "module-staff-api",
        Module::SelfService => "module-self-service",
        Module::AcademicDeposits => "module-academic-deposits",
    }
}

/// What a module is for.
const fn about_key(module: Module) -> &'static str {
    match module {
        Module::Repository => "module-repository-about",
        Module::Offline => "module-offline-about",
        Module::Cash => "module-cash-about",
        Module::Sales => "module-sales-about",
        Module::Rotation => "module-rotation-about",
        Module::Edi => "module-edi-about",
        Module::HomeDelivery => "module-home-delivery-about",
        Module::ArticleCopies => "module-article-copies-about",
        Module::CourseReserves => "module-course-reserves-about",
        Module::InterlibraryLoan => "module-interlibrary-loan-about",
        Module::ElectronicResources => "module-electronic-resources-about",
        Module::Recalls => "module-recalls-about",
        Module::Bookings => "module-bookings-about",
        Module::StaffApi => "module-staff-api-about",
        Module::SelfService => "module-self-service-about",
        Module::AcademicDeposits => "module-academic-deposits-about",
    }
}

/// What leaves the library's pages, or comes back to them, with the module (item 23).
fn changes(t: &I18n, kept: &ModuleUse, on: bool) -> Vec<String> {
    let RepositoryUse {
        published,
        drafts,
        files,
        only_for_deposit,
    } = match *kept {
        ModuleUse::Repository(kept) => kept,
        ModuleUse::Offline(kept) => return offline_changes(t, kept, on),
        ModuleUse::Cash(kept) => return cash_changes(t, kept, on),
        ModuleUse::Courses(kept) => return course_changes(t, kept, on),
        ModuleUse::Interlibrary(kept) => return interlibrary_changes(t, kept, on),
        ModuleUse::ElectronicResources(kept) => return online_changes(t, kept, on),
        ModuleUse::Recalls(open) => return recall_changes(t, open, on),
        ModuleUse::Bookings(open) => return booking_changes(t, open, on),
        ModuleUse::StaffApi(kept) => return api_changes(t, kept, on),
        ModuleUse::SelfService(stations) => return station_changes(t, stations, on),
        ModuleUse::Sales(articles) => return sales_changes(t, articles, on),
        ModuleUse::Rotation(items) => return rotation_changes(t, items, on),
        ModuleUse::Edi(waiting) => return edi_changes(t, waiting, on),
        ModuleUse::HomeDelivery(patrons) => return home_delivery_changes(t, patrons, on),
        ModuleUse::ArticleCopies(open) => return copies_changes(t, open, on),
        ModuleUse::AcademicDeposits(kept) => return sent_changes(t, kept, on),
    };
    let either = |if_on, if_off| if on { if_on } else { if_off };
    let mut lines = vec![t.get_numbers(
        either("module-repository-on", "module-repository-off"),
        &[("published", published)],
    )];
    if only_for_deposit > 0 {
        lines.push(t.get_numbers(
            either(
                "module-repository-records-on",
                "module-repository-records-off",
            ),
            &[("records", only_for_deposit)],
        ));
    }
    lines.push(t.get_numbers(
        "module-repository-holds",
        &[("drafts", drafts), ("files", files)],
    ));
    lines
}

/// The same for the offline desks (docs/specs/circulation/offline.md, item 27).
fn offline_changes(t: &I18n, kept: OfflineUse, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-offline-on")];
    }
    let mut lines = vec![t.get_numbers("module-offline-off", &[("files", kept.files)])];
    lines.extend(open_lines(t, kept.waiting, kept.received));
    lines
}

/// The lines that keep the module from being switched off; `None` when there is none.
fn open_lines(t: &I18n, waiting: u64, received: u64) -> Option<String> {
    (waiting + received > 0).then(|| {
        t.get_numbers(
            "module-offline-open",
            &[("waiting", waiting), ("received", received)],
        )
    })
}

/// The same for the cash registers (docs/specs/circulation/cash-register.md, item 31).
fn cash_changes(t: &I18n, kept: CashUse, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-cash-on")];
    }
    let mut lines = vec![t.get_numbers("module-cash-off", &[("registers", kept.registers)])];
    lines.extend(open_sessions(t, kept.open, kept.waiting));
    lines
}

/// The sessions that keep the module from being switched off; `None` when there is none.
fn open_sessions(t: &I18n, open: u64, waiting: u64) -> Option<String> {
    (open + waiting > 0)
        .then(|| t.get_numbers("module-cash-open", &[("open", open), ("waiting", waiting)]))
}

/// The same for the courses (docs/specs/circulation/course-reserves.md, item 19).
fn course_changes(t: &I18n, kept: CourseUse, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-course-reserves-on")];
    }
    let mut lines = vec![t.get_numbers("module-course-reserves-off", &[("courses", kept.courses)])];
    lines.extend(rules_in_force(t, kept.in_force));
    lines
}

/// The Items that keep the module from being switched off; `None` when there is none.
fn rules_in_force(t: &I18n, items: u64) -> Option<String> {
    (items > 0).then(|| t.get_numbers("module-course-reserves-open", &[("items", items)]))
}

/// The same for the interlibrary loans (docs/specs/circulation/interlibrary-loan.md, item 14).
fn interlibrary_changes(t: &I18n, kept: InterlibraryUse, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-interlibrary-loan-on")];
    }
    let mut lines = vec![t.get_numbers(
        "module-interlibrary-loan-off",
        &[("partners", kept.partners)],
    )];
    lines.extend(open_requests(t, kept.open));
    lines
}

/// The same for the electronic resources
/// (docs/specs/acquisitions/electronic-resources.md, item 1).
fn online_changes(t: &I18n, kept: ElectronicResourcesUse, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-electronic-resources-on")];
    }
    vec![t.get_numbers(
        "module-electronic-resources-off",
        &[("agreements", kept.agreements), ("packages", kept.packages)],
    )]
}

/// The same for the staff API (docs/specs/operations/staff-api.md, item 1).
fn api_changes(t: &I18n, kept: StaffApiUse, on: bool) -> Vec<String> {
    let key = if on {
        "module-staff-api-on"
    } else {
        "module-staff-api-off"
    };
    vec![t.get_numbers(key, &[("accounts", kept.accounts), ("keys", kept.keys)])]
}

/// The same for the works authors send (docs/specs/repository/academic-output.md, item 13).
fn sent_changes(t: &I18n, kept: AcademicDepositsUse, on: bool) -> Vec<String> {
    if !on {
        let counts = [("waiting", kept.waiting), ("drafts", kept.drafts)];
        return vec![t.get_numbers("module-academic-deposits-off", &counts)];
    }
    let mut lines = vec![t.get("module-academic-deposits-on")];
    if !kept.repository {
        lines.push(t.get("module-academic-deposits-repository"));
    }
    lines
}

/// The requests that keep the module from being switched off; `None` when there is none.
fn open_requests(t: &I18n, open: u64) -> Option<String> {
    (open > 0).then(|| t.get_numbers("module-interlibrary-loan-open", &[("open", open)]))
}

fn recall_changes(t: &I18n, open: u64, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-recalls-on")];
    }
    let mut lines = vec![t.get("module-recalls-off")];
    lines.extend(open_recalls(t, open));
    lines
}

/// The recalls that keep the module from being switched off; `None` when there is none.
fn open_recalls(t: &I18n, open: u64) -> Option<String> {
    (open > 0).then(|| t.get_numbers("module-recalls-open", &[("open", open)]))
}

fn booking_changes(t: &I18n, open: u64, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-bookings-on")];
    }
    let mut lines = vec![t.get("module-bookings-off")];
    lines.extend(open_bookings(t, open));
    lines
}

/// The bookings that keep the module from being switched off; `None` when there is none.
fn open_bookings(t: &I18n, open: u64) -> Option<String> {
    (open > 0).then(|| t.get_numbers("module-bookings-open", &[("open", open)]))
}

/// The same for the stations (docs/specs/circulation/self-service.md, item 1).
fn station_changes(t: &I18n, stations: u64, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-self-service-on")];
    }
    vec![t.get_numbers("module-self-service-off", &[("stations", stations)])]
}

/// The same for what the library sells (docs/specs/circulation/sales.md, item 1).
fn sales_changes(t: &I18n, articles: u64, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-sales-on")];
    }
    vec![t.get_numbers("module-sales-off", &[("articles", articles)])]
}

/// The same for the copies of articles (docs/specs/circulation/article-copies.md, item 1).
fn copies_changes(t: &I18n, open: u64, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-article-copies-on")];
    }
    if open > 0 {
        return vec![copies_open(t, open)];
    }
    vec![t.get("module-article-copies-off")]
}

/// That copies are open, and the module stays on.
fn copies_open(t: &I18n, open: u64) -> String {
    t.get_numbers("module-article-copies-open", &[("copies", open)])
}

/// The same for the messages of vendors (docs/specs/acquisitions/edifact.md, item 23).
fn edi_changes(t: &I18n, waiting: u64, on: bool) -> Vec<String> {
    vec![if on {
        t.get("module-edi-on")
    } else if waiting > 0 {
        messages_wait(t, waiting)
    } else {
        t.get("module-edi-off")
    }]
}

/// That messages wait, and the module stays on.
fn messages_wait(t: &I18n, waiting: u64) -> String {
    t.get_numbers("module-edi-waiting", &[("messages", waiting)])
}

/// The same for the patrons who get books at home
/// (docs/specs/circulation/home-delivery.md, item 1).
fn home_delivery_changes(t: &I18n, patrons: u64, on: bool) -> Vec<String> {
    vec![if on {
        t.get("module-home-delivery-on")
    } else if patrons > 0 {
        patrons_at_home(t, patrons)
    } else {
        t.get("module-home-delivery-off")
    }]
}

/// That patrons are in the service, and the module stays on.
fn patrons_at_home(t: &I18n, patrons: u64) -> String {
    t.get_numbers("module-home-delivery-used", &[("patrons", patrons)])
}

/// The same for the Items on a rotation (docs/specs/circulation/rotation.md, item 1).
fn rotation_changes(t: &I18n, items: u64, on: bool) -> Vec<String> {
    if on {
        return vec![t.get("module-rotation-on")];
    }
    vec![t.get_numbers("module-rotation-off", &[("items", items)])]
}

/// The page where what keeps a module from being switched off is settled.
fn way(t: &I18n, kept: &ModuleUse) -> Option<(&'static str, String)> {
    match kept {
        ModuleUse::Offline(kept) if kept.waiting + kept.received > 0 => {
            Some((crate::offline::PATH, t.get("module-offline-way")))
        }
        ModuleUse::Cash(kept) if kept.open + kept.waiting > 0 => {
            Some((crate::cash::PATH, t.get("module-cash-way")))
        }
        ModuleUse::Courses(kept) if kept.in_force > 0 => {
            Some((crate::courses::PATH, t.get("module-course-reserves-way")))
        }
        ModuleUse::Interlibrary(kept) if kept.open > 0 => Some((
            crate::interlibrary::REQUESTS,
            t.get("module-interlibrary-loan-way"),
        )),
        ModuleUse::Recalls(open) if *open > 0 => {
            Some((crate::recalls::PATH, t.get("module-recalls-way")))
        }
        ModuleUse::Bookings(open) if *open > 0 => {
            Some((crate::bookings::PATH, t.get("module-bookings-way")))
        }
        ModuleUse::Edi(waiting) if *waiting > 0 => {
            Some((crate::edi::PATH, t.get("module-edi-way")))
        }
        ModuleUse::HomeDelivery(patrons) if *patrons > 0 => Some((
            crate::home_delivery::PATH,
            t.get("module-home-delivery-way"),
        )),
        ModuleUse::ArticleCopies(open) if *open > 0 => {
            Some((crate::copies::PATH, t.get("module-article-copies-way")))
        }
        ModuleUse::Offline(_)
        | ModuleUse::Bookings(_)
        | ModuleUse::SelfService(_)
        | ModuleUse::Sales(_)
        | ModuleUse::Rotation(_)
        | ModuleUse::Edi(_)
        | ModuleUse::HomeDelivery(_)
        | ModuleUse::ArticleCopies(_)
        | ModuleUse::Repository(_)
        | ModuleUse::Cash(_)
        | ModuleUse::Courses(_)
        | ModuleUse::Interlibrary(_)
        | ModuleUse::ElectronicResources(_)
        | ModuleUse::Recalls(_)
        | ModuleUse::StaffApi(_)
        | ModuleUse::AcademicDeposits(_) => None,
    }
}

/// A module as the page shows it; with what it keeps, the preview of switching it.
fn view(t: &I18n, state: ModuleState, kept: Option<&ModuleUse>) -> ModuleView {
    let name = t.get(name_key(state.module));
    let on = !state.on;
    let either = |if_on, if_off| if on { if_on } else { if_off };
    ModuleView {
        key: state.module.info().key,
        about: t.get(about_key(state.module)),
        on: state.on,
        chosen: state.row_version > 0,
        form: kept.map(|kept| ModuleSwitchForm {
            heading: t.get(either("modules-heading-on", "modules-heading-off")),
            lines: changes(t, kept, on),
            on,
            row_version: state.row_version,
            way: way(t, kept).filter(|_| !on),
            button: t.get_with(either("modules-do-on", "modules-do-off"), "module", &name),
        }),
        name,
    }
}

/// Draws the page, with the preview of switching `asked`.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    port: Port,
    asked: Option<Module>,
    notice: Option<String>,
    refused: Option<String>,
) -> Response {
    let today = crate::patrons::today(state);
    let read = tokio::task::spawn_blocking(move || {
        let kept = asked.map(|module| port.use_of(module, today)).transpose()?;
        Ok::<_, ModuleError>((port.modules()?, kept))
    });
    let Ok(Ok((modules, kept))) = read.await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let status = if refused.is_some() {
        StatusCode::CONFLICT
    } else {
        StatusCode::OK
    };
    let body = render(&ModulesPage {
        t,
        csrf: &session.csrf,
        modules: modules
            .into_iter()
            .map(|each| {
                view(
                    t,
                    each,
                    kept.as_ref().filter(|_| asked == Some(each.module)),
                )
            })
            .collect(),
        notice,
        refused,
    });
    (status, body).into_response()
}

/// What the address asks for.
#[derive(Deserialize)]
struct Asked {
    /// The module to preview.
    #[serde(default)]
    modulo: String,
    /// The module that was just switched.
    #[serde(default)]
    feito: String,
}

/// `GET /equipe/admin/modulos`: every module; `?modulo=` previews switching one.
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = Module::from_key(&asked.feito).map(|module| {
        let key = if state.module_switches().is_on(module) {
            "modules-switched-on"
        } else {
            "modules-switched-off"
        };
        t.get_with(key, "module", &t.get(name_key(module)))
    });
    let asked = Module::from_key(&asked.modulo);
    page(&state, &session, port, asked, notice, None).await
}

/// The form of the preview.
#[derive(Deserialize)]
struct Posted {
    #[serde(default)]
    csrf: String,
    modulo: String,
    ligar: String,
    row_version: i64,
}

/// `POST /equipe/admin/modulos`: switches a module (item 24).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let on = match posted.ligar.as_str() {
        "sim" => true,
        "nao" => false,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let Some(module) = Module::from_key(&posted.modulo) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let command = ModuleCommand::Switch {
        module,
        on,
        row_version: posted.row_version,
    };
    let (writer, actor) = (Arc::clone(&port), session.identity.id);
    let changed = tokio::task::spawn_blocking(move || writer.change_module(actor, command)).await;
    match changed {
        Ok(Ok(())) => Redirect::to(&format!("{PAGE}?feito={}", module.info().key)).into_response(),
        Ok(Err(ModuleError::Refused(refusal))) => {
            let t = &state.inner.i18n;
            let said = match refusal {
                ModuleRefusal::Stale => t.get("modules-error-stale"),
                ModuleRefusal::Already { on: true } => t.get("modules-error-already-on"),
                ModuleRefusal::Already { on: false } => t.get("modules-error-already-off"),
                ModuleRefusal::OfflineLines { waiting, received } => {
                    open_lines(t, waiting, received).unwrap_or_default()
                }
                ModuleRefusal::CashSessions { open, waiting } => {
                    open_sessions(t, open, waiting).unwrap_or_default()
                }
                ModuleRefusal::SalesNeedCash => t.get("modules-error-sales-need-cash"),
                ModuleRefusal::CashHoldsSales => t.get("modules-error-cash-holds-sales"),
                ModuleRefusal::OpenCopies(open) => copies_open(t, open),
                ModuleRefusal::WaitingMessages(waiting) => messages_wait(t, waiting),
                ModuleRefusal::PatronsAtHome(patrons) => patrons_at_home(t, patrons),
                ModuleRefusal::OpenRecalls(open) => open_recalls(t, open).unwrap_or_default(),
                ModuleRefusal::OpenBookings(open) => open_bookings(t, open).unwrap_or_default(),
                ModuleRefusal::OpenRequests(open) => open_requests(t, open).unwrap_or_default(),
                ModuleRefusal::CourseRules(items) => rules_in_force(t, items).unwrap_or_default(),
            };
            page(&state, &session, port, Some(module), None, Some(said)).await
        }
        Ok(Err(ModuleError::Denied)) => crate::refusal::lacks(&[Permission::System]),
        _ => unavailable(),
    }
}

/// A change, as a line of the History (item 25).
pub(crate) fn said(t: &I18n, module: Module, on: bool) -> String {
    let key = if on {
        "trail-modules-on"
    } else {
        "trail-modules-off"
    };
    t.get_with(key, "module", &t.get(name_key(module)))
}
