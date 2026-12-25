// SPDX-License-Identifier: GPL-3.0-or-later
//! The columns and the order in which each staff account sees each list
//! (docs/specs/interface/account-preferences.md, items 16 to 24).
//!
//! A list says in its own template what may be chosen: a [`MARK`] before its table, and
//! `data-col` with the key of the name on each heading that may be left out. This module
//! draws the form in place of the mark on the way out, so a list needs nothing else.

use std::collections::BTreeSet;

use askama::Template;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Router};
use elzevir_app::staff::StaffId;
use elzevir_app::staff_preferences::{ListView, ListViewSaved};
use elzevir_web_templates::{I18n, ListChoices, ListColumn};

use crate::AppState;
use crate::active_branch::back_to;
use crate::personal_nav::pinnable;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;

/// Where the form is sent.
const PATH: &str = "/equipe/preferencias/lista";

/// Where the browser goes on the list after a saving: the form's own heading.
const ANCHOR: &str = "colunas";

/// Where a list whose columns may be chosen wants the form.
const MARK: &str = "<div data-list-choices></div>";

/// The same, on a list whose order may be kept too.
const MARK_WITH_ORDER: &str = r#"<div data-list-choices="ordem"></div>"#;

/// The parameter that names the order in the address of every list.
const ORDER: &str = "ordem";

/// The field with the order the account keeps, on a page that shows another.
const KEPT_ORDER: &str = "guardada";

/// Most columns a form names; the widest list has 16.
const MAX_COLUMNS: usize = 40;

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PATH, post(save))
}

/// Where a list opened by its bare address goes, when the account keeps an order for it
/// (item 19). An address that says anything of its own is left as it is.
pub(crate) fn kept_order(
    state: &AppState,
    headers: &HeaderMap,
    method: &Method,
    uri: &Uri,
) -> Option<String> {
    if method != Method::GET || uri.query().is_some() || !uri.path().starts_with("/equipe/") {
        return None;
    }
    let session = current_session(state, headers)?;
    let order = session.lists.get(uri.path())?.order.as_deref()?;
    Some(format!("{}?{ORDER}={order}", uri.path()))
}

/// `page` with the form in place of its mark, and with the columns the account left out
/// marked on the table for the style sheet; `None` when the page has no mark.
pub(crate) fn drawn(
    page: &str,
    address: &str,
    state: &AppState,
    session: &ActiveSession,
) -> Option<String> {
    let (at, mark) = [MARK, MARK_WITH_ORDER]
        .into_iter()
        .find_map(|mark| page.find(mark).map(|at| (at, mark)))?;
    let (path, query) = address.split_once('?').unwrap_or((address, ""));
    pinnable(path, |screen| (screen.allowed)(state, session))?;
    let rest = page.get(at + mark.len()..)?;
    // A list that is no table has an order to keep and no columns.
    let table = rest.find("<table").map_or(0, |at| at + "<table".len());
    let head = rest.get(table..)?;
    let head = head.get(..head.find("</thead>").unwrap_or(0))?;
    let kept = session.lists.get(path).cloned().unwrap_or_default();
    let columns = columns(&state.inner.i18n, head, &kept.hidden);
    let hidden: Vec<String> = columns
        .iter()
        .filter(|column| !column.shown)
        .map(|column| column.place.to_string())
        .collect();
    let order = (mark == MARK_WITH_ORDER)
        .then(|| order_in(query))
        .flatten()
        .map(|order| (order, kept.order.as_deref() == Some(order)));
    let order_elsewhere = kept
        .order
        .as_deref()
        .filter(|kept| order_in(query) != Some(*kept));
    if columns.is_empty() && order.is_none() && order_elsewhere.is_none() {
        return None;
    }
    let form = ListChoices {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        action: PATH,
        list: path,
        back: address,
        hidden: u64::try_from(hidden.len()).unwrap_or(u64::MAX),
        columns,
        order,
        order_elsewhere,
    }
    .render()
    .ok()?;
    let mut drawn = String::with_capacity(page.len() + form.len() + 64);
    drawn.push_str(page.get(..at)?);
    drawn.push_str(&form);
    drawn.push_str(rest.get(..table)?);
    if !hidden.is_empty() {
        drawn.push_str(" data-hide=\"");
        drawn.push_str(&hidden.join(" "));
        drawn.push('"');
    }
    drawn.push_str(rest.get(table..)?);
    Some(drawn)
}

