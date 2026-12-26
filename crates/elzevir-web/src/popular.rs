// SPDX-License-Identifier: GPL-3.0-or-later
//! The most borrowed and the most held titles on the OPAC (docs/specs/opac/showcases-of-use.md):
//! the page `/popular`, the titles of the showcases, and the library's choice of having the
//! page, a form of its own on the page of what the public sees.

use std::sync::Arc;

use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Router, body::Body};
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogChoiceKey, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, last_choice,
};
use elzevir_app::opac_lists::popular_rows;
use elzevir_app::popular::{PopularTitles, Use, UseAsked, UseCounts, UsePeriod};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_web_templates::{ContentChoice, I18n, OnOrderView, OpacPopular};
use serde::Deserialize;

use crate::catalog_settings::open;
use crate::opac::{BesideRows, result_line};
use crate::patrons::today;
use crate::security::tokens_match;
use crate::{AppState, opac_rules, render};

/// The address of the page.
pub(crate) const PAGE: &str = "/popular";

/// The address of the choice's form.
const CHOICE: &str = "/equipe/admin/visibilidade/populares";

/// The page and the form of its choice.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PAGE, get(page))
        .route(CHOICE, post(change))
        .merge(opac_rules::own_searches::routes())
}

impl AppState {
    /// Connects the counts of the use of the titles, and links the OPAC bar to their page
    /// while the library has it. Call it after the catalog settings are connected.
    #[must_use]
    pub fn with_popular_titles(self, counts: Arc<dyn UseCounts>) -> Self {
        self.inner
            .popular
            .get_or_init(|| Arc::new(PopularTitles::new(counts)));
        // A choice that cannot be read leaves the link out until the next change.
        let shown = self
            .catalog_settings
            .as_ref()
            .and_then(|store| store.catalog_settings().ok())
            .is_some_and(|settings| settings.popular_titles);
        self.inner.i18n.set_popular_page(shown);
        self
    }
}

/// The most used titles of `asked` as counted today; none when they cannot be counted. It
/// reads the database, so it is called where blocking is allowed.
pub(crate) fn most_used(state: &AppState, asked: UseAsked) -> Option<Arc<[InstanceId]>> {
    state.inner.popular.get()?.read(asked, today(state)).ok()
}

/// The page's address for `what` in `period`, when the library has the page.
pub(crate) fn address(state: &AppState, what: Use, period: UsePeriod) -> Option<String> {
    state
        .inner
        .i18n
        .popular_page()
        .then(|| format!("{PAGE}?by={}&months={}", what.as_str(), period.months()))
}

/// The Fluent key of a use.
const fn use_key(what: Use) -> &'static str {
    match what {
        Use::Borrowed => "popular-borrowed",
        Use::Held => "popular-held",
    }
}

/// The name of a period.
pub(crate) fn period_text(t: &I18n, period: UsePeriod) -> String {
    t.get_numbers("popular-months", &[("count", u64::from(period.months()))])
}

/// The name of a source of a showcase: "Most borrowed, last 3 months".
pub(crate) fn source_text(t: &I18n, what: Use, period: UsePeriod) -> String {
    let use_text = t.get(use_key(what));
    format!("{use_text}, {}", period_text(t, period))
}

/// Query string of the page. What it does not know shows the page as it starts.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Params {
    #[serde(default)]
    by: String,
    #[serde(default)]
    months: String,
    #[serde(default)]
    branch: String,
}

