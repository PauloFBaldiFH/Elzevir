// SPDX-License-Identifier: GPL-3.0-or-later
//! How long the bin keeps what was deleted: the library's choice under Administration, and
//! what is past it (docs/specs/catalog/record-bin.md, items 47 to 51), and whether it goes for good by
//! itself (item 55).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::bin_listing::BinQuery;
use elzevir_app::bin_purge::Kept;
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogChoiceKey, CatalogSettings, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, LastCatalogChoice, last_choice,
};
use elzevir_app::import::past::PastImportReader;
use elzevir_app::record_batches::RecordBatchReader;
use elzevir_domain::bin_period::{BinDays, BinPeriod};
use elzevir_web_templates::{AutoPurgeView, BinPeriodPage, I18n};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::catalog_settings::open;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The address of the choice.
pub(crate) const PAGE: &str = "/equipe/admin/lixeira";

/// What is past the period: the last day of it, and how many lines the bin has up to then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Past {
    pub(crate) until: Date,
    pub(crate) count: usize,
    /// Batches of changes past it that still keep something for their undoing
    /// (docs/specs/catalog/record-batches.md, item 49).
    pub(crate) batches: usize,
}

impl Past {
    /// The bin with only what was counted.
    pub(crate) fn href(self) -> String {
        format!("{}?ate={}", crate::bin_pages::PATH, self.until)
    }
}

/// The choices in force; `None` when they cannot be read.
pub(crate) async fn in_force(state: &AppState) -> Option<CatalogSettings> {
    let store = state.catalog_settings.clone()?;
    tokio::task::spawn_blocking(move || store.catalog_settings())
        .await
        .ok()?
        .ok()
}

/// What is past `period` now. The day is in UTC, as the bin shows and filters it. `None` for
/// a period without end, or when the bin cannot be read.
pub(crate) async fn past(state: &AppState, period: BinPeriod) -> Option<Past> {
    let today = jiff::Timestamp::now().to_zoned(TimeZone::UTC).date();
    let until = period.past_until(today)?;
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let query = BinQuery {
        to: Some(until),
        page: 1,
        ..BinQuery::default()
    };
    let (batches, imports) = (
        state.batches.records.clone(),
        state.batches.imports.reader.clone(),
    );
    let (found, batches) = tokio::task::spawn_blocking(move || {
        let found = catalog.deletions(&query).ok()?;
        let kept = kept_until(batches.as_deref(), imports.as_deref(), until)?;
        Some((found, kept.len()))
    })
    .await
    .ok()??;
    Some(Past {
        until,
        count: found.total,
        batches,
    })
}

/// The batches of changes and the imports from up to the day `until` that still keep something
/// for their undoing. `None` when they cannot be read.
pub(crate) fn kept_until(
    batches: Option<&dyn RecordBatchReader>,
    imports: Option<&dyn PastImportReader>,
    until: Date,
) -> Option<Vec<Kept>> {
    let batches = batches.map_or_else(|| Ok(Vec::new()), |reader| reader.past_batches(until));
    let imports = imports.map_or_else(|| Ok(Vec::new()), |reader| reader.kept_imports(until));
    let batches = batches.ok()?.into_iter().map(Kept::Batch);
    Some(
        batches
            .chain(imports.ok()?.into_iter().map(Kept::Import))
            .collect(),
    )
}

/// The line of the Catalog hub's "Pending" section (item 50).
pub(crate) async fn pending(state: &AppState) -> Option<(u64, Option<String>)> {
    let past = past(state, in_force(state).await?.bin_period_in_force()).await?;
    Some((u64::try_from(past.count).ok()?, Some(past.href())))
}

/// "for ever", "90 days".
pub(crate) fn period_text(t: &I18n, period: BinPeriod) -> String {
    match period {
        BinPeriod::ForEver => t.get("bin-period-for-ever"),
        BinPeriod::Days(days) => {
            t.get_numbers("bin-period-days", &[("count", u64::from(days.get()))])
        }
    }
}

/// A choice of the catalog and its value, as a line of the History names them.
pub(crate) fn said(t: &I18n, choice: CatalogChoice) -> String {
    t.get_texts(
        "choice-said",
        &[
            ("choice", &t.get(choice.key().info().question)),
            ("value", &value_text(t, choice)),
        ],
    )
}