/// The columns of the table heading `head` that may be left out, with their places counted
/// over every column, so one that shows only to some accounts moves nothing.
fn columns(t: &I18n, head: &str, hidden: &BTreeSet<String>) -> Vec<ListColumn> {
    head.split("<th")
        .skip(1)
        // `<thead` opens like a heading.
        .filter(|cell| cell.starts_with([' ', '>']))
        .zip(1..)
        .filter_map(|(cell, place)| {
            let (tag, _) = cell.split_once('>')?;
            let (_, key) = tag.split_once(r#"data-col=""#)?;
            let (key, _) = key.split_once('"')?;
            Some(ListColumn {
                name: t.get(key),
                shown: !hidden.contains(key),
                key: key.to_owned(),
                place,
            })
        })
        .collect()
}

/// The order an address names, when it is one that could be kept.
fn order_in(query: &str) -> Option<&str> {
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(ORDER)?.strip_prefix('='))
        .filter(|order| is_name(order))
}

/// Reads the lists the account changed into its sessions at the sign-in. Without them the
/// lists are as everyone sees them: none is needed to work (item 4).
pub(crate) async fn load(state: &AppState, staff: StaffId) {
    let Some(accounts) = state.staff_navigations.clone() else {
        return;
    };
    let read = tokio::task::spawn_blocking(move || accounts.list_views(staff)).await;
    if let Ok(Ok(lists)) = read {
        state.inner.sessions.see_lists(staff, &lists);
    }
}

