// SPDX-License-Identifier: GPL-3.0-or-later
//! Editable starting definitions for reports.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::modules::ModuleSwitches;
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::catalog::{
    Aggregation, BlockSource, BranchSource, ColumnAggregate, Field, InventorySource, Membership,
};
use elzevir_app::reports::definition::{self, Condition, Filter, Operand, Test};
use elzevir_app::reports::ready::{Group, READY, Ready};
use elzevir_app::reports::studio::{Definition, Draft, Predicate, PreviewError};
use elzevir_app::staff::{Permission, StaffAccount, StaffId};
use elzevir_web_templates::{I18n, ReadyGroup};
use serde::Deserialize;

use super::questions::Saved;
use super::{Input, access};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Template {
    FundOrders,
    Circulation,
    Patrons,
    Bibliographic,
    WorkHoldings,
    WorkHoldingsSummary,
    HubHoldings,
    InstanceHoldings,
    WorksWithoutItems,
    HubsWithoutWorks,
    InstancesWithoutItems,
    WorksBySubject,
    InstancesBySubject,
    ItemsBySubject,
    WorksByAgent,
    InstancesByAgent,
    ItemsByAgent,
    WorksByRole,
    InstancesByRole,
    ItemsByRole,
    WorksByRelatedWork,
    InstancesByRelatedWork,
    ItemsByRelatedWork,
    WorksByLanguage,
    InstancesByLanguage,
    ItemsByLanguage,
    Contributions,
    WorkSubjects,
    WorkLanguages,
    WorkRelations,
    WorksByIdentifierType,
    InstancesByIdentifierType,
    ItemsByIdentifierType,
    InstanceIdentifiers,
    Subjects,
    Agents,
    OwningBranchSummary,
    HoldingBranchSummary,
    OwningBranch,
    HoldingBranch,
    Withdrawn,
}

#[derive(Deserialize)]
pub(super) struct TemplateQuery {
    template: Template,
    branch: Option<i64>,
}

