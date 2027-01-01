// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of a register of the library (docs/specs/catalog/history.md, section 13): one
//! page for all of them, and the link to it at the end of each screen that changes one. Who may
//! open it, and what it is called, are the register's own screen's.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::trail::TRAIL_PAGE_SIZE;
use elzevir_app::trail::registers::{Register, registered};
use elzevir_web_templates::{I18n, StaffEntityTrail};

use crate::patron_trail::TrailQuery;
use crate::screens::Screen;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::staff_bar::declared;
use crate::trail_lines::Words;
use crate::{AppState, render};

/// Where a register is changed.
struct Kept {
    /// The register's name in the address.
    key: &'static str,
    /// The screens that change it; `/*` at the end takes those under the address too. The
    /// first one says who may open the History, and names the register.
    screens: &'static [&'static str],
    /// Where the History leads back to, when the first screen's address asks a number.
    list: Option<&'static str>,
}

const fn kept(key: &'static str, screens: &'static [&'static str]) -> Kept {
    Kept {
        key,
        screens,
        list: None,
    }
}

const VENDORS: &str = "/equipe/aquisicao/fornecedores";

/// Every register, by its own order in the application.
const KEPT: &[Kept] = &[
    kept("noticeboard", &["/equipe/mural/nova", "/equipe/mural/{id}"]),
    kept("contents", &["/equipe/conteudo/*"]),
    kept("library-lists", &["/equipe/listas/*"]),
    kept("branches-and-places", &["/equipe/admin/cadastros"]),
    kept("stocktaking", &["/equipe/acervo/inventario/*"]),
    kept("currencies", &["/equipe/aquisicao/moedas"]),
    kept("purchase-fields", &["/equipe/aquisicao/campos/*"]),
    kept(
        "invoice-adjustments",
        &["/equipe/aquisicao/motivos-de-ajuste"],
    ),
    kept(
        "order-cancellation-reasons",
        &["/equipe/aquisicao/motivos-de-cancelamento"],
    ),
    kept(
        "vendor-payment-methods",
        &["/equipe/aquisicao/formas-de-pagamento"],
    ),
    kept(
        "order-sheet-models",
        &["/equipe/aquisicao/modelos-de-planilha/*"],
    ),
    Kept {
        key: "basket-groups",
        screens: &[
            "/equipe/aquisicao/grupos/{id}",
            "/equipe/aquisicao/fornecedores/{id}/grupos/novo",
        ],
        list: Some(VENDORS),
    },
    Kept {
        key: "vendor-contracts",
        screens: &["/equipe/aquisicao/fornecedores/{id}/contratos"],
        list: Some(VENDORS),
    },
    kept("purchase-suggestions", &["/equipe/aquisicao/sugestoes/*"]),
    kept("suggestion-reasons", &["/equipe/aquisicao/motivos"]),
    kept("hold-cancellation-reasons", &["/equipe/circulacao/motivos"]),
    kept(
        "payment-methods",
        &["/equipe/circulacao/formas-de-pagamento"],
    ),
    kept("restriction-types", &["/equipe/circulacao/restricoes"]),
    kept("status-names", &["/equipe/circulacao/situacoes"]),
    kept("notice-texts", &["/equipe/admin/avisos"]),
    kept("print-settings", &["/equipe/etiquetas/*"]),
    kept("label-batches", &["/equipe/etiquetas/lotes/*"]),
    kept("card-batches", &["/equipe/etiquetas/lotes/carteirinhas/*"]),
    kept(
        "missed-searches",
        &["/equipe/portal/buscas-sem-resultado/*"],
    ),
    kept("page-problems", &["/equipe/portal/problemas"]),
    kept("patron-fields", &["/equipe/leitores/campos"]),
    kept("patron-template", &["/equipe/leitores/modelo"]),
    kept("guarantor-relationships", &["/equipe/leitores/categorias"]),
    kept(
        "serial-frequencies-and-patterns",
        &[
            "/equipe/periodicos/frequencias/*",
            "/equipe/periodicos/padroes/*",
        ],
    ),
    kept("cancelled-imports", &["/equipe/acervo/importar/todos"]),
    kept("patron-batches", &["/equipe/leitores/lotes/*"]),
    kept("discharge-classes", &["/equipe/leitores/quitacoes/turma/*"]),
    kept("server-discovery", &["/equipe/admin/servidores/descobrir"]),
    Kept {
        key: "deposits",
        screens: &[
            "/equipe/repositorio/{deposit}",
            "/equipe/acervo/instancia/{instance}/deposito",
        ],
        list: Some("/equipe/acervo"),
    },
];

/// The address before the `/*` of a screen that takes those under it too.
fn address_of(screen: &'static str) -> &'static str {
    screen.strip_suffix("/*").unwrap_or(screen)
}

impl Kept {
    /// Whether the screen at `route` changes the register.
    fn changes(&self, route: &str) -> bool {
        self.screens.iter().any(|screen| {
            let address = address_of(screen);
            route == address
                || (address != *screen
                    && (route.strip_prefix(address)).is_some_and(|rest| rest.starts_with('/')))
        })
    }

    /// The screen that says who may open the History, and what it is called.
    fn screen(&self) -> Option<&'static Screen> {
        declared(address_of(self.screens.first()?))
    }

    fn list(&self) -> Option<&'static Screen> {
        self.list.map_or_else(|| self.screen(), declared)
    }

    fn address(&self) -> String {
        format!("/equipe/historico/{}", self.key)
    }
}