/// Whether `text` has the shape of a column's key or of an order's name.
fn is_name(text: &str) -> bool {
    (1..=60).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// What the form asks for; `None` when it holds what the page never sends.
fn asked(pairs: &[(String, String)]) -> Option<ListView> {
    let all = |name: &'static str| {
        pairs
            .iter()
            .filter(move |(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    if all("padrao").next().is_some() {
        return Some(ListView::default());
    }
    let shown: BTreeSet<&str> = all("coluna").collect();
    // What is stored is what was left out, so a column that a later version brings shows.
    let hidden: BTreeSet<String> = all("oferecida")
        .filter(|column| !shown.contains(column))
        .map(str::to_owned)
        .collect();
    // Without a new order the one kept stays, on a page that shows another.
    let order = all(ORDER).chain(all(KEPT_ORDER)).next().map(str::to_owned);
    let sound =
        hidden.len() <= MAX_COLUMNS && hidden.iter().chain(order.iter()).all(|name| is_name(name));
    sound.then_some(ListView { hidden, order })
}

/// `POST /equipe/preferencias/lista`: keeps how the account sees one list, and goes back
/// to it.
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let field = |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map_or("", |(_, value)| value.as_str())
    };
    if !tokens_match(&session.csrf, field("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(accounts) = state.staff_navigations.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let list = field("lista");
    let Some(screen) = pinnable(list, |screen| (screen.allowed)(&state, &session)) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(view) = asked(&pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let staff = session.identity.id;
    let saved = ListViewSaved {
        staff,
        list: screen.route.to_owned(),
        view: view.clone(),
    };
    let stored = tokio::task::spawn_blocking(move || accounts.save_list_view(saved)).await;
    if !matches!(stored, Ok(Ok(()))) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    state.inner.sessions.see_list(staff, screen.route, &view);
    let back = field("volta");
    let back = if back.split('?').next() == Some(screen.route) {
        back_to(back)
    } else {
        screen.route
    };
    Redirect::to(&format!("{back}#{ANCHOR}")).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(sent: &[(&str, &str)]) -> Vec<(String, String)> {
        sent.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn what_is_kept_is_what_was_left_out() {
        let view = asked(&pairs(&[
            ("oferecida", "overdue-late"),
            ("coluna", "overdue-late"),
            ("oferecida", "waiting-barcode"),
            ("ordem", "titulo"),
        ]))
        .unwrap();
        assert_eq!(view.hidden, BTreeSet::from(["waiting-barcode".to_owned()]));
        assert_eq!(view.order.as_deref(), Some("titulo"));
        let elsewhere = asked(&pairs(&[("guardada", "titulo")])).unwrap();
        assert_eq!(elsewhere.order.as_deref(), Some("titulo"));
        let changed = asked(&pairs(&[("guardada", "titulo"), ("ordem", "vencimento")])).unwrap();
        assert_eq!(changed.order.as_deref(), Some("vencimento"));
        let standard = pairs(&[("oferecida", "overdue-late"), ("padrao", "1")]);
        assert_eq!(asked(&standard), Some(ListView::default()));
        assert_eq!(asked(&pairs(&[("oferecida", "a b")])), None);
        assert_eq!(asked(&pairs(&[("ordem", "x&y=1")])), None);
    }

    #[test]
    fn an_order_is_read_from_the_address_whole() {
        assert_eq!(order_in("de=1&ordem=titulo&pagina=2"), Some("titulo"));
        assert_eq!(order_in("desordem=titulo"), None);
        assert_eq!(order_in("ordem=%22"), None);
        assert_eq!(order_in(""), None);
    }

    #[test]
    fn places_count_the_columns_that_cannot_be_left_out() {
        let t = I18n::english().unwrap();
        let head = r#"<thead><tr><th scope="col"></th><th scope="col">Title</th>
            <th scope="col" data-col="overdue-late">Late</th></tr>"#;
        let columns = columns(&t, head, &BTreeSet::from(["overdue-late".to_owned()]));
        let places: Vec<_> = columns.iter().map(|one| (one.place, one.shown)).collect();
        assert_eq!(places, [(3, false)]);
    }

    /// Every list with the form, by its screen.
    const LISTS: [(&str, &str); 15] = [
        (
            "/equipe/circulacao/atrasados",
            include_str!("../../elzevir-web-templates/templates/staff_overdue_loans.html"),
        ),
        (
            "/equipe/leitores/vencimentos",
            include_str!("../../elzevir-web-templates/templates/staff_enrolments_ending.html"),
        ),
        (
            "/equipe/circulacao/filas",
            include_str!("../../elzevir-web-templates/templates/staff_hold_queues.html"),
        ),
        (
            "/equipe/circulacao/separar",
            include_str!("../../elzevir-web-templates/templates/staff_holds_to_pull.html"),
        ),
        (
            "/equipe/circulacao/aguardando",
            include_str!("../../elzevir-web-templates/templates/staff_waiting_holds.html"),
        ),
        (
            "/equipe/circulacao/transferencias",
            include_str!("../../elzevir-web-templates/templates/staff_transfers.html"),
        ),
        (
            "/equipe/circulacao/notas",
            include_str!("../../elzevir-web-templates/templates/staff_loan_notes.html"),
        ),
        (
            "/equipe/acervo/exemplares",
            include_str!("../../elzevir-web-templates/templates/staff_items_found.html"),
        ),
        (
            "/equipe/acervo/a-catalogar",
            include_str!("../../elzevir-web-templates/templates/staff_desk_records.html"),
        ),
        (
            "/equipe/aquisicao/notas-fiscais",
            include_str!("../../elzevir-web-templates/templates/staff_invoices.html"),
        ),
        (
            "/equipe/aquisicao/pedidos-atrasados",
            include_str!("../../elzevir-web-templates/templates/staff_late_orders.html"),
        ),
        (
            "/equipe/aquisicao/linhas",
            include_str!("../../elzevir-web-templates/templates/staff_order_line_search.html"),
        ),
        (
            "/equipe/aquisicao/doacoes",
            include_str!("../../elzevir-web-templates/templates/staff_gift_entries.html"),
        ),
        (
            "/equipe/periodicos/assinaturas",
            include_str!("../../elzevir-web-templates/templates/staff_subscriptions.html"),
        ),
        (
            "/equipe/periodicos/vencimentos",
            include_str!("../../elzevir-web-templates/templates/staff_expiry_worklist.html"),
        ),
    ];

    #[test]
    fn each_list_is_a_screen_and_names_its_columns_in_the_texts() {
        let t = I18n::english().unwrap();
        for (route, template) in LISTS {
            assert!(pinnable(route, |_| true).is_some(), "{route}");
            let marks = template.matches("data-list-choices").count();
            assert_eq!(marks, 1, "{route}");
            let mark = template.find("<div data-list-choices").unwrap();
            assert!(
                template.get(mark..).unwrap().starts_with(MARK)
                    || template.get(mark..).unwrap().starts_with(MARK_WITH_ORDER),
                "{route}"
            );
            // The form cannot stand inside another.
            let before = template.get(..mark).unwrap();
            assert_eq!(
                before.matches("<form").count(),
                before.matches("</form>").count(),
                "{route}"
            );
            for named in template.split(r#"data-col=""#).skip(1) {
                let (key, _) = named.split_once('"').unwrap();
                if key.starts_with("{{") {
                    continue;
                }
                assert!(is_name(key), "{route}: {key}");
                assert_ne!(t.get(key), key, "{route}: {key}");
            }
        }
    }
}