pub(super) async fn branches(state: &AppState) -> Result<Vec<(i64, String)>, StatusCode> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    tokio::task::spawn_blocking(move || {
        catalog.codes().map(|codes| {
            codes
                .branches
                .into_iter()
                .map(|b| (b.id.0, b.name))
                .collect()
        })
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

pub(super) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match access(&state, &headers).await {
        Ok(pair) => page(&state, &pair, None).await,
        Err(response) => *response,
    }
}

/// The templates and the ready reports, with why one of these was not saved.
async fn page(
    state: &AppState,
    (session, account): &(ActiveSession, StaffAccount),
    refused: Option<&'static str>,
) -> Response {
    if state.reports.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let branches = match branches(state).await {
        Ok(rows) => rows,
        Err(status) => return status.into_response(),
    };
    let mut operational = Vec::new();
    if state.budgets.is_some() && super::fund_orders::allowed(account) {
        operational.push(("pedidos-por-fundo", "studio-fund-orders"));
        operational.push(("modelo?template=fund_orders", "studio-fund-editor"));
    }
    if account.permissions.contains(&Permission::OperateDesk) {
        operational.push(("circulacao", "studio-circulation"));
        if super::circulation_access(state, account).await.is_ok() {
            if super::guided::allowed(session, account) {
                operational.push(("assistente", "studio-guided"));
            }
            operational.push(("modelo?template=circulation", "studio-circulation-editor"));
            operational.push(("modelo?template=patrons", "studio-patrons-editor"));
        }
        operational.push(("circulacao-por-unidade", "studio-circulation-compare"));
        operational.push(("leitores", "studio-patrons"));
    }
    let page = elzevir_web_templates::ReportTemplates {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        refused,
        ready: offered(&account.permissions, &state.module_switches()),
        branches,
        operational,
        can_sql: account.permissions.contains(&Permission::ReportSql),
    };
    let status = refused.map_or(StatusCode::OK, |_| StatusCode::CONFLICT);
    (status, [(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}

/// The ready reports an account with these permissions can run, by what they are about, without
/// those of a module that is off.
fn offered(permissions: &BTreeSet<Permission>, modules: &ModuleSwitches) -> Vec<ReadyGroup> {
    (Group::ALL.into_iter())
        .filter(|group| (group.module()).is_none_or(|module| modules.is_on(module)))
        .map(|group| {
            let reports = (READY.iter())
                .filter(|ready| ready.group == group && may_run(permissions, ready))
                .map(|ready| (ready.name, ready.title));
            ReadyGroup {
                title: group.title(),
                note: group.note(),
                reports: reports.collect(),
            }
        })
        .filter(|group| !group.reports.is_empty())
        .collect()
}

/// Whether an account with these permissions sees what a ready report is about.
fn may_run(permissions: &BTreeSet<Permission>, ready: &Ready) -> bool {
    (ready.needs.iter()).all(|needed| permissions.contains(needed))
}

#[derive(Deserialize)]
pub(super) struct Taken {
    csrf: String,
    report: String,
}

/// Saves a copy of a ready report in the operator's library and opens it where it runs.
pub(super) async fn take(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Taken>,
) -> Response {
    let who = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if !tokens_match(&who.0.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(ready) = Ready::by_name(&form.report) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if (ready.group.module()).is_some_and(|module| !state.module_switches().is_on(module)) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !may_run(&who.1.permissions, ready) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let title = t.get(ready.title);
    let Ok(definition) = ready.written(|key| t.get(key)) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    match keep(reader, who.1.id, title, definition).await {
        Ok(address) => Redirect::to(&address).into_response(),
        Err(StatusCode::CONFLICT) => page(&state, &who, Some("studio-ready-not-saved")).await,
        Err(status) => status.into_response(),
    }
}

/// Saves a definition of version 2 as a new report of the operator, and says where it runs.
/// A conflict is a title the library has already, or a full library.
async fn keep(
    reader: Arc<dyn ReportReader>,
    operator: StaffId,
    name: String,
    body: String,
) -> Result<String, StatusCode> {
    let draft = Draft {
        id: 0,
        name,
        revision: 0,
        mode: "blocks".into(),
        body,
    };
    match tokio::task::spawn_blocking(move || reader.save_draft(operator, draft)).await {
        Ok(Ok(id)) => Ok(Saved::Own(id).address()),
        Ok(Err(PreviewError::Refused | PreviewError::Told(_))) => Err(StatusCode::CONFLICT),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

pub(super) async fn open(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<TemplateQuery>,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if state.reports.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if matches!(query.template, Template::Circulation | Template::Patrons)
        && let Err(status) = super::circulation_access(&state, &account).await
    {
        return super::circulation_refused(&account, status);
    }
    let input = match template_input(&state, &account, query).await {
        Ok(input) => input,
        Err(status) => return status.into_response(),
    };
    super::start(&state, &session, &account, &input, None).await
}

async fn template_input(
    state: &AppState,
    account: &StaffAccount,
    query: TemplateQuery,
) -> Result<Input, StatusCode> {
    let t = &state.inner.i18n;
    match query.template {
        kind @ (Template::OwningBranch | Template::HoldingBranch) => {
            branch_template(state, kind, query.branch).await
        }
        Template::Withdrawn => withdrawn_template(account, t.get("studio-template-withdrawn")),
        // The blocks tell nothing of the funds, but nobody starts what they may not run.
        Template::FundOrders if !super::fund_orders::allowed(account) => Err(StatusCode::FORBIDDEN),
        kind => fixed_template(t, kind),
    }
}

/// The templates that are the same for everyone who may open them.
fn fixed_template(t: &I18n, kind: Template) -> Result<Input, StatusCode> {
    use InventorySource::{Bibliographic, InstanceHoldings, Instances, Works};
    use Membership::{Agent, Language, RelatedWork, Role, Subject};

    let all = |source, title| unfiltered_template(t.get(title), source);
    let by = |source, relation, title| membership_template(t.get(title), source, relation);
    match kind {
        // Each needs a branch or a permission of its own.
        Template::OwningBranch | Template::HoldingBranch | Template::Withdrawn => {
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
        Template::OwningBranchSummary => {
            branch_summary(t.get("studio-template-owning-summary"), Field::HomeBranchId)
        }
        Template::HoldingBranchSummary => branch_summary(
            t.get("studio-template-holding-summary"),
            Field::HoldingBranchId,
        ),
        Template::FundOrders => {
            unfiltered_template(t.get("studio-fund-balances"), BlockSource::FundOrders)
        }
        Template::Circulation => unfiltered_template(
            t.get("studio-circulation-compare"),
            BlockSource::Assigned(BranchSource::Circulation),
        ),
        Template::Patrons => unfiltered_template(
            t.get("studio-patrons"),
            BlockSource::Assigned(BranchSource::Patrons),
        ),
        Template::Bibliographic => bibliographic_template(t.get("studio-template-bibliographic")),
        Template::WorksBySubject => by(Works, Subject, "studio-template-subject-works"),
        Template::InstancesBySubject => by(Instances, Subject, "studio-template-subject-instances"),
        Template::ItemsBySubject => by(Bibliographic, Subject, "studio-template-subject-items"),
        Template::WorksByAgent => by(Works, Agent, "studio-template-agent-works"),
        Template::InstancesByAgent => by(Instances, Agent, "studio-template-agent-instances"),
        Template::ItemsByAgent => by(Bibliographic, Agent, "studio-template-agent-items"),
        Template::WorksByRole => by(Works, Role, "studio-template-role-works"),
        Template::InstancesByRole => by(Instances, Role, "studio-template-role-instances"),
        Template::ItemsByRole => by(Bibliographic, Role, "studio-template-role-items"),
        Template::WorksByRelatedWork => by(Works, RelatedWork, "studio-template-related-works"),
        Template::InstancesByRelatedWork => {
            by(Instances, RelatedWork, "studio-template-related-instances")
        }
        Template::ItemsByRelatedWork => {
            by(Bibliographic, RelatedWork, "studio-template-related-items")
        }
        Template::WorksByLanguage => by(Works, Language, "studio-template-language-works"),
        Template::InstancesByLanguage => {
            by(Instances, Language, "studio-template-language-instances")
        }
        Template::ItemsByLanguage => by(Bibliographic, Language, "studio-template-language-items"),
        Template::HubsWithoutWorks => {
            without_children_template(t.get("studio-template-hubs"), InventorySource::Hubs)
        }
        Template::WorksWithoutItems => {
            without_children_template(t.get("studio-template-works"), Works)
        }
        Template::WorkHoldings => all(InventorySource::WorkHoldings, "studio-template-holdings"),
        Template::WorkHoldingsSummary => {
            holdings_summary(t.get("studio-template-holdings-summary"))
        }
        Template::HubHoldings => all(InventorySource::HubHoldings, "studio-template-hub-holdings"),
        Template::InstanceHoldings => all(InstanceHoldings, "studio-template-instance-holdings"),
        Template::WorkSubjects => all(InventorySource::WorkSubjects, "studio-template-assignments"),
        Template::WorksByIdentifierType => by(
            Works,
            Membership::InstanceWithIdentifierKind,
            "studio-template-identifier-works",
        ),
        Template::InstancesByIdentifierType => by(
            Instances,
            Membership::IdentifierKind,
            "studio-template-identifier-instances",
        ),
        Template::ItemsByIdentifierType => by(
            Bibliographic,
            Membership::IdentifierKind,
            "studio-template-identifier-items",
        ),
        Template::InstanceIdentifiers => all(
            InventorySource::InstanceIdentifiers,
            "studio-template-identifiers",
        ),
        Template::WorkRelations => all(InventorySource::WorkRelations, "studio-template-relations"),
        Template::WorkLanguages => all(InventorySource::WorkLanguages, "studio-template-languages"),
        Template::Subjects => all(InventorySource::Subjects, "studio-template-subjects"),
        Template::Agents => all(InventorySource::Agents, "studio-template-agents"),
        Template::Contributions => all(
            InventorySource::Contributions,
            "studio-template-contributions",
        ),
        Template::InstancesWithoutItems => {
            without_children_template(t.get("studio-template-instances"), Instances)
        }
    }
}

const WITHDRAWN: &str = "SELECT item_id, instance_id, home_branch_id, holding_branch_id FROM inventory_v1 WHERE withdrawn = 1 ORDER BY item_id";

fn withdrawn_template(account: &StaffAccount, name: String) -> Result<Input, StatusCode> {
    if !account.permissions.contains(&Permission::ReportSql) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(Input {
        name,
        sql: WITHDRAWN.into(),
        mode: "sql".into(),
        ..Input::default()
    })
}

async fn branch_template(
    state: &AppState,
    kind: Template,
    branch: Option<i64>,
) -> Result<Input, StatusCode> {
    let branch = branch.filter(|id| *id > 0).ok_or(StatusCode::BAD_REQUEST)?;
    if !branches(state).await?.iter().any(|(id, _)| *id == branch) {
        return Err(StatusCode::NOT_FOUND);
    }
    let (title, field) = if matches!(kind, Template::OwningBranch) {
        ("studio-template-owning", Field::HomeBranchId)
    } else {
        ("studio-template-holding", Field::HoldingBranchId)
    };
    let definition = of_branch(field, branch).ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Input {
        name: state.inner.i18n.get(title),
        definition,
        ..Input::default()
    })
}

/// The report of a branch, which asks for none.
fn of_branch(field: Field, branch: i64) -> Option<String> {
    let old = serde_json::from_str(&branch_blocks(field)).ok()?;
    let mut report = definition::convert(&old, &|_| None).ok()?;
    report.questions.clear();
    if let Some(Filter::Where(Condition {
        is: Test::Equal(value),
        ..
    })) = &mut report.filter
    {
        *value = Operand::Number(branch);
    }
    serde_json::to_string(&report).ok()
}

fn branch_blocks(field: Field) -> String {
    serde_json::json!({
        "version": 1,
        "columns": Field::ALL,
        "filter": {"equal": field}
    })
    .to_string()
}

fn holdings_summary(name: String) -> Result<Input, StatusCode> {
    use ColumnAggregate::{Avg, Max, Present, Sum};

    summary_template(
        name,
        InventorySource::WorkHoldings,
        vec![],
        [
            (Field::WorkId, Present),
            (Field::InstanceCount, Sum),
            (Field::ItemCount, Sum),
            (Field::WithdrawnCount, Sum),
            (Field::ItemCount, Avg),
            (Field::ItemCount, Max),
        ],
    )
}

fn branch_summary(name: String, key: Field) -> Result<Input, StatusCode> {
    use ColumnAggregate::{Distinct, Present};

    summary_template(
        name,
        InventorySource::Bibliographic,
        vec![key],
        [
            (Field::ItemId, Present),
            (Field::InstanceId, Distinct),
            (Field::WorkId, Distinct),
        ],
    )
}

fn summary_template(
    name: String,
    source: InventorySource,
    group_by: Vec<Field>,
    measures: impl IntoIterator<Item = (Field, ColumnAggregate)>,
) -> Result<Input, StatusCode> {
    let (columns, operations) = measures.into_iter().unzip();
    block_input(
        name,
        &Definition {
            version: source as u8,
            columns,
            filter: None,
            count: Some(Aggregation::ByColumn(operations)),
            group_by,
        },
    )
}

fn bibliographic_template(name: String) -> Result<Input, StatusCode> {
    block_template(
        name,
        InventorySource::Bibliographic,
        vec![
            Field::ItemId,
            Field::InstanceId,
            Field::WorkId,
            Field::HubId,
        ],
        None,
    )
}

fn unfiltered_template(name: String, source: impl Into<BlockSource>) -> Result<Input, StatusCode> {
    let source = source.into();
    block_template(name, source, source.fields().to_vec(), None)
}

fn without_children_template(name: String, source: InventorySource) -> Result<Input, StatusCode> {
    block_template(
        name,
        source,
        source.fields().to_vec(),
        Some(Predicate::Equal(source.count_dimension())),
    )
}

fn membership_template(
    name: String,
    source: InventorySource,
    relation: Membership,
) -> Result<Input, StatusCode> {
    block_template(
        name,
        source,
        source.fields().to_vec(),
        Some(
            relation
                .predicate(":value".into())
                .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?,
        ),
    )
}

fn block_template(
    name: String,
    source: impl Into<BlockSource>,
    columns: Vec<Field>,
    filter: Option<Predicate>,
) -> Result<Input, StatusCode> {
    let source = source.into();
    let blocks = Definition {
        count: None,
        group_by: Vec::new(),
        version: match source {
            BlockSource::FundOrders => BlockSource::FUND_VERSION,
            BlockSource::Assigned(branch) => branch as u8,
            BlockSource::Inventory(inventory) => inventory as u8,
        },
        columns,
        filter,
    };
    block_input(name, &blocks)
}

fn block_input(name: String, blocks: &Definition) -> Result<Input, StatusCode> {
    Ok(Input {
        name,
        sql: if InventorySource::for_version(blocks.version).is_some() {
            blocks.sql().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?
        } else {
            String::new()
        },
        definition: serde_json::to_string(blocks).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        ..Input::default()
    })
}

#[cfg(test)]
pub(super) mod tests {
    use elzevir_app::reports::definition::{self, Show};

    use super::*;

    const ALL: [Template; 41] = [
        Template::FundOrders,
        Template::Circulation,
        Template::Patrons,
        Template::Bibliographic,
        Template::WorkHoldings,
        Template::WorkHoldingsSummary,
        Template::HubHoldings,
        Template::InstanceHoldings,
        Template::WorksWithoutItems,
        Template::HubsWithoutWorks,
        Template::InstancesWithoutItems,
        Template::WorksBySubject,
        Template::InstancesBySubject,
        Template::ItemsBySubject,
        Template::WorksByAgent,
        Template::InstancesByAgent,
        Template::ItemsByAgent,
        Template::WorksByRole,
        Template::InstancesByRole,
        Template::ItemsByRole,
        Template::WorksByRelatedWork,
        Template::InstancesByRelatedWork,
        Template::ItemsByRelatedWork,
        Template::WorksByLanguage,
        Template::InstancesByLanguage,
        Template::ItemsByLanguage,
        Template::Contributions,
        Template::WorkSubjects,
        Template::WorkLanguages,
        Template::WorkRelations,
        Template::WorksByIdentifierType,
        Template::InstancesByIdentifierType,
        Template::ItemsByIdentifierType,
        Template::InstanceIdentifiers,
        Template::Subjects,
        Template::Agents,
        Template::OwningBranchSummary,
        Template::HoldingBranchSummary,
        Template::OwningBranch,
        Template::HoldingBranch,
        Template::Withdrawn,
    ];

    /// The definition a template puts in the editor.
    fn blocks(t: &I18n, template: Template) -> String {
        match template {
            Template::OwningBranch => branch_blocks(Field::HomeBranchId),
            Template::HoldingBranch => branch_blocks(Field::HoldingBranchId),
            // Written in SQL, which the Studio already turns into blocks.
            Template::Withdrawn => {
                serde_json::to_string(&Definition::from_sql(WITHDRAWN).unwrap()).unwrap()
            }
            _ => fixed_template(t, template).unwrap().definition,
        }
    }

    /// The version 2 of each template that has one, with the name of the template.
    pub(in crate::report_studio) fn converted() -> Vec<(String, serde_json::Value)> {
        let t = I18n::english().unwrap();
        (ALL.into_iter())
            .filter_map(|template| {
                let old: Definition = serde_json::from_str(&blocks(&t, template)).unwrap();
                let new = definition::convert(&old, &|_| None).ok()?;
                Some((format!("{template:?}"), serde_json::to_value(new).unwrap()))
            })
            .collect()
    }

    #[test]
    fn every_template_converts_to_the_version_2_definition() {
        let t = I18n::english().unwrap();
        let (mut rows, mut summaries) = (0, 0);
        for template in ALL {
            match definition::open(&blocks(&t, template)) {
                Ok(report) => match report.definition().show {
                    Show::Rows(_) => rows += 1,
                    Show::Summary(_) => summaries += 1,
                },
                Err(error) => panic!("{template:?}: {error}"),
            }
        }
        assert_eq!((rows, summaries), (38, 3));
    }
}