/// `GET /popular` (items 5 to 7); 404 while the library does not have it.
pub(crate) async fn page(State(state): State<AppState>, Query(params): Query<Params>) -> Response {
    if !state.inner.i18n.popular_page() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let worker = state.clone();
    let what = Use::from_name(&params.by).unwrap_or(Use::Borrowed);
    let period = params
        .months
        .parse()
        .ok()
        .and_then(UsePeriod::of_months)
        .unwrap_or(UsePeriod::Quarter);
    let read = tokio::task::spawn_blocking(move || {
        let opac = &worker.inner.opac;
        let branches = opac.catalog.codes().map(|codes| codes.branches).ok()?;
        let branch = params
            .branch
            .parse()
            .ok()
            .map(BranchId)
            .filter(|branch| branches.iter().any(|known| known.id == *branch));
        let asked = UseAsked {
            what,
            period,
            branch,
        };
        let titles = most_used(&worker, asked)?;
        let rows = popular_rows(&*opac.index, &*opac.catalog, &titles).ok()?;
        let shown: Vec<InstanceId> = rows.iter().map(|row| row.hit.instance).collect();
        let beside = BesideRows::of(&worker, &shown);
        Some((branches, branch, rows, beside))
    })
    .await;
    let Ok(Some((branches, branch, rows, beside))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let mut places = vec![ContentChoice {
        value: String::new(),
        label: t.get("popular-every-branch"),
        selected: branch.is_none(),
    }];
    places.extend(branches.into_iter().map(|known| ContentChoice {
        value: known.id.0.to_string(),
        selected: branch == Some(known.id),
        label: known.name,
    }));
    render(&OpacPopular {
        t,
        uses: Use::ALL
            .into_iter()
            .map(|each| ContentChoice {
                value: each.as_str().to_owned(),
                label: t.get(use_key(each)),
                selected: each == what,
            })
            .collect(),
        periods: UsePeriod::ALL
            .into_iter()
            .map(|each| ContentChoice {
                value: each.months().to_string(),
                label: period_text(t, each),
                selected: each == period,
            })
            .collect(),
        // With one branch there is nothing to choose.
        branches: if places.len() > 2 { places } else { Vec::new() },
        rows: rows.iter().map(|row| result_line(row, &beside)).collect(),
    })
}

/// The form of the choice; `None` when it cannot be read. It reads the database, so it is
/// called where blocking is allowed.
pub(crate) fn view(state: &AppState) -> Option<OnOrderView> {
    let store = state.catalog_settings.as_ref()?;
    state.inner.popular.get()?;
    let settings = store.catalog_settings().ok()?;
    let changes = store.choice_changes().ok()?;
    let t = &state.inner.i18n;
    Some(OnOrderView {
        row_version: settings.row_version,
        on: settings.popular_titles,
        titles: t.get("popular-choice-hint"),
        last: last_choice(&changes, CatalogChoiceKey::PopularTitles)
            .map(|last| crate::bin_period::last_text(t, &last)),
    })
}

/// The fields the form posts.
#[derive(Deserialize)]
pub(crate) struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    /// `sim` or `nao`.
    #[serde(default)]
    mostra: String,
    /// The button: `salvar` or `desfazer`.
    #[serde(default)]
    acao: String,
}

/// `POST /equipe/admin/visibilidade/populares`: saves the choice, or undoes its last change.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response<Body> {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor = session.identity.id;
    let row_version = fields.row_version;
    let saved = tokio::task::spawn_blocking(move || {
        let choice = match (fields.acao.as_str(), fields.mostra.as_str()) {
            ("salvar", "sim") => CatalogChoice::PopularTitles(true),
            ("salvar", "nao") => CatalogChoice::PopularTitles(false),
            // What the last change replaced: another change since raised the version.
            ("desfazer", _) => {
                match last_choice(&store.choice_changes()?, CatalogChoiceKey::PopularTitles) {
                    Some(last) => last.before,
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        let command = CatalogSettingsCommand::Choose {
            choice,
            row_version,
        };
        let shown = matches!(choice, CatalogChoice::PopularTitles(true));
        store.change(actor, command).map(|()| Some(shown))
    })
    .await;
    match saved {
        Ok(Ok(Some(shown))) => {
            state.inner.i18n.set_popular_page(shown);
            Redirect::to(&format!("{}?feito=populares", opac_rules::PAGE)).into_response()
        }
        Ok(Ok(None)) => StatusCode::BAD_REQUEST.into_response(),
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            let message = state.inner.i18n.get("opac-on-order-error-stale");
            opac_rules::refused_page(&state, &headers, message).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
