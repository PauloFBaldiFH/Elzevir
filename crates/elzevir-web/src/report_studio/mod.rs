// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff-only preview of bounded analytical projections.

mod address;
mod asks;
mod assisted;
#[expect(
    clippy::float_arithmetic,
    reason = "a chart is lengths on the screen, and means and percentages are real numbers already; \
              every amount is written from its cents by the table's own code"
)]
mod chart;
mod circulation;
pub(crate) mod delivery;
mod editor;
mod fund_orders;
mod guided;
pub(crate) mod institution;
pub(crate) mod kept_numbers;
mod library_words;
mod lines;
#[cfg(test)]
mod model_tests;
mod panel;
mod questions;
pub(crate) use questions::address::report as by_address;
pub use questions::scheduled::{ScheduledRound, run_scheduled_reports, scheduled_reports_due};
pub(crate) use questions::schedules;
mod runs;
#[cfg(test)]
mod samples;
mod sharing;
mod statement;
mod templates;
mod transfer;
mod vocabulary;

pub(crate) use assisted::{Shelf, card as assistant_card, new_card as assistant_new_card};
pub(crate) use questions::tool_label;

use std::sync::Arc;

use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::reports::catalog::{
    BlockSource, BranchSource, Field, FieldComparison, FundOrders, InventorySource,
};
use elzevir_app::reports::institution::may_run;
use elzevir_app::reports::studio::{
    Definition, Draft, Library, LibraryChange, PreviewError, valid_category,
};
use elzevir_app::reports::{BranchQuery, ConversionError, ReportError, ReportReader, search_text};
use elzevir_app::staff::{Permission, StaffAccount};
use elzevir_domain::acquisitions::{amount::Amount, budget::BudgetId};
use elzevir_web_templates::{
    CsvOptions, ReportHistory, ReportStudio, StudioDictionary, StudioForm, StudioResult,
};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Whether the operator may use the Report Studio, as `access` checks it; the stored
/// account is read again on the page.
pub(crate) fn uses_studio(state: &AppState, session: &ActiveSession) -> bool {
    state.reports.is_some() && session.identity.can(Permission::ReportStudio)
}

/// Whether the operator may run the reports of the institution, as `run_access` checks it.
pub(crate) fn runs_reports(state: &AppState, session: &ActiveSession) -> bool {
    state.reports.is_some() && may_run(&session.identity.permissions)
}

/// Whether the operator may describe a circulation report, as the guided page checks it.
pub(crate) fn guides_reports(state: &AppState, session: &ActiveSession) -> bool {
    uses_studio(state, session) && session.identity.can(Permission::OperateDesk)
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Html,
    Csv,
}

#[derive(Deserialize)]
#[serde(default)]
pub(crate) struct Input {
    source_revision: Option<i64>,
    id: i64,
    revision: i64,
    name: String,
    csrf: String,
    mode: String,
    definition: String,
    sql: String,
    from: String,
    to: Option<String>,
    budget: Option<i64>,
    prefix: String,
    amount: String,
    value: i64,
    format: String,
    csv_semicolon: bool,
    csv_bom: bool,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            source_revision: None,
            id: 0,
            revision: 0,
            name: String::new(),
            csrf: String::new(),
            mode: "blocks".into(),
            definition: String::new(),
            sql: String::new(),
            from: String::new(),
            to: None,
            budget: None,
            prefix: String::new(),
            amount: "0".into(),
            value: 0,
            format: "html".into(),
            csv_semicolon: false,
            csv_bom: false,
        }
    }
}

impl Input {
    fn draft(&self) -> Draft {
        Draft {
            id: self.id,
            revision: self.revision,
            name: self.name.clone(),
            mode: self.mode.clone(),
            body: if self.mode == "blocks" {
                self.definition.clone()
            } else {
                self.sql.clone()
            },
        }
    }
}

impl From<Draft> for Input {
    fn from(draft: Draft) -> Self {
        let mut input = Self {
            id: draft.id,
            revision: draft.revision,
            name: draft.name,
            mode: draft.mode,
            ..Self::default()
        };
        if input.mode == "sql" {
            input.sql = draft.body;
        } else {
            input.definition = draft.body;
        }
        input
    }
}