/// `page`, which `screen` answers, with the way to the History of each register it changes at
/// the end of its content.
pub(crate) fn with_history(
    page: String,
    screen: &Screen,
    (state, session): (&AppState, &ActiveSession),
) -> String {
    let t = &state.inner.i18n;
    let links: String = (KEPT.iter())
        .filter(|kept| kept.changes(screen.route))
        .filter_map(|kept| Some((kept, kept.screen()?)))
        .filter(|(_, own)| (own.allowed)(state, session))
        .map(|(kept, own)| link(t, &kept.address(), own))
        .collect();
    let Some((content, after)) = (!links.is_empty())
        .then(|| page.rsplit_once(CONTENT_END))
        .flatten()
    else {
        return page;
    };
    [content, &links, CONTENT_END, after].concat()
}

/// Where the page's own content ends.
const CONTENT_END: &str = "</main>";

/// The words are the language file's own, with no text of a person in them.
fn link(t: &I18n, address: &str, own: &Screen) -> String {
    let words = t.get_with("trail-register-link", "name", &t.get(own.name_key));
    format!("<p class=\"entity-history-link\"><a href=\"{address}\">{words}</a></p>\n")
}

/// The addresses of this module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/historico/{register}", get(history))
}

/// `GET /equipe/historico/{register}`.
async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(register): Path<String>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let kept = KEPT.iter().find(|kept| kept.key == register);
    let (Some(kept), Some(register)) = (kept, Register::of_key(&register)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (Some(own), Some(list), Some(trail)) = (kept.screen(), kept.list(), state.trail.clone())
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // What belongs to a module that is off never was here (modules.md, item 18).
    if !state.modules.has_hub(own.hub) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !(own.allowed)(&state, &session) {
        return crate::refusal::lacking(&session, |session| (own.allowed)(&state, session));
    }
    let page = query.page();
    let read = tokio::task::spawn_blocking(move || {
        let offset = (page - 1).saturating_mul(TRAIL_PAGE_SIZE);
        Arc::clone(&trail).of_kinds(register.kinds, offset, TRAIL_PAGE_SIZE)
    });
    let Ok(Ok(read)) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let words = Words::plain(t);
    let number = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
    render(&StaffEntityTrail {
        t,
        scope: "",
        about: t.get(own.name_key),
        back: (
            list.route.to_owned(),
            t.get_with("trail-register-back", "name", &t.get(list.name_key)),
        ),
        hint: t.get("trail-register-hint"),
        lines: (read.entries.iter())
            .map(|entry| words.line(entry, registered(entry)))
            .collect(),
        total: number(read.total),
        page: number(page),
        pages: number(read.total.div_ceil(TRAIL_PAGE_SIZE).max(1)),
        address: kept.address(),
    })
}

#[cfg(test)]
mod tests {
    use elzevir_app::trail::registers::REGISTERS;

    use super::*;

    #[test]
    fn every_register_has_a_screen_and_a_way_back() {
        let kept: Vec<&str> = KEPT.iter().map(|kept| kept.key).collect();
        let named: Vec<&str> = REGISTERS.iter().map(|one| one.key).collect();
        assert_eq!(kept, named);
        for kept in KEPT {
            for screen in kept.screens {
                assert!(declared(address_of(screen)).is_some(), "{screen}");
            }
            let list = kept.list().unwrap();
            assert!(!list.route.contains('{'), "{} leads nowhere", kept.key);
        }
    }

    #[test]
    fn a_screen_shows_the_registers_it_changes() {
        let of = |route: &str| -> Vec<&str> {
            (KEPT.iter())
                .filter(|kept| kept.changes(route))
                .map(|kept| kept.key)
                .collect()
        };
        assert_eq!(of("/equipe/aquisicao/moedas"), ["currencies"]);
        assert_eq!(of("/equipe/aquisicao/campos/novo"), ["purchase-fields"]);
        assert_eq!(
            of("/equipe/etiquetas/lotes/carteirinhas/{id}"),
            ["print-settings", "label-batches", "card-batches"]
        );
        // Only the page of the categories, and not each one's, which have a History.
        assert_eq!(
            of("/equipe/leitores/categorias"),
            ["guarantor-relationships"]
        );
        assert_eq!(of("/equipe/leitores/categorias/{id}/idades"), [""; 0]);
        assert_eq!(of("/equipe/listas-de-outros"), [""; 0]);
    }
}
