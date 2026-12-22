// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff-only preview of bounded analytical projections.

mod circulation;
mod fund_orders;
mod guided;
mod library_words;
mod lines;
#[cfg(test)]
mod model_tests;
mod questions;
mod runs;
#[cfg(test)]
mod samples;
mod sharing;
mod templates;
mod transfer;
mod vocabulary;

use std::sync::Arc;

use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_search::AuthorityClass;
use elzevir_app::reports::catalog::{
    Aggregation, BlockSource, BranchSource, ColumnAggregate, ComparisonInput, Field,
    FieldComparison, FundOrders, HeadingLookup, InventorySource, MAX_OPERANDS, MAX_PROJECTION,
    Membership, MembershipOperand,
};
use elzevir_app::reports::studio::{
    Definition, Draft, Library, LibraryChange, PageCursor, PreviewError, valid_category,
};
use elzevir_app::reports::{BranchQuery, ConversionError, ReportError, ReportReader, search_text};
use elzevir_app::staff::{Permission, StaffAccount};
use elzevir_domain::acquisitions::{amount::Amount, budget::BudgetId};
use elzevir_domain::catalog::{
    AgentKind, IdentifierKind, SubjectKind, Vocabulary, WorkRelationKind,
};
use elzevir_web_templates::{
    CsvOptions, ReportHistory, ReportStudio, StudioCodeList, StudioResult, StudioScope,
};
use serde::Deserialize;

