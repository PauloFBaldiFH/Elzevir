// SPDX-License-Identifier: GPL-3.0-or-later
//! Interlibrary loan: the partner libraries, the requests, their batches, and what patrons ask on
//! the OPAC (docs/specs/circulation/interlibrary-loan.md, sections 2, 3 and 6).

use std::sync::Arc;

use axum::Router;
use axum::routing::{any, get, post};
use elzevir_app::interlibrary::InterlibraryCommand;
use elzevir_app::interlibrary::requests::{CameBack, PartnerBook, Place};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{I18n, Notice};

use crate::AppState;
use crate::session::ActiveSession;

mod batches;
mod costs;
mod messages;
pub(crate) mod partner_mail;
mod partner_system;
mod partner_told;
mod partners;
pub(crate) mod portal;
pub(crate) mod requests;
mod sendings;
mod system_ask;
pub(crate) mod words;

pub(crate) use costs::charge_about;

/// The list of partners; the others are under it.
pub(crate) const PARTNERS: &str = "/equipe/circulacao/parceiras";

/// The queue of the requests; the others are under it.
pub(crate) const REQUESTS: &str = "/equipe/circulacao/emprestimo-entre-bibliotecas";

/// The batches of requests; the others are under it.
pub(crate) const BATCHES: &str = "/equipe/circulacao/emprestimo-entre-bibliotecas/lotes";

/// What the patron asked, on the OPAC; the others are under it.
pub(crate) const OWN: &str = "/conta/pedidos-a-outras-bibliotecas";

/// The addresses of the interlibrary loans.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/circulacao/parceiras", get(partners::all))
        .route(
            "/equipe/circulacao/parceiras/nova",
            get(partners::new).post(partners::add),
        )
        .route(
            "/equipe/circulacao/parceiras/{partner}",
            get(partners::show).post(partners::change),
        )
        .route(
            "/equipe/circulacao/parceiras/{partner}/historico",
            get(partners::history),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas",
            get(requests::queue),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/nova",
            get(requests::new).post(requests::create),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/{request}",
            get(requests::show).post(requests::act),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/{request}/alterar",
            get(requests::edit).post(requests::change),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/{request}/pedir-por-email",
            get(partner_mail::show).post(partner_mail::send),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/{request}/pedir-pelo-sistema",
            get(system_ask::show).post(system_ask::send),
        )
        .route(
            "/equipe/circulacao/parceiras/{partner}/sistema",
            get(partner_system::show).post(partner_system::act),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/{request}/historico",
            get(requests::history),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/lotes",
            get(batches::all),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/lotes/novo",
            get(batches::new).post(batches::add),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/lotes/{batch}",
            get(batches::show).post(batches::change),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/lotes/{batch}/pedir",
            get(batches::fill_form).post(batches::fill),
        )
        .route(
            "/equipe/circulacao/emprestimo-entre-bibliotecas/lotes/{batch}/historico",
            get(batches::history),
        )
        .route("/iso18626", any(messages::hear))
        .route("/conta/pedidos-a-outras-bibliotecas", get(portal::list))
        .route(
            "/conta/pedidos-a-outras-bibliotecas/nova",
            get(portal::new).post(portal::ask),
        )
        .route(
            "/conta/pedidos-a-outras-bibliotecas/{request}/desistir",
            post(portal::give_up),
        )
        .route(
            "/conta/pedidos-a-outras-bibliotecas/{request}/nota",
            post(portal::say),
        )
}

/// Whether the operator keeps the partner libraries.
pub(crate) fn keeps_partners(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.partners().is_some() && session.identity.can(Permission::InterlibraryPartners)
}

/// Whether the operator handles the requests (item 26).
pub(crate) fn handles_requests(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.requests().is_some() && session.identity.can(Permission::InterlibraryRequests)
}

/// Whether the operator sees them; who handles them does.
pub(crate) fn sees_requests(state: &AppState, session: &ActiveSession) -> bool {
    handles_requests(state, session)
        || (state.modules.requests().is_some()
            && session.identity.can(Permission::InterlibraryView))
}

/// What a command did, for the History (items 13 and 29); `asked` is the name of the partner
/// it asked, or whose answer it keeps.
pub(crate) fn logged(t: &I18n, command: &InterlibraryCommand, asked: Option<&str>) -> String {
    match command {
        InterlibraryCommand::Partner(command) => partners::logged(t, command),
        InterlibraryCommand::Request(command) => words::logged(t, command, asked),
        InterlibraryCommand::Copy(command) => crate::copies::logged(t, command),
        InterlibraryCommand::Own(command) => words::logged_own(t, command),
        InterlibraryCommand::Batch(command) => batches::logged(t, command),
        InterlibraryCommand::Heard(heard) => {
            let number = heard.partner.0.to_string();
            t.get_texts(
                "trail-ill-heard",
                &[
                    ("partner", asked.unwrap_or(&number)),
                    ("news", &messages::news(t, heard.says.news)),
                ],
            )
        }
    }
}

/// What the desk does with the book of a partner it has just read (item 38).
pub(crate) fn at_the_desk(t: &I18n, book: &PartnerBook) -> Notice {
    let number = book.request.0.to_string();
    let key = match book.place {
        Place::Waits => "checkin-partner-book-waits",
        Place::Lent | Place::Back => "checkin-partner-book",
    };
    crate::circulation::refused(
        t.get_texts(key, &[("partner", &book.partner), ("number", &number)]),
    )
}

/// Our book the desk has just read, back from a partner (item 45).
pub(crate) fn came_back(t: &I18n, book: &CameBack) -> Notice {
    let number = book.request.0.to_string();
    let (partner, number) = (("partner", book.partner.as_str()), ("number", &*number));
    match book.late_since {
        None => crate::circulation::ok(t.get_texts("checkin-from-partner", &[partner, number])),
        Some(due) => {
            let day = crate::patrons::shown(t, due);
            let said = [partner, number, ("day", &day)];
            crate::circulation::refused(t.get_texts("checkin-from-partner-late", &said))
        }
    }
}

/// Whose the record `instance` is, for the pages of the catalog, when a partner library lent
/// the book (item 33). When it cannot be read, the page goes without it.
pub(crate) async fn lender(state: &AppState, instance: InstanceId) -> Option<String> {
    let port = Arc::clone(state.modules.requests()?);
    let book = tokio::task::spawn_blocking(move || port.lender(instance))
        .await
        .ok()?
        .ok()??;
    let number = book.request.0.to_string();
    Some(state.inner.i18n.get_texts(
        "ill-lender-book",
        &[("partner", &book.partner), ("number", &number)],
    ))
}
