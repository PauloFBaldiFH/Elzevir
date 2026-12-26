// SPDX-License-Identifier: GPL-3.0-or-later
//! Who may report a mistake in a record (docs/specs/opac/record-reports.md, item 1) or a
//! problem in a page (docs/specs/opac/page-problems.md, item 1): two forms alike on the page
//! of what the public sees.

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogChoiceKey, CatalogSettings, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, last_choice,
};
use elzevir_app::record_reports::WhoReports;
use elzevir_web_templates::{I18n, WhoReportsView};
use serde::Deserialize;

use crate::catalog_settings::open;
use crate::security::tokens_match;
use crate::{AppState, opac_rules};

/// One of the two choices.
#[derive(Clone, Copy)]
pub(crate) struct Asked {
    /// The address of its form.
    pub(crate) path: &'static str,
    /// Where it is on the page, and what the page says it saved.
    pub(crate) anchor: &'static str,
    key: CatalogChoiceKey,
    choice: fn(WhoReports) -> CatalogChoice,
    saved: fn(&CatalogSettings) -> WhoReports,
    title: &'static str,
    question: &'static str,
    anyone: &'static str,
}

/// Who may report a mistake in a record.
pub(crate) const RECORD_REPORTS: Asked = Asked {
    path: "/equipe/admin/visibilidade/erros",
    anchor: "erros",
    key: CatalogChoiceKey::RecordReports,
    choice: CatalogChoice::RecordReports,
    saved: |settings| settings.record_reports,
    title: "record-reports-title",
    question: "choice-record-reports",
    anyone: "record-reports-option-anyone",
};

/// Who may report a problem in a page.
pub(crate) const PAGE_PROBLEMS: Asked = Asked {
    path: "/equipe/admin/visibilidade/problemas",
    anchor: "problemas",
    key: CatalogChoiceKey::PageProblems,
    choice: CatalogChoice::PageProblems,
    saved: |settings| settings.page_problems,
    title: "page-problems-title",
    question: "choice-page-problems",
    anyone: "page-problems-option-anyone",
};

impl Asked {
    /// The Fluent key of an option.
    const fn option(self, who: WhoReports) -> &'static str {
        match who {
            WhoReports::Nobody => "record-reports-option-nobody",
            WhoReports::Patrons => "record-reports-option-patrons",
            WhoReports::Anyone => self.anyone,
        }
    }
}

/// The value in a word or two, as the History says it.
pub(crate) fn value_text(t: &I18n, who: WhoReports) -> String {
    t.get(match who {
        WhoReports::Nobody => "record-reports-value-nobody",
        WhoReports::Patrons => "record-reports-value-patrons",
        WhoReports::Anyone => "record-reports-value-anyone",
    })
}

/// The forms of the choices that can be read. It reads the database, so it is called where
/// blocking is allowed.
pub(crate) fn views(state: &AppState) -> Vec<WhoReportsView> {
    let mistakes = || state.record_reports()?.waiting_reports().ok();
    let problems = || state.page_problems()?.waiting_problems().ok();
    let mistakes =
        mistakes().and_then(|count| view(state, RECORD_REPORTS, "record-reports-total", count));
    let problems =
        problems().and_then(|count| view(state, PAGE_PROBLEMS, "page-problems-total", count));
    mistakes.into_iter().chain(problems).collect()
}

fn view(state: &AppState, asked: Asked, total: &str, waiting: u64) -> Option<WhoReportsView> {
    let store = state.catalog_settings.as_ref()?;
    let settings = store.catalog_settings().ok()?;
    let changes = store.choice_changes().ok()?;
    let t = &state.inner.i18n;
    Some(WhoReportsView {
        path: asked.path,
        anchor: asked.anchor,
        title: asked.title,
        question: asked.question,
        row_version: settings.row_version,
        options: WhoReports::ALL
            .into_iter()
            .map(|who| {
                let chosen = who == (asked.saved)(&settings);
                (who.as_str(), t.get(asked.option(who)), chosen)
            })
            .collect(),
        waiting: t.get_numbers(total, &[("count", waiting)]),
        last: last_choice(&changes, asked.key).map(|last| crate::bin_period::last_text(t, &last)),
    })
}

/// The fields the form posts.
#[derive(Deserialize)]
pub(crate) struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    quem: String,
    /// The button: `salvar` or `desfazer`.
    #[serde(default)]
    acao: String,
}

/// `POST /equipe/admin/visibilidade/erros`: saves the choice, or undoes its last change.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    save(&state, &headers, fields, RECORD_REPORTS)
        .await
        .map_or_else(|response| *response, |_| done(RECORD_REPORTS))
}

/// `POST /equipe/admin/visibilidade/problemas`: the same, with the link at the foot of the
/// OPAC from now on.
pub(crate) async fn change_problems(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    match save(&state, &headers, fields, PAGE_PROBLEMS).await {
        Ok(who) => {
            let offered = who != WhoReports::Nobody;
            state.inner.i18n.set_page_problems(offered);
            done(PAGE_PROBLEMS)
        }
        Err(response) => *response,
    }
}

fn done(asked: Asked) -> Response {
    Redirect::to(&format!("{}?feito={}", opac_rules::PAGE, asked.anchor)).into_response()
}

/// Saves the choice, or undoes its last change; the value now in force.
async fn save(
    state: &AppState,
    headers: &HeaderMap,
    fields: Fields,
    asked: Asked,
) -> Result<WhoReports, Box<Response>> {
    let (session, store) = open(state, headers)?;
    if !tokens_match(&session.csrf, &fields.csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    let actor = session.identity.id;
    let row_version = fields.row_version;
    let saved = tokio::task::spawn_blocking(move || {
        let choice = match (fields.acao.as_str(), WhoReports::from_text(&fields.quem)) {
            ("salvar", Some(who)) => (asked.choice)(who),
            // What the last change replaced: another change since raised the version.
            ("desfazer", _) => match last_choice(&store.choice_changes()?, asked.key) {
                Some(last) => last.before,
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        let (CatalogChoice::RecordReports(now) | CatalogChoice::PageProblems(now)) = choice else {
            return Ok(None);
        };
        let command = CatalogSettingsCommand::Choose {
            choice,
            row_version,
        };
        store.change(actor, command).map(|()| Some(now))
    })
    .await;
    match saved {
        Ok(Ok(Some(now))) => Ok(now),
        Ok(Ok(None)) => Err(Box::new(StatusCode::BAD_REQUEST.into_response())),
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            let message = state.inner.i18n.get("opac-on-order-error-stale");
            Err(Box::new(
                opac_rules::refused_page(state, headers, message).await,
            ))
        }
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}