use crate::inventory_snapshot::{self, Action, Prepared};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Whether the operator may use the Report Studio, as `access` checks it; the stored
/// account is read again on the page.
pub(crate) fn uses_studio(state: &AppState, session: &ActiveSession) -> bool {
    state.reports.is_some() && session.identity.can(Permission::ReportStudio)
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

const DEFAULT_SQL: &str = "SELECT home_branch_id, count(*) FROM inventory_v1 WHERE withdrawn = :value GROUP BY home_branch_id ORDER BY home_branch_id";
const DEFAULT_BLOCKS: &str = r#"{"version":1,"columns":["item_id","instance_id","home_branch_id"],"filter":{"equal":"withdrawn"}}"#;

#[derive(Deserialize)]
#[serde(default)]
pub(crate) struct Input {
    after: Option<i64>,
    after_position: Option<i64>,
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
            after: None,
            after_position: None,
            source_revision: None,
            id: 0,
            revision: 0,
            name: String::new(),
            csrf: String::new(),
            mode: "blocks".into(),
            definition: DEFAULT_BLOCKS.into(),
            sql: DEFAULT_SQL.into(),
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

async fn circulation_access(state: &AppState, account: &StaffAccount) -> Result<(), StatusCode> {
    if !account.permissions.contains(&Permission::OperateDesk) {
        return Err(StatusCode::FORBIDDEN);
    }
    require_assigned_branch(state, account.id).await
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

fn kind_choices(field: Field) -> Option<Vec<(u8, &'static str)>> {
    use crate::record_fields::{agent_key, identifier_key, relation_key, subject_key};

    fn choices<T: Copy>(
        kinds: &[T],
        code: fn(T) -> u8,
        label: fn(T) -> &'static str,
    ) -> Vec<(u8, &'static str)> {
        kinds
            .iter()
            .map(|&kind| (code(kind), label(kind)))
            .collect()
    }

    Some(match field {
        Field::AgentKind => choices(AgentKind::ALL, AgentKind::code, agent_key),
        Field::SubjectKind => choices(SubjectKind::ALL, SubjectKind::code, subject_key),
        Field::RelationKind => choices(WorkRelationKind::ALL, WorkRelationKind::code, relation_key),
        Field::IdentifierKind => choices(IdentifierKind::ALL, IdentifierKind::code, identifier_key),
        _ => return None,
    })
}

fn code_lists(source: BlockSource) -> Vec<StudioCodeList> {
    [
        (Field::RelationKind, "studio-relation-kinds"),
        (Field::IdentifierKind, "studio-identifier-types"),
    ]
    .into_iter()
    .filter(|(field, _)| {
        source
            .memberships()
            .any(|relation| relation.targets().contains(field))
    })
    .filter_map(|(field, legend)| {
        Some(StudioCodeList {
            field: field.name(),
            legend,
            choices: kind_choices(field)?,
        })
    })
    .collect()
}

fn membership_labels(relation: Membership) -> (&'static str, &'static str) {
    match relation {
        Membership::Subject => ("studio-has-any-subject", "studio-subject-ids"),
        Membership::Agent => ("studio-has-any-agent", "studio-agent-ids"),
        Membership::Contribution => ("studio-has-contribution", "studio-credit-hint"),
        Membership::Role => ("studio-has-any-role", "studio-role-ids"),
        Membership::WorkLink => ("studio-has-work-relation", "studio-link-hint"),
        Membership::InstanceWithIdentifierKind => {
            ("studio-work-identifier", "studio-identifier-codes")
        }
        Membership::IdentifierKind => ("studio-any-identifier", "studio-identifier-codes"),
        Membership::RelationKind => ("studio-any-kind", "studio-link-kinds"),
        Membership::RelatedWork => ("studio-has-any-related-work", "studio-related-work-ids"),
        Membership::Language => ("studio-has-any-language", "studio-language-ids"),
        Membership::PrimaryAgent => ("studio-has-any-primary-agent", "studio-agent-ids"),
    }
}

fn aggregation_label(aggregation: &Aggregation) -> &'static str {
    match aggregation {
        Aggregation::ByColumn(_) => "studio-output-by-column",
        Aggregation::Uniform(count) => match count {
            ColumnAggregate::Present => "studio-output-present",
            ColumnAggregate::Distinct => "studio-output-distinct",
            ColumnAggregate::Sum => "studio-output-sum",
            ColumnAggregate::Avg => "studio-output-avg",
            ColumnAggregate::Min => "studio-output-min",
            ColumnAggregate::Max => "studio-output-max",
        },
    }
}

fn studio_field(
    source: BlockSource,
    field: Field,
) -> (&'static str, &'static str, bool, &'static str) {
    let (name, label) = source.dictionary_entry(field);
    let kind = if field.is_quantity() {
        "quantity"
    } else if FieldComparison::IS_YES.accepts(source, field) {
        "flag"
    } else if FieldComparison::EQ.accepts(source, field) {
        "number"
    } else {
        "text"
    };
    (name, label, source.nullable(field), kind)
}

fn screen<'a>(
    state: &'a AppState,
    session: &'a ActiveSession,
    account: &StaffAccount,
    input: &'a Input,
) -> ReportStudio<'a> {
    let blocks = serde_json::from_str::<Definition>(&input.definition).ok();
    let (source, source_version, default_field, grain_label) =
        input.dictionary(blocks.as_ref().map(|d| d.version));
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
        source: source.name(),
        sql_sources: InventorySource::ALL.map(InventorySource::name).join(", "),
        period,
        funds: None,
        source_version,
        group_labels: blocks
            .as_ref()
            .iter()
            .flat_map(|d| &d.group_by)
            .filter(|field| fields.contains(field))
            .map(|&field| source.dictionary_entry(field).1)
            .collect(),
        max_projection: MAX_PROJECTION,
        count_label: blocks
            .as_ref()
            .and_then(|d| d.count.as_ref())
            .map(aggregation_label),
        default_field: default_field.name(),
        grain_label,
        fields: fields
            .iter()
            .map(|&field| studio_field(source, field))
            .collect(),
        membership_filters: source
            .memberships()
            .map(|relation| {
                let (label, ids) = membership_labels(relation);
                let fields = relation
                    .targets()
                    .iter()
                    .map(|f| f.name())
                    .collect::<Vec<_>>()
                    .join(",");
                (relation.name(), fields, label, ids)
            })
            .collect(),
        code_lists: code_lists(source),
        operand_limit: MAX_OPERANDS,
        comparisons: FieldComparison::ALL
            .into_iter()
            .filter(|op| fields.iter().any(|&field| op.accepts(source, field)))
            .map(|op| {
                let input = match op.input {
                    ComparisonInput::Parameter => "parameter",
                    ComparisonInput::Presence => "presence",
                    ComparisonInput::Flag => "flag",
                };
                (op.block, op.label, op.symbol, input)
            })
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
        sql_position: None,
        generated: None,
        scope: StudioScope::Preview,
        result: None,
        matching_items: None,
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
    if page.source_version == BlockSource::FUND_VERSION {
        page.funds = Some(fund_orders::parameters(state, account, input).await?);
    }
    Ok(page)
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
    let mut copy_source = None;
    if let Some(d) = draft {
        if questions::runs_here(&d) {
            return Redirect::to(&questions::Saved::Own(d.id).address()).into_response();
        }
        input = d.into();
        if open.copy_revision.is_some() {
            copy_source = Some((std::mem::take(&mut input.name), input.revision));
            input.id = 0;
            input.revision = 0;
        }
    } else if open.id != 0 {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut page = match editor(&state, &session, &account, &input).await {
        Ok(page) => page,
        Err(status) => return status.into_response(),
    };
    page.received = received;
    page.runs = recent.into_iter().map(runs::display).collect();
    page.copy_source = copy_source;
    if let Err(status) = populate_library(&mut page, open, library, sql) {
        return status.into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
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
            let Some(&(latest_revision, _, _)) = history.revisions.first() else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            let selected = history.selected;
            let edited_here = !questions::runs_here(&selected);
            if query.edit {
                if !edited_here {
                    return Redirect::to(&questions::Saved::Own(id).address()).into_response();
                }
                if selected.revision == latest_revision {
                    return Redirect::to(&format!("/equipe/relatorios/estudio?id={id}"))
                        .into_response();
                }
                let mut input = Input::from(selected);
                input.source_revision = Some(input.revision);
                // Save against the head observed in the same snapshot as the source.
                input.revision = latest_revision;
                let page = match editor(&state, &session, &account, &input).await {
                    Ok(page) => page,
                    Err(status) => return status.into_response(),
                };
                return ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response();
            }
            let page = ReportHistory {
                csrf: &session.csrf,
                recipients: &history.recipients,
                t: &state.inner.i18n,
                id,
                name: &selected.name,
                revision: selected.revision,
                latest_revision,
                body: &selected.body,
                edited_here,
                revisions: &history.revisions,
                can_export: account.permissions.contains(&Permission::ReportExport),
            };
            ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
        }
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn convert(
    state: &AppState,
    session: &ActiveSession,
    account: &StaffAccount,
    input: &mut Input,
) -> Response {
    let mut sql_position = None;
    let error = if input.format == "to_blocks" {
        match Definition::diagnose_sql(&input.sql) {
            Ok(definition) => {
                let Ok(json) = serde_json::to_string(&definition) else {
                    return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                };
                input.definition = json;
                input.mode = "blocks".into();
                None
            }
            Err(diagnostic) => {
                sql_position = diagnostic.position.map(|p| (p.line, p.column, p.offset));
                Some(match diagnostic.reason {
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
                })
            }
        }
    } else if let Some(sql) = serde_json::from_str::<Definition>(&input.definition)
        .ok()
        .and_then(|d| d.sql())
    {
        input.sql = sql;
        input.mode = "sql".into();
        None
    } else {
        Some("studio-invalid-blocks")
    };
    let mut page = screen(state, session, account, input);
    page.message = error;
    page.sql_position = sql_position;
    let status = if error.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    (status, render(&page)).into_response()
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

    fn dictionary(&self, version: Option<u8>) -> (BlockSource, u8, Field, &'static str) {
        if self.mode == "blocks" && version == Some(BlockSource::FUND_VERSION) {
            return (
                BlockSource::FundOrders,
                BlockSource::FUND_VERSION,
                Field::OrderedAmount,
                "studio-fund-grain",
            );
        }
        if self.mode == "blocks"
            && let Some(branch) = version.and_then(BranchSource::for_version)
        {
            let (field, grain) = match branch {
                BranchSource::Circulation => (Field::Checkouts, "studio-circulation-grain"),
                BranchSource::Patrons => (Field::Active, "studio-patrons-grain"),
            };
            return (BlockSource::Assigned(branch), branch as u8, field, grain);
        }
        let inventory = version
            .and_then(InventorySource::for_version)
            .unwrap_or(InventorySource::Inventory);
        let grain = match inventory {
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
        };
        (
            inventory.into(),
            inventory as u8,
            inventory.count_dimension(),
            grain,
        )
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
        blocks.sql().map(PreviewQuery::Inventory).ok_or(invalid)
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
    let needs_sql = input.mode == "sql" || matches!(input.format.as_str(), "to_sql" | "to_blocks");
    if (needs_sql && !page.can_sql)
        || (!matches!(
            input.format.as_str(),
            "html" | "browse" | "summary" | "count" | "save" | "to_sql" | "to_blocks"
        ) && !page.can_export)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !matches!(input.mode.as_str(), "sql" | "blocks") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if page.period.is_some()
        && let Err(status) = circulation_access(&state, &account).await
    {
        return status.into_response();
    }
    if (page.period.is_some() || page.funds.is_some())
        && !matches!(
            input.format.as_str(),
            "html" | "save" | "csv" | "tsv" | "json" | "ods" | "xlsx"
        )
    {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    }
    if matches!(input.format.as_str(), "to_blocks" | "to_sql") {
        return convert(&state, &session, &account, &mut input);
    }
    let csv = super::report_download::Delimited::csv(input.csv_semicolon, input.csv_bom);
    let full = Action::from_action(&input.format, csv);
    if input.mode == "blocks"
        && page.count_label.is_some()
        && !matches!(full, Some(Action::Summary(_)))
        && (full.is_some() || input.format == "browse")
    {
        let mut page = page;
        page.message = Some("studio-count-scope");
        return (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response();
    }
    let response = if let Some(action) = full {
        full_inventory(&state, &headers, &account, &input, page, action).await
    } else if input.format == "browse" {
        browse(&state, &input, page).await
    } else {
        preview(&state, &headers, &account, &input, page, csv).await
    };
    runs::release(&state, account.id, &input, full, response).await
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
    if let PreviewQuery::Inventory(sql) = &query
        && input.mode == "blocks"
    {
        page.generated = Some(sql.clone());
    }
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
    let values = state.inner.config.fund_values;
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
    page.result = Some(display_groups(state, &page, result).await);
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

// Only the block compiler guarantees that the leading columns are group keys.
// A SQL draft may use the same column names while retaining inactive blocks.
async fn display_groups(
    state: &AppState,
    page: &ReportStudio<'_>,
    result: elzevir_app::reports::studio::Preview,
) -> StudioResult {
    let mut table = display(result);
    if page.mode != "blocks" || table.rows.is_empty() || page.group_labels.is_empty() {
        return table;
    }
    let Some(source) = InventorySource::for_version(page.source_version) else {
        return table;
    };
    let dimension = source.count_dimension().name();
    let keys = table
        .columns
        .iter()
        .take(page.group_labels.len())
        .map(String::as_str);
    let is_branch =
        |key: &str| key == Field::HomeBranchId.name() || key == Field::HoldingBranchId.name();
    // Directory names are optional. A missing directory must not hide chart categories.
    let mut branches = std::collections::HashMap::new();
    if keys.clone().any(is_branch)
        && let Ok(names) = templates::branches(state).await
    {
        branches.extend(names.into_iter().map(|(id, name)| (id.to_string(), name)));
    }
    for (index, key) in keys.enumerate() {
        let categories;
        let labels = if key == dimension {
            let (_, zero, one) = elzevir_web_templates::SourceCounts::dimension_labels(dimension);
            categories = std::collections::HashMap::from([
                ("0".to_owned(), page.t.get(zero)),
                ("1".to_owned(), page.t.get(one)),
            ]);
            &categories
        } else if is_branch(key) {
            &branches
        } else if let Some(choices) = source.field(key).and_then(kind_choices) {
            categories = choices
                .into_iter()
                .map(|(code, label)| (code.to_string(), page.t.get(label)))
                .collect();
            &categories
        } else {
            continue;
        };
        for row in &mut table.rows {
            if let Some(Some(value)) = row.get_mut(index)
                && let Some(label) = labels.get(value)
            {
                value.push_str(" · ");
                value.push_str(label);
            }
        }
    }
    table
}

async fn full_inventory(
    state: &AppState,
    headers: &HeaderMap,
    account: &StaffAccount,
    input: &Input,
    mut page: ReportStudio<'_>,
    action: Action,
) -> Response {
    if input.mode != "blocks" {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Ok(definition) = serde_json::from_str::<Definition>(&input.definition) else {
        page.message = Some("studio-invalid-blocks");
        return (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response();
    };
    let prepared = match inventory_snapshot::prepare(state, definition, input.value, action).await {
        Ok(export) => export,
        Err(StatusCode::UNPROCESSABLE_ENTITY) => {
            page.message = Some(match action {
                Action::Summary(_) => "studio-summary-refused",
                Action::Count => "studio-count-refused",
                Action::Download(_) => "studio-full-export-refused",
            });
            return (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response();
        }
        Err(status) => return status.into_response(),
    };
    match access(state, headers).await {
        Ok((_, current)) if current.id == account.id => match prepared {
            Prepared::Summary(result, None, _) => {
                page.scope = StudioScope::Summary;
                page.result = Some(display_groups(state, &page, result).await);
                ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
            }
            Prepared::Count(count) => {
                page.matching_items = Some(count);
                ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
            }
            Prepared::Summary(result, Some(format), source)
                if current.permissions.contains(&Permission::ReportExport) =>
            {
                format.summary(source, &result)
            }
            Prepared::Download(export)
                if current.permissions.contains(&Permission::ReportExport) =>
            {
                export.response()
            }
            Prepared::Summary(_, Some(_), _) | Prepared::Download(_) => {
                StatusCode::FORBIDDEN.into_response()
            }
        },
        Ok(_) => StatusCode::FORBIDDEN.into_response(),
        Err(response) => *response,
    }
}

async fn browse(state: &AppState, input: &Input, mut page: ReportStudio<'_>) -> Response {
    if input.mode != "blocks" {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Ok(definition) = serde_json::from_str::<Definition>(&input.definition) else {
        page.message = Some("studio-invalid-blocks");
        return (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response();
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    if input.after.is_none() && input.after_position.is_some() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let value = input.value;
    let after = input.after.map(|id| PageCursor {
        id,
        position: input.after_position,
    });
    match tokio::task::spawn_blocking(move || {
        let _slot = slot;
        reader.inventory_page(definition, value, after)
    })
    .await
    {
        Ok(Ok((result, next))) => {
            page.scope = StudioScope::Live(next.map(|c| (c.id, c.position)));
            page.result = Some(display(result));
            ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
        }
        Ok(Err(PreviewError::Refused)) => {
            page.message = Some("studio-invalid-blocks");
            (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response()
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[derive(Deserialize)]
struct HeadingInput {
    csrf: String,
    prefix: Option<String>,
    after: Option<i64>,
    ids: Option<String>,
}

async fn heading_choices(
    State(state): State<AppState>,
    headers: HeaderMap,
    class: AuthorityClass,
    Form(input): Form<HeadingInput>,
) -> Response {
    let lookup = match (input.prefix, input.after, input.ids) {
        (Some(text), after, None) if after.is_none_or(|id| id > 0) => {
            let Some(prefix) = elzevir_app::suggestions::lookup_prefix(&text)
                .filter(|s| s.chars().count() <= 128 && !s.contains('\0'))
            else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            HeadingLookup::Prefix {
                prefix: prefix.to_owned(),
                after,
            }
        }
        (None, None, Some(ids)) => {
            let Some(operands) = MembershipOperand::parse(&ids) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            HeadingLookup::Selected(operands)
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    choices(state, headers, Some(&input.csrf), move |reader, _| {
        let page = reader.heading_choices(class, lookup)?;
        let key = match class {
            AuthorityClass::Agent => "agents",
            AuthorityClass::Subject => "subjects",
        };
        Ok(serde_json::json!({(key): page.choices, "more": page.more, "limit": MAX_OPERANDS}))
    })
    .await
}

async fn choices(
    state: AppState,
    headers: HeaderMap,
    csrf: Option<&str>,
    load: impl FnOnce(&dyn ReportReader, &StaffAccount) -> Result<serde_json::Value, ReportError>
    + Send
    + 'static,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if csrf.is_some_and(|token| !tokens_match(&session.csrf, token)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let operator = account.id;
    let Ok(Ok(data)) = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        load(reader.as_ref(), &account)
    })
    .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match access(&state, &headers).await {
        Ok((_, current)) if current.id == operator => {
            ([(header::CACHE_CONTROL, "no-store")], axum::Json(data)).into_response()
        }
        _ => StatusCode::FORBIDDEN.into_response(),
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
    let terms = |vocabulary: Vocabulary, key: &'static str| {
        get(move |State(state), headers| {
            choices(state, headers, None, move |reader, _| {
                let terms = reader.term_choices(vocabulary)?;
                Ok(serde_json::json!({(key): terms, "limit": MAX_OPERANDS}))
            })
        })
    };
    let headings = |class: AuthorityClass| {
        axum::routing::post(move |state, headers, form| {
            heading_choices(state, headers, class, form)
        })
        .layer(axum::extract::DefaultBodyLimit::max(2048))
    };
    axum::Router::new()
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
        .route("/equipe/relatorios/estudio/modelos", get(templates::list))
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
            "/equipe/relatorios/estudio/idiomas",
            terms(Vocabulary::Language, "languages"),
        )
        .route(
            "/equipe/relatorios/estudio/funcoes",
            terms(Vocabulary::Relator, "roles"),
        )
        .route(
            "/equipe/relatorios/estudio/assuntos",
            headings(AuthorityClass::Subject),
        )
        .route(
            "/equipe/relatorios/estudio/agentes",
            headings(AuthorityClass::Agent),
        )
        .route(
            "/equipe/relatorios/estudio/blocos",
            get(vocabulary::vocabulary),
        )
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
        .route(
            "/equipe/relatorios/devolucoes",
            get(super::reports::daily_returns),
        )
        .route("/equipe/relatorios", get(super::reports::page))
        .route(
            "/equipe/relatorios/estudio",
            get(page)
                .post(run)
                .layer(axum::extract::DefaultBodyLimit::max(32768)),
        )
}