async fn access(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, StaffAccount), Box<Response>> {
    let (session, account) = super::reports::staff_access(state, headers).await?;
    if !account.permissions.contains(&Permission::ReportStudio) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, account))
}

/// The same for a page that an account that only runs reports opens as well.
async fn run_access(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, StaffAccount), Box<Response>> {
    let (session, account) = super::reports::staff_access(state, headers).await?;
    if !may_run(&account.permissions) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, account))
}

async fn circulation_access(state: &AppState, account: &StaffAccount) -> Result<(), StatusCode> {
    if !account.permissions.contains(&Permission::OperateDesk) {
        return Err(StatusCode::FORBIDDEN);
    }
    require_assigned_branch(state, account.id).await
}

/// The answer to a refusal of [`circulation_access`], which says what is missing.
fn circulation_refused(account: &StaffAccount, status: StatusCode) -> Response {
    if status != StatusCode::FORBIDDEN {
        status.into_response()
    } else if account.permissions.contains(&Permission::OperateDesk) {
        crate::refusal::lacks_report_branches()
    } else {
        crate::refusal::lacks(&[Permission::OperateDesk])
    }
}

/// Require a current branch assignment after checking the operator's grants.
pub(super) async fn require_assigned_branch(
    state: &AppState,
    operator: elzevir_app::staff::StaffId,
) -> Result<(), StatusCode> {
    let reader = state.reports.clone().ok_or(StatusCode::NOT_FOUND)?;
    match tokio::task::spawn_blocking(move || reader.circulation_branches(operator)).await {
        Ok(Ok(branches)) if !branches.is_empty() => Ok(()),
        Ok(Ok(_)) => Err(StatusCode::FORBIDDEN),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// What the form or a query in SQL can read: the rows of a scoped source, or each source of
/// the catalog.
fn dictionaries(source: BlockSource) -> Vec<StudioDictionary> {
    let described = |source: BlockSource| StudioDictionary {
        source: source.name(),
        grain: grain(source),
        fields: (source.fields().iter())
            .map(|&field| {
                let (name, label) = source.dictionary_entry(field);
                (name, label, FieldComparison::EQ.accepts(source, field))
            })
            .collect(),
    };
    match source {
        BlockSource::Inventory(_) => (InventorySource::ALL.into_iter())
            .map(|source| described(source.into()))
            .collect(),
        scoped => vec![described(scoped)],
    }
}

/// What one row of a source is.
const fn grain(source: BlockSource) -> &'static str {
    match source {
        BlockSource::FundOrders => "studio-fund-grain",
        BlockSource::Assigned(BranchSource::Circulation) => "studio-circulation-grain",
        BlockSource::Assigned(BranchSource::Patrons) => "studio-patrons-grain",
        BlockSource::Inventory(source) => match source {
            InventorySource::Inventory => "studio-grain",
            InventorySource::Bibliographic => "studio-bibliographic-grain",
            InventorySource::Agents => "studio-agent-grain",
            InventorySource::Hubs => "studio-hub-grain",
            InventorySource::WorkSubjects => "studio-assignment-grain",
            InventorySource::InstanceIdentifiers => "studio-identifier-grain",
            InventorySource::WorkRelations => "studio-relation-grain",
            InventorySource::WorkLanguages => "studio-language-grain",
            InventorySource::Subjects => "studio-subject-grain",
            InventorySource::WorkHoldings => "studio-holdings-grain",
            InventorySource::HubHoldings => "studio-hub-holdings-grain",
            InventorySource::InstanceHoldings => "studio-instance-holdings-grain",
            InventorySource::Works => "studio-work-grain",
            InventorySource::Instances => "studio-instance-grain",
            InventorySource::Contributions => "studio-contribution-grain",
        },
    }
}

fn screen<'a>(
    state: &'a AppState,
    session: &'a ActiveSession,
    account: &StaffAccount,
    input: &'a Input,
) -> ReportStudio<'a> {
    let source = input.source();
    let period = match source {
        BlockSource::Inventory(_) | BlockSource::FundOrders => None,
        BlockSource::Assigned(branch) => Some(input.dates(branch, crate::patrons::today(state))),
    };
    let scoped = !matches!(source, BlockSource::Inventory(_));
    let fields = source.fields();
    ReportStudio {
        t: &state.inner.i18n,
        id: input.id,
        revision: input.revision,
        name: &input.name,
        form: input.form(source),
        dictionaries: dictionaries(source),
        sql_sources: InventorySource::ALL.map(InventorySource::name).join(", "),
        period,
        funds: None,
        comparisons: FieldComparison::ALL
            .into_iter()
            .filter(|op| fields.iter().any(|&field| op.accepts(source, field)))
            .map(|op| (op.block, op.label, op.symbol))
            .collect(),
        library: Vec::new(),
        received: Vec::new(),
        runs: Vec::new(),
        favorites: false,
        category: String::new(),
        categories: Vec::new(),
        library_query: None,
        copy_source: None,
        source_revision: input.source_revision,
        search: String::new(),
        method: String::new(),
        order: String::new(),
        page: 1,
        pages: 1,
        page_size: 20,
        matches: 0,
        csrf: &session.csrf,
        can_sql: !scoped && account.permissions.contains(&Permission::ReportSql),
        can_export: account.permissions.contains(&Permission::ReportExport),
        csv: CsvOptions {
            semicolon: input.csv_semicolon,
            bom: input.csv_bom,
        },
        definition: &input.definition,
        sql: &input.sql,
        mode: &input.mode,
        value: input.value,
        message: None,
        told: None,
        sql_position: None,
        result: None,
        circulation_notes: Vec::new(),
    }
}