/// The value of a choice of the catalog, in words.
pub(crate) fn value_text(t: &I18n, choice: CatalogChoice) -> String {
    match choice {
        CatalogChoice::BinDays(Some(period)) => period_text(t, period),
        CatalogChoice::BinDays(None) => t.get("bin-period-unsaved"),
        CatalogChoice::MissedSearchDays(Some(days)) => crate::missed_days::period_text(t, days),
        CatalogChoice::MissedSearchDays(None) => t.get("missed-days-unsaved"),
        CatalogChoice::BinAutoPurge(on)
        | CatalogChoice::OpacOnOrder(on)
        | CatalogChoice::PopularTitles(on)
        | CatalogChoice::OwnSearches(on)
        | CatalogChoice::HarvestItems(on) => t.get(if on { "choice-yes" } else { "choice-no" }),
        CatalogChoice::RecordReports(who) | CatalogChoice::PageProblems(who) => {
            crate::report_choice::value_text(t, who)
        }
        CatalogChoice::NextShelf(shelf) => crate::next_shelf::value_text(t, shelf),
    }
}

/// What the page reads, together.
struct Read {
    settings: CatalogSettings,
    /// The last change of the period, and of what happens after it.
    last: [Option<LastCatalogChoice>; 2],
}

/// What the form holds: the option marked and the days as typed.
struct Typed {
    for_ever: bool,
    days: String,
}

impl Typed {
    fn of(period: BinPeriod) -> Self {
        Self {
            for_ever: period == BinPeriod::ForEver,
            days: match period {
                BinPeriod::ForEver => String::new(),
                BinPeriod::Days(days) => days.get().to_string(),
            },
        }
    }

    /// The period it asks for; `None` when the days are not a number the bin takes.
    fn period(&self) -> Option<BinPeriod> {
        if self.for_ever {
            return Some(BinPeriod::ForEver);
        }
        let days: u32 = self.days.trim().parse().ok()?;
        BinPeriod::from_days(days).filter(|period| *period != BinPeriod::ForEver)
    }
}

/// What the page says above the form.
#[derive(Default)]
struct Said {
    notice: Option<String>,
    refused: Option<(StatusCode, String)>,
    preview: Option<String>,
}

async fn read(state: &AppState) -> Result<Read, Box<Response>> {
    let unavailable = || Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response());
    let store = state.catalog_settings.clone().ok_or_else(unavailable)?;
    let read = move || -> Result<Read, CatalogSettingsError> {
        let changes = store.choice_changes()?;
        Ok(Read {
            settings: store.catalog_settings()?,
            last: [CatalogChoiceKey::BinDays, CatalogChoiceKey::BinAutoPurge]
                .map(|key| last_choice(&changes, key)),
        })
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(read)) => Ok(read),
        _ => Err(unavailable()),
    }
}

/// How many deletions are past `period` now, in words; `None` when it cannot be read.
async fn past_text(state: &AppState, key: &str, period: BinPeriod) -> Option<String> {
    let t = &state.inner.i18n;
    if period == BinPeriod::ForEver {
        return Some(t.get(&format!("{key}-none")));
    }
    let past = past(state, period).await?;
    Some(t.get_numbers(
        key,
        &[("count", u64::try_from(past.count).unwrap_or(u64::MAX))],
    ))
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    typed: Option<Typed>,
    said: Said,
) -> Response {
    let read = match read(state).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let period = read.settings.bin_period_in_force();
    let typed = typed.unwrap_or_else(|| Typed::of(period));
    let source = if read.settings.bin_period.is_some() {
        "bin-period-source-library"
    } else {
        "bin-period-source-default"
    };
    let [last, last_purge] = read.last.map(|last| last.map(|last| last_text(t, &last)));
    let status = said
        .refused
        .as_ref()
        .map_or(StatusCode::OK, |(status, _)| *status);
    let body = render(&BinPeriodPage {
        t,
        csrf: &session.csrf,
        row_version: read.settings.row_version,
        most: BinDays::MOST,
        for_ever: typed.for_ever,
        days: typed.days,
        source: t.get_with(source, "value", &period_text(t, period)),
        past: past_text(state, "bin-period-past-now", period).await,
        preview: said.preview,
        opens_bin: crate::bin_pages::opens_bin(state, session),
        saved: read.settings.bin_period.is_some(),
        last,
        purge: AutoPurgeView {
            on: read.settings.bin_auto_purge,
            last: last_purge,
        },
        notice: said.notice,
        refused: said.refused.map(|(_, message)| message),
    });
    (status, body).into_response()
}