async fn editor<'a>(
    state: &'a AppState,
    session: &'a ActiveSession,
    account: &StaffAccount,
    input: &'a Input,
) -> Result<ReportStudio<'a>, StatusCode> {
    let mut page = screen(state, session, account, input);
    if input.source() == BlockSource::FundOrders {
        page.funds = Some(fund_orders::parameters(state, account, input).await?);
    }
    Ok(page)
}

/// Opens a report that is not saved as it is here: as blocks when it has them, or in the form.
async fn start(
    state: &AppState,
    session: &ActiveSession,
    account: &StaffAccount,
    input: &Input,
    copied: Option<(String, i64)>,
) -> Response {
    if let Some(shown) = editor::Shown::unsaved(&state.inner.i18n, input, copied.clone()) {
        return shown.answer(StatusCode::OK, &state.inner.i18n, &session.csrf);
    }
    if let Some(shown) = statement::Shown::unsaved(input, copied.clone()) {
        return shown.answer(StatusCode::OK, state, session, account);
    }
    match editor(state, session, account, input).await {
        Ok(mut page) => {
            page.copy_source = copied;
            ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
        }
        Err(status) => status.into_response(),
    }
}

#[derive(Default, Deserialize, serde::Serialize)]
#[serde(default)]
pub(crate) struct Open {
    category: String,
    favorites: bool,
    #[serde(skip_serializing)]
    id: i64,
    #[serde(skip_serializing)]
    copy_revision: Option<i64>,
    /// Whether to change the report in the form instead of running it.
    #[serde(skip_serializing)]
    form: bool,
    q: String,
    method: String,
    order: String,
    page: usize,
    page_size: Option<usize>,
}

impl Open {
    fn library_query(&self, sql: bool) -> Result<String, StatusCode> {
        if self.q.len() > 256
            || !valid_category(&self.category)
            || self.category != self.category.trim()
            || !matches!(self.method.as_str(), "" | "blocks" | "sql")
            || !matches!(self.order.as_str(), "" | "name" | "revision" | "recent")
            || !matches!(self.page_size, None | Some(10 | 20 | 50))
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        if self.method == "sql" && !sql {
            return Err(StatusCode::FORBIDDEN);
        }
        serde_urlencoded::to_string(self).map_err(|_| StatusCode::BAD_REQUEST)
    }
}

#[derive(Deserialize)]
struct FavoriteForm {
    csrf: String,
    report_id: i64,
    favorite: bool,
}

#[derive(Deserialize)]
struct CategoryForm {
    csrf: String,
    report_id: i64,
    category: String,
}