/// Who changed a choice, when, and from what to what.
pub(crate) fn last_text(t: &I18n, last: &LastCatalogChoice) -> String {
    t.get_texts(
        "choice-last-change",
        &[
            ("when", &when(t, last.change.at.as_deref())),
            (
                "who",
                &last
                    .change
                    .actor
                    .clone()
                    .unwrap_or_else(|| t.get("trail-no-account")),
            ),
            ("was", &value_text(t, last.before)),
            ("became", &value_text(t, last.change.choice)),
        ],
    )
}

fn when(t: &I18n, at: Option<&str>) -> String {
    at.map_or_else(
        || t.get("history-unknown-time"),
        |at| crate::patrons::logged_text(t, at),
    )
}

/// Query string of the page: what the last change did.
#[derive(Default, Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    feito: Option<String>,
}

/// `GET /equipe/admin/lixeira` (item 48).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let session = match open(&state, &headers) {
        Ok((session, _)) => session,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let said = Said {
        notice: match params.feito.as_deref() {
            Some("salvo") => Some(t.get("bin-period-saved")),
            Some("padrao") => Some(t.get("bin-period-reset-done")),
            Some("sozinha") => Some(t.get("bin-auto-purge-on")),
            Some("revisao") => Some(t.get("bin-auto-purge-off")),
            _ => None,
        },
        ..Said::default()
    };
    page(&state, &session, None, said).await
}

/// The fields the form posts.
#[derive(Deserialize)]
pub(crate) struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    /// `sempre` or `dias`.
    #[serde(default)]
    guarda: String,
    #[serde(default)]
    dias: String,
    /// `sim` or `nao`: whether what is past goes for good by itself.
    #[serde(default)]
    sozinha: String,
    /// The button: `previa`, `salvar`, `padrao` or `desfazer`, and `salvar-sozinha` or
    /// `desfazer-sozinha` in the second form.
    #[serde(default)]
    acao: String,
}

/// `POST /equipe/admin/lixeira`: previews, saves, empties or undoes (items 48 and 49).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let typed = Typed {
        for_ever: fields.guarda == "sempre",
        days: fields.dias.chars().take(16).collect(),
    };
    let choice = match (fields.acao.as_str(), typed.period()) {
        ("previa", Some(period)) => {
            let said = Said {
                preview: past_text(&state, "bin-period-preview", period).await,
                ..Said::default()
            };
            return page(&state, &session, Some(typed), said).await;
        }
        ("previa" | "salvar", None) => {
            let message = state.inner.i18n.get_with(
                "bin-period-error-days",
                "most",
                &BinDays::MOST.to_string(),
            );
            let said = Said {
                refused: Some((StatusCode::UNPROCESSABLE_ENTITY, message)),
                ..Said::default()
            };
            return page(&state, &session, Some(typed), said).await;
        }
        ("salvar", Some(period)) => CatalogChoice::BinDays(Some(period)),
        ("padrao", _) => CatalogChoice::BinDays(None),
        ("salvar-sozinha", _) if matches!(fields.sozinha.as_str(), "sim" | "nao") => {
            CatalogChoice::BinAutoPurge(fields.sozinha == "sim")
        }
        // What the last change replaced, read again: another change since raised the version.
        (undo @ ("desfazer" | "desfazer-sozinha"), _) => match read(&state).await {
            Ok(Read { last, .. }) => {
                let [period, purge] = last;
                match if undo == "desfazer" { period } else { purge } {
                    Some(last) => last.before,
                    None => return StatusCode::BAD_REQUEST.into_response(),
                }
            }
            Err(response) => return *response,
        },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let command = CatalogSettingsCommand::Choose {
        choice,
        row_version: fields.row_version,
    };
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || store.change(actor, command)).await {
        Ok(Ok(())) => {
            let done = match choice {
                CatalogChoice::BinDays(Some(_)) => "salvo",
                CatalogChoice::BinDays(None) => "padrao",
                CatalogChoice::BinAutoPurge(true) => "sozinha",
                CatalogChoice::BinAutoPurge(false) => "revisao",
                // Changed on their own pages.
                CatalogChoice::OpacOnOrder(_)
                | CatalogChoice::MissedSearchDays(_)
                | CatalogChoice::HarvestItems(_)
                | CatalogChoice::RecordReports(_)
                | CatalogChoice::PageProblems(_)
                | CatalogChoice::PopularTitles(_)
                | CatalogChoice::OwnSearches(_)
                | CatalogChoice::NextShelf(_) => "",
            };
            Redirect::to(&format!("{PAGE}?feito={done}")).into_response()
        }
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            let said = Said {
                refused: Some((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    state.inner.i18n.get("bin-period-error-stale"),
                )),
                ..Said::default()
            };
            page(&state, &session, None, said).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