async fn change_library(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(open): Query<Open>,
    csrf: String,
    report_id: i64,
    change: LibraryChange,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let query = match open.library_query(account.permissions.contains(&Permission::ReportSql)) {
        Ok(query) => query,
        Err(status) => return status.into_response(),
    };
    match tokio::task::spawn_blocking(move || reader.change_library(account.id, report_id, change))
        .await
    {
        Ok(Ok(())) => Redirect::to(&format!(
            "/equipe/relatorios/estudio?{query}#studio-library"
        ))
        .into_response(),
        Ok(Err(PreviewError::Refused)) => StatusCode::NOT_FOUND.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(open): Query<Open>,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let owner = account.id;
    let sql = account.permissions.contains(&Permission::ReportSql);
    if open.id == 0 && open.copy_revision.is_some() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let loaded = tokio::task::spawn_blocking(move || {
        if open.id == 0 {
            return Ok((
                reader.library(owner, sql)?,
                reader.received(owner)?,
                reader.recent_runs(owner, sql)?,
                None,
            ));
        }
        let draft = if let Some(revision) = open.copy_revision {
            reader
                .history(owner, open.id, Some(revision), sql)?
                .map(|history| history.selected)
        } else {
            reader.draft(owner, open.id, sql)?
        };
        Ok::<_, ReportError>((Vec::new(), Vec::new(), Vec::new(), draft))
    })
    .await;
    let Ok(Ok((library, received, recent, draft))) = loaded else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let mut input = Input::default();
    if let Some(d) = draft {
        if open.copy_revision.is_some() {
            let mut input = Input::from(d);
            let copied = (std::mem::take(&mut input.name), input.revision);
            input.id = 0;
            input.revision = 0;
            return start(&state, &session, &account, &input, Some(copied)).await;
        }
        if !open.form && questions::runs_here(&d) {
            return Redirect::to(&questions::Saved::Own(d.id).address()).into_response();
        }
        input = d.into();
    } else if open.id != 0 {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut page = match editor(&state, &session, &account, &input).await {
        Ok(page) => page,
        Err(status) => return status.into_response(),
    };
    page.received = received;
    page.runs = recent.into_iter().map(runs::display).collect();
    if let Err(status) = populate_library(&mut page, open, library, sql) {
        return status.into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}

/// Whether the operator may write a report in SQL, as its page checks it.
pub(crate) fn writes_sql(state: &AppState, session: &ActiveSession) -> bool {
    uses_studio(state, session) && session.identity.can(Permission::ReportSql)
}

fn populate_library(
    page: &mut ReportStudio<'_>,
    open: Open,
    mut library: Library,
    sql: bool,
) -> Result<(), StatusCode> {
    let empty = open.q.trim().is_empty();
    let search = search_text(&open.q);
    page.favorites = open.favorites;
    let query = open.library_query(sql)?;
    page.categories = library
        .iter()
        .map(|row| &row.6)
        .chain([&open.category])
        .filter(|name| !name.is_empty())
        .cloned()
        .collect();
    page.categories.sort();
    page.categories.dedup();
    page.category = open.category;
    library.retain(|(_, title, _, mode, _, favorite, category, _)| {
        (page.category.is_empty() || *category == page.category)
            && (!open.favorites || *favorite)
            && (open.method.is_empty() || *mode == open.method)
            && (empty || (!search.is_empty() && search_text(title).contains(&search)))
    });
    page.method = open.method;
    // Stable sorting keeps the library's title and ID order when values tie.
    match open.order.as_str() {
        "revision" => library.sort_by_key(|row| std::cmp::Reverse(row.2)),
        "recent" => library.sort_by(|a, b| b.4.cmp(&a.4)),
        _ => {}
    }
    page.page_size = open.page_size.unwrap_or(20);
    page.matches = library.len();
    page.pages = page.matches.div_ceil(page.page_size).max(1);
    page.page = open.page.clamp(1, page.pages);
    page.search = open.q;
    page.order = open.order;
    if open.id == 0
        && (!page.category.is_empty()
            || open.favorites
            || !library.is_empty()
            || !empty
            || !page.method.is_empty())
    {
        page.library_query = Some(query);
    }
    page.library = library
        .into_iter()
        .skip((page.page - 1) * page.page_size)
        .take(page.page_size)
        .collect();
    Ok(())
}

#[derive(Deserialize)]
struct HistoryQuery {
    revision: Option<i64>,
    #[serde(default)]
    edit: bool,
}

async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<HistoryQuery>,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(access) => access,
        Err(response) => return *response,
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let sql = account.permissions.contains(&Permission::ReportSql);
    let history =
        tokio::task::spawn_blocking(move || reader.history(account.id, id, query.revision, sql))
            .await;
    match history {
        Ok(Ok(Some(history))) => {
            let Some(latest_revision) = history.revisions.first().map(|last| last.number) else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            let selected = history.selected;
            let edited_here = !questions::runs_here(&selected);
            if query.edit {
                let t = &state.inner.i18n;
                let page = if selected.mode == "sql" {
                    (!edited_here).then(|| statement::address(id))
                } else {
                    editor::in_blocks(t, &selected.mode, &selected.body)
                        .map(|_| editor::address(id))
                };
                if let Some(page) = page {
                    return Redirect::to(&format!("{page}?revision={}", selected.revision))
                        .into_response();
                }
                if selected.revision == latest_revision {
                    let plain = format!("/equipe/relatorios/estudio?id={id}");
                    let form = if edited_here {
                        plain
                    } else {
                        editor::form_address(id)
                    };
                    return Redirect::to(&form).into_response();
                }
                let mut input = Input::from(selected);
                input.source_revision = Some(input.revision);
                // Save against the head observed in the same snapshot as the source.
                input.revision = latest_revision;
                return start(&state, &session, &account, &input, None).await;
            }
            let query = (selected.mode == "sql")
                .then(|| elzevir_app::reports::sql::Query::read(&selected.body).ok())
                .flatten();
            let page = ReportHistory {
                csrf: &session.csrf,
                recipients: &history.recipients,
                t: &state.inner.i18n,
                id,
                name: &selected.name,
                revision: selected.revision,
                latest_revision,
                body: (query.as_ref()).map_or(&selected.body, |query| &query.statement),
                asks: (query.as_ref())
                    .map(|query| asks::described(&state.inner.i18n, query))
                    .unwrap_or_default(),
                edited_here,
                revisions: (history.revisions.into_iter())
                    .map(|one| (one.number, one.mode, one.saved_at, one.saved_by))
                    .collect(),
                of_institution: history.of_institution,
                can_export: account.permissions.contains(&Permission::ReportExport),
            };
            ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
        }
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Opens a query in SQL as blocks, or says what in it has none.
fn convert(
    state: &AppState,
    session: &ActiveSession,
    account: &StaffAccount,
    input: &mut Input,
) -> Response {
    let (error, position) = match Definition::diagnose_sql(&input.sql) {
        Ok(definition) => {
            let Ok(json) = serde_json::to_string(&definition) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            input.definition = json;
            input.mode = "blocks".into();
            if let Some(shown) = editor::Shown::unsaved(&state.inner.i18n, input, None) {
                return shown.answer(StatusCode::OK, &state.inner.i18n, &session.csrf);
            }
            input.mode = "sql".into();
            ("studio-convert-limit", None)
        }
        Err(diagnostic) => {
            let error = match diagnostic.reason {
                ConversionError::Statement => "studio-convert-statement",
                ConversionError::Limit => "studio-convert-limit",
                ConversionError::Columns => "studio-convert-columns",
                ConversionError::Aggregation => "studio-convert-aggregation",
                ConversionError::Grouping => "studio-convert-grouping",
                ConversionError::Source => "studio-convert-source",
                ConversionError::Filter => "studio-convert-filter",
                ConversionError::Parameter => "studio-convert-parameter",
                ConversionError::Order => "studio-convert-order",
                ConversionError::ExtraClause => "studio-convert-extra",
            };
            let position = diagnostic.position.map(|p| (p.line, p.column, p.offset));
            (error, position)
        }
    };
    let mut page = screen(state, session, account, input);
    page.message = Some(error);
    page.sql_position = position;
    (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response()
}

enum PreviewQuery {
    Inventory(String),
    Assigned(BranchQuery, Definition),
    Funds(BudgetId, String, Amount, Definition),
}

impl PreviewQuery {
    fn download_source(&self) -> &'static str {
        match self {
            Self::Inventory(_) => "inventory",
            Self::Funds(..) => "fund-orders",
            Self::Assigned(BranchQuery::Circulation(_), _) => "circulation",
            Self::Assigned(BranchQuery::Patrons(_), _) => "patrons",
        }
    }
}

impl Input {
    fn dates(&self, source: BranchSource, today: jiff::civil::Date) -> (String, Option<String>) {
        match source {
            BranchSource::Patrons => {
                let from = if self.from.is_empty() {
                    circulation::default_since(today)
                } else {
                    self.from.clone()
                };
                (from, None)
            }
            BranchSource::Circulation if self.from.is_empty() && self.to.is_none() => {
                (today.first_of_month().to_string(), Some(today.to_string()))
            }
            BranchSource::Circulation => {
                (self.from.clone(), Some(self.to.clone().unwrap_or_default()))
            }
        }
    }

    /// The source the form is over. A query in SQL names its own, among those of the catalog.
    fn source(&self) -> BlockSource {
        let version = (self.mode == "blocks")
            .then(|| serde_json::from_str::<Definition>(&self.definition).ok())
            .flatten()
            .map(|blocks| blocks.version);
        match version {
            Some(BlockSource::FUND_VERSION) => BlockSource::FundOrders,
            version => version.and_then(BranchSource::for_version).map_or(
                BlockSource::Inventory(InventorySource::Inventory),
                BlockSource::Assigned,
            ),
        }
    }

    /// What the page edits: a query in SQL, or the blocks of a source that is not in the report
    /// model. Nothing on the page of the Studio itself.
    fn form(&self, source: BlockSource) -> Option<StudioForm> {
        let (version, default_field) = match source {
            BlockSource::Inventory(_) if self.mode == "sql" => return Some(StudioForm::Sql),
            BlockSource::Inventory(_) => return None,
            BlockSource::FundOrders => (BlockSource::FUND_VERSION, Field::OrderedAmount),
            BlockSource::Assigned(BranchSource::Circulation) => {
                (BranchSource::Circulation as u8, Field::Checkouts)
            }
            BlockSource::Assigned(BranchSource::Patrons) => {
                (BranchSource::Patrons as u8, Field::Active)
            }
        };
        Some(StudioForm::Blocks {
            version,
            default_field: default_field.name(),
        })
    }

    fn preview_query(&self, page: &ReportStudio<'_>) -> Result<PreviewQuery, &'static str> {
        if self.mode == "sql" {
            return Ok(PreviewQuery::Inventory(self.sql.clone()));
        }
        let invalid = "studio-invalid-blocks";
        let blocks = serde_json::from_str::<Definition>(&self.definition).map_err(|_| invalid)?;
        if let Some(params) = &page.funds {
            if self.definition.len() > 8192
                || blocks.fund_sql().is_none()
                || !self.from.is_empty()
                || self.to.is_some()
            {
                return Err(invalid);
            }
            let id = self
                .budget
                .filter(|id| params.budgets.iter().any(|b| b.0 == *id))
                .ok_or("studio-fund-select")?;
            let amount = Amount::parse(&self.amount, crate::budgets::decimal_mark(page.t))
                .map_err(|_| "studio-amount-invalid")?;
            return Ok(PreviewQuery::Funds(
                BudgetId(id),
                self.prefix.clone(),
                amount,
                blocks,
            ));
        }
        if let Some(branch) = BranchSource::for_version(blocks.version) {
            if self.definition.len() > 8192 || blocks.branch_sql().is_none() {
                return Err(invalid);
            }
            let dates = match branch {
                BranchSource::Circulation => BranchQuery::Circulation(circulation::period(
                    &self.from,
                    self.to.as_deref().unwrap_or_default(),
                )?),
                BranchSource::Patrons => {
                    BranchQuery::Patrons(circulation::since(&self.from, self.to.as_deref())?)
                }
            };
            return Ok(PreviewQuery::Assigned(dates, blocks));
        }
        Err(invalid)
    }
}

pub(crate) async fn run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(mut input): Form<Input>,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &input.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let page = match editor(&state, &session, &account, &input).await {
        Ok(page) => page,
        Err(status) => return status.into_response(),
    };
    // The reports of the catalog are built, saved, and run on their own pages.
    if page.form.is_none() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let needs_sql = input.mode == "sql" || input.format == "to_blocks";
    if (needs_sql && !page.can_sql)
        || (!matches!(input.format.as_str(), "html" | "save" | "to_blocks") && !page.can_export)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if page.period.is_some()
        && let Err(status) = circulation_access(&state, &account).await
    {
        return circulation_refused(&account, status);
    }
    if input.format == "to_blocks" {
        return convert(&state, &session, &account, &mut input);
    }
    let ran = runs::sample(&input.format);
    if ran.is_none() && input.format != "save" {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let csv = super::report_download::Delimited::csv(input.csv_semicolon, input.csv_bom);
    let response = preview(&state, &headers, &account, &input, page, csv).await;
    let Some(ran) = ran else {
        return response;
    };
    runs::release(&state, account.id, &input, ran, response).await
}

async fn preview(
    state: &AppState,
    headers: &HeaderMap,
    account: &StaffAccount,
    input: &Input,
    mut page: ReportStudio<'_>,
    csv: super::report_download::Delimited,
) -> Response {
    let invalid = |mut page: ReportStudio<'_>, message: &'static str| {
        page.message = Some(message);
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            [(header::CACHE_CONTROL, "no-store")],
            render(&page),
        )
            .into_response()
    };
    let query = match input.preview_query(&page) {
        Ok(query) => query,
        Err(message) => {
            return invalid(page, message);
        }
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    if input.format == "save" {
        return save(reader, slot, account.id, input, page).await;
    }
    let comparison = guided::comparison(&query, input);
    let source = query.download_source();
    let value = input.value;
    let values = state.technical().fund_values();
    let operator = account.id;
    let preview = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        match query {
            PreviewQuery::Assigned(dates, blocks) => reader
                .branch_preview(operator, dates, &blocks, value)
                .map(Some),
            PreviewQuery::Inventory(sql) => reader.inventory_preview(&sql, value).map(Some),
            PreviewQuery::Funds(budget, prefix, amount, blocks) => {
                match reader.fund_preview(operator, budget, &prefix, values, &blocks, amount) {
                    Ok(Some(FundOrders::Complete(result))) => Ok(Some(result)),
                    Ok(Some(FundOrders::TooMany)) => Ok(None),
                    Ok(None) => Err(PreviewError::Refused),
                    Err(_) => Err(PreviewError::Unavailable),
                }
            }
        }
    })
    .await;
    let result = match preview {
        Ok(Ok(Some(result))) => result,
        Ok(Ok(None)) => {
            return invalid(page, "studio-fund-limit");
        }
        Ok(Err(PreviewError::Refused)) if page.funds.is_some() => {
            return StatusCode::FORBIDDEN.into_response();
        }
        Ok(Err(PreviewError::Refused)) => {
            return invalid(page, "studio-invalid-query");
        }
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    if page.period.is_some() || page.funds.is_some() {
        let Ok((_, current)) = access(state, headers).await else {
            return StatusCode::FORBIDDEN.into_response();
        };
        if current.id != account.id
            || (page.period.is_some() && !current.permissions.contains(&Permission::OperateDesk))
            || (page.funds.is_some() && !fund_orders::allowed(&current))
            || (input.format != "html" && !current.permissions.contains(&Permission::ReportExport))
        {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    if input.format != "html" {
        return super::report_download::download(source, &input.format, &result, csv);
    }
    if let Some(comparison) = comparison {
        page.circulation_notes = guided::explain(page.t, &comparison, &result);
    }
    page.result = Some(display(result));
    ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}

async fn save(
    reader: Arc<dyn ReportReader>,
    slot: tokio::sync::OwnedSemaphorePermit,
    owner: elzevir_app::staff::StaffId,
    input: &Input,
    mut page: ReportStudio<'_>,
) -> Response {
    let draft = input.draft();
    let saved = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        reader.save_draft(owner, draft)
    })
    .await;
    match saved {
        Ok(Ok(id)) => Redirect::to(&format!("/equipe/relatorios/estudio?id={id}")).into_response(),
        Ok(Err(PreviewError::Refused)) => {
            page.message = Some("studio-save-refused");
            (StatusCode::CONFLICT, render(&page)).into_response()
        }
        Ok(Err(PreviewError::Told(refusal))) => {
            page.told = Some(institution::why(page.t, &refusal));
            (StatusCode::CONFLICT, render(&page)).into_response()
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn display(result: elzevir_app::reports::studio::Preview) -> StudioResult {
    StudioResult {
        columns: result.columns,
        rows: result
            .rows
            .into_iter()
            .map(|row| row.into_iter().map(|c| c.map(|v| v.to_string())).collect())
            .collect(),
        sampled: result.sampled,
        partial_source: result.partial_source,
        partial_result: result.partial_result,
    }
}

fn library_routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route(
            "/equipe/relatorios/estudio/{id}/compartilhar",
            axum::routing::post(sharing::change).layer(axum::extract::DefaultBodyLimit::max(2048)),
        )
        .route(
            "/equipe/relatorios/estudio/recebido/{id}/{revision}",
            axum::routing::get(sharing::open)
                .post(questions::run_received)
                .layer(axum::extract::DefaultBodyLimit::max(questions::MAX_FORM)),
        )
        .route(
            "/equipe/relatorios/estudio/favorito",
            axum::routing::post(|state, headers, open, Form(form): Form<FavoriteForm>| {
                change_library(
                    state,
                    headers,
                    open,
                    form.csrf,
                    form.report_id,
                    LibraryChange::Favorite(form.favorite),
                )
            })
            .layer(axum::extract::DefaultBodyLimit::max(2048)),
        )
        .route(
            "/equipe/relatorios/estudio/categoria",
            axum::routing::post(
                |state, headers, open, Form(form): Form<CategoryForm>| async move {
                    if !valid_category(&form.category) {
                        return StatusCode::BAD_REQUEST.into_response();
                    }
                    change_library(
                        state,
                        headers,
                        open,
                        form.csrf,
                        form.report_id,
                        LibraryChange::Category(form.category.trim().to_owned()),
                    )
                    .await
                },
            )
            .layer(axum::extract::DefaultBodyLimit::max(2048)),
        )
}

pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new()
        .merge(address::routes())
        .merge(delivery::routes())
        .merge(institution::routes())
        .merge(questions::kept::routes())
        .merge(schedules::routes())
        .route(
            "/equipe/relatorios/estudio/{id}/definicao",
            get(transfer::download),
        )
        .route(
            "/equipe/relatorios/estudio/importar",
            axum::routing::post(transfer::import)
                .layer(axum::extract::DefaultBodyLimit::max(40 * 1024)),
        )
        .merge(library_routes())
        .route(
            "/equipe/relatorios/estudio/modelos",
            get(templates::list).post(templates::take),
        )
        .route(
            "/equipe/relatorios/estudio/assistente",
            get(guided::page)
                .post(guided::propose)
                .layer(axum::extract::DefaultBodyLimit::max(4096)),
        )
        .route(
            "/equipe/relatorios/estudio/pedidos-por-fundo",
            fund_orders::route(),
        )
        .route(
            "/equipe/relatorios/estudio/circulacao",
            circulation::route(circulation::Template::Circulation),
        )
        .route(
            "/equipe/relatorios/estudio/circulacao-por-unidade",
            circulation::route(circulation::Template::Comparison),
        )
        .route(
            "/equipe/relatorios/estudio/leitores",
            circulation::route(circulation::Template::Patrons),
        )
        .route(
            "/equipe/relatorios/estudio/blocos",
            get(vocabulary::vocabulary),
        )
        .merge(editor::routes())
        .merge(statement::routes())
        .route("/equipe/relatorios/estudio/modelo", get(templates::open))
        .route("/equipe/relatorios/estudio/{id}/historico", get(history))
        .route(
            "/equipe/relatorios/estudio/{id}/rodar",
            get(questions::own)
                .post(questions::run_own)
                .layer(axum::extract::DefaultBodyLimit::max(questions::MAX_FORM)),
        )
        .route(
            "/equipe/relatorios/emprestimos",
            get(super::reports::open_loans),
        )
        .route(crate::network_page::PATH, get(crate::network_page::show))
        .route(
            "/equipe/relatorios/devolucoes",
            get(super::reports::daily_returns),
        )
        .route("/equipe/relatorios", get(super::reports::page))
        .route(panel::PANEL, get(panel::page).post(panel::change))
        .route(
            "/equipe/relatorios/estudio",
            get(page)
                .post(run)
                .layer(axum::extract::DefaultBodyLimit::max(32768)),
        )
}
