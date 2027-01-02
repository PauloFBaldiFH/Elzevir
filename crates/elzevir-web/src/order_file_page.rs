// SPDX-License-Identifier: GPL-3.0-or-later
//! The page that makes a basket's lines from a staged MARC file
//! (docs/specs/acquisitions/orders.md, item 15; Koha: `addorderiso2709.pl`): the
//! operator's batches, the records of the one chosen with the lines each makes, and the
//! lines made.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::baskets::StoredBasket;
use elzevir_app::file_ordering::{FileFund, PlanProblem, PlanTerms, PlannedLine, plan};
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchReply, BatchState, BatchSummary, OrderBatch, OrderPick,
};
use elzevir_app::import::ordering::{OrderRecord, OrderSource, OrderTarget};
use elzevir_app::import_detection::ImportFormat;
use elzevir_app::order_file::{FileOrderProblem, read};
use elzevir_app::order_line_items::{FileCopies, LineCopies, OrderItems, made_on_ordering};
use elzevir_app::order_lines::{LineCommand, LineOrder, LineOutput, OrderLines};
use elzevir_app::suggestion_cost::{CostChoices, FundChoice};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{
    I18n, OrderFileBatch, OrderFileChosen, OrderFileMade, OrderFileRecord, StaffOrderFile,
};
use serde::Deserialize;

use crate::baskets::{Opened, basket_page, blocking, unavailable};
use crate::budgets::{amount_text, decimal_mark};
use crate::order_line_items::{self, ItemsTyped};
use crate::order_line_pages::{open_basket, rounding, send};
use crate::security::tokens_match;
use crate::serials::patterns::today;
use crate::suggestion_cost::fund_groups;
use crate::{AppState, render};

/// How many records a page shows.
const PAGE: u64 = 20;

/// Most fields one form may send: a page's records, the fund, the token and the Items'.
const MAX_FIELDS: usize = 40;

/// Where the page of basket `id` is.
fn page_of(basket: &StoredBasket) -> String {
    format!("{}/linhas/arquivo", basket_page(basket.id))
}

/// Query string of the page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct FileParams {
    #[serde(default)]
    lote: Option<String>,
    #[serde(default)]
    de: Option<u64>,
}

/// What the page needs besides the basket.
struct Context {
    opened: Opened,
    lines: Arc<dyn OrderLines>,
    basket: StoredBasket,
    vendor: Purchasing,
    funds: Vec<FundChoice>,
}

impl Context {
    fn terms<'a>(&'a self, state: &AppState) -> PlanTerms<'a> {
        PlanTerms {
            mark: decimal_mark(&state.inner.i18n),
            vendor: &self.vendor,
            items_now: made_on_ordering(
                self.basket.basket.items_made,
                state.technical().create_items().value,
                self.basket.basket.standing,
            ),
        }
    }
}

/// The operator, basket `id` they may add lines to, its vendor and the funds offered;
/// the answer that ends the request otherwise.
async fn context(state: &AppState, headers: &HeaderMap, id: i64) -> Result<Context, Response> {
    let (opened, lines, basket) = open_basket(state, headers, id).await.map_err(|r| *r)?;
    let vendor = crate::baskets::vendor_of(&opened.vendors, basket.vendor)
        .await
        .map_err(|r| *r)?;
    let reader = Arc::clone(&lines);
    let staff = opened.session.identity.id;
    let CostChoices { funds, .. } = blocking(move || reader.line_choices(staff, None, None))
        .await
        .map_err(|r| *r)?;
    Ok(Context {
        opened,
        lines,
        basket,
        vendor: vendor.vendor.purchasing,
        funds: funds.into_iter().filter(|fund| fund.active).collect(),
    })
}

/// Runs `command` on the operator's own batches; `None` when the library imports nothing.
async fn batches(
    state: &AppState,
    opened: &Opened,
    command: BatchCommand,
) -> Option<Result<BatchReply, BatchError>> {
    let imports = state.imports.clone()?;
    Some(
        imports
            .run_as(opened.session.identity.clone(), command)
            .await,
    )
}

/// `GET /equipe/aquisicao/cestas/{id}/linhas/arquivo` (item 15): the operator's batches,
/// or with `?lote=` a page of its records and the lines each makes.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<FileParams>,
) -> Response {
    let context = match context(&state, &headers, id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let chosen = match params.lote {
        None => None,
        Some(batch) => match chosen(&state, &context, batch, params.de.unwrap_or(0)).await {
            Ok(chosen) => Some(chosen),
            Err(response) => return response,
        },
    };
    page(&state, &context, None, chosen).await
}

/// The page, listing the operator's batches when none is chosen.
async fn page(
    state: &AppState,
    context: &Context,
    made: Option<OrderFileMade>,
    chosen: Option<OrderFileChosen>,
) -> Response {
    let t = &state.inner.i18n;
    let action = page_of(&context.basket);
    let batches = if chosen.is_some() {
        Vec::new()
    } else {
        match batches(state, &context.opened, BatchCommand::List).await {
            None => return StatusCode::NOT_FOUND.into_response(),
            // A closed batch has nothing left to order (Koha lists staged batches only).
            Some(Ok(BatchReply::List(summaries))) => summaries
                .iter()
                .filter(|summary| summary.state != BatchState::Closed)
                .map(|summary| listed(t, &action, summary))
                .collect(),
            Some(_) => return unavailable(),
        }
    };
    render(&StaffOrderFile {
        t,
        csrf: &context.opened.session.csrf,
        basket: context.basket.basket.name.clone(),
        basket_page: basket_page(context.basket.id),
        action,
        made,
        batches,
        chosen,
    })
}

/// One of the operator's batches: here when it is a reviewed MARC file, else its review.
fn listed(t: &I18n, action: &str, summary: &BatchSummary) -> OrderFileBatch {
    let marc = summary.selected.map_or_else(
        || ["Iso2709", "MarcXml", "MarcText"].contains(&summary.format.as_str()),
        |format| {
            matches!(
                format,
                ImportFormat::Iso2709 | ImportFormat::MarcXml | ImportFormat::MarcText
            )
        },
    );
    let ready = summary.state == BatchState::Ready && summary.class.is_none() && marc;
    let detail = if ready {
        String::new()
    } else if marc {
        t.get("order-file-needs-review")
    } else {
        t.get("order-file-not-marc")
    };
    OrderFileBatch {
        url: if ready {
            format!("{action}?lote={}", summary.id)
        } else {
            format!("/equipe/acervo/importar/{}", summary.id)
        },
        label: t.get_texts(
            "order-file-batch",
            &[
                ("id", summary.id.as_str()),
                ("format", summary.format.as_str()),
            ],
        ),
        detail,
    }
}

/// The batch's revision; the answer that ends the request when it is not the operator's.
async fn revision(state: &AppState, context: &Context, batch: &str) -> Result<u64, Response> {
    match batches(state, &context.opened, BatchCommand::List).await {
        None => Err(StatusCode::NOT_FOUND.into_response()),
        Some(Ok(BatchReply::List(summaries))) => summaries
            .iter()
            .find(|summary| summary.id == batch)
            .map(|summary| summary.revision)
            .ok_or_else(|| StatusCode::NOT_FOUND.into_response()),
        Some(_) => Err(unavailable()),
    }
}

/// Reads `pick` of `batch` at `revision`.
async fn ordered(
    state: &AppState,
    context: &Context,
    batch: String,
    revision: u64,
    pick: OrderPick,
) -> Result<OrderBatch, Response> {
    let command = BatchCommand::Order(batch.clone(), revision, pick);
    match batches(state, &context.opened, command).await {
        Some(Ok(BatchReply::Order(order))) => Ok(*order),
        None | Some(Err(BatchError::Missing(_))) => Err(StatusCode::NOT_FOUND.into_response()),
        // Not ready, stale or not a MARC file: its review says what it needs.
        Some(Err(BatchError::Conflict(_) | BatchError::Refused(_) | BatchError::Invalid(_))) => {
            Err(
                axum::response::Redirect::to(&format!("/equipe/acervo/importar/{batch}"))
                    .into_response(),
            )
        }
        Some(_) => Err(unavailable()),
    }
}

/// A page of `batch`'s records from `from`.
async fn chosen(
    state: &AppState,
    context: &Context,
    batch: String,
    from: u64,
) -> Result<OrderFileChosen, Response> {
    let revision = revision(state, context, &batch).await?;
    let pick = OrderPick::Page { from, count: PAGE };
    let order = ordered(state, context, batch.clone(), revision, pick).await?;
    let t = &state.inner.i18n;
    let action = page_of(&context.basket);
    let link = |from: u64| format!("{action}?lote={batch}&de={from}");
    let records = order
        .sources
        .iter()
        .map(|(source, target)| shown(state, context, source, *target))
        .collect();
    let items = if context.terms(state).items_now {
        let catalog = Arc::clone(&state.inner.opac.catalog);
        let codes = blocking(move || catalog.codes_for_new_items())
            .await
            .map_err(|r| *r)?;
        let auto_barcode = crate::catalog_settings::auto_barcode(state)
            .await
            .map_err(|r| *r)?;
        let typed = ItemsTyped::default();
        Some(order_line_items::fields(
            t,
            &codes,
            &typed,
            (0, None),
            auto_barcode,
        ))
    } else {
        None
    };
    Ok(OrderFileChosen {
        id: batch.clone(),
        revision,
        review: format!("/equipe/acervo/importar/{batch}"),
        funds: fund_groups(t, &context.funds, ""),
        count: t.get_numbers("order-file-count", &[("count", order.read)]),
        ordered: (!order.ordered.is_empty()).then(|| {
            t.get_numbers(
                "order-file-ordered",
                &[(
                    "count",
                    u64::try_from(order.ordered.len()).unwrap_or(u64::MAX),
                )],
            )
        }),
        records,
        items,
        previous: (from > 0).then(|| link(from.saturating_sub(PAGE))),
        next: (from.saturating_add(PAGE) < order.read).then(|| link(from + PAGE)),
    })
}

/// What one record makes, said.
fn shown(
    state: &AppState,
    context: &Context,
    source: &OrderSource,
    target: OrderTarget,
) -> OrderFileRecord {
    let t = &state.inner.i18n;
    let Ok(record) = &source.read else {
        return OrderFileRecord {
            index: source.index,
            problem: Some(t.get("order-file-unreadable")),
            ..OrderFileRecord::default()
        };
    };
    let target_text = t.get(match target {
        OrderTarget::Stored(_) => "order-file-target-stored",
        OrderTarget::New => "order-file-target-new",
        OrderTarget::Skipped => "order-file-target-skipped",
    });
    let planned = planned(state, context, record);
    let (lines, problem) = match (target, planned) {
        (OrderTarget::Skipped, _) => (Vec::new(), Some(target_text.clone())),
        (_, Ok(lines)) => {
            let items_now = context.terms(state).items_now;
            let said = lines.iter().map(|line| said(t, context, line, items_now));
            (said.collect(), None)
        }
        (_, Err(problem)) => (Vec::new(), Some(problem)),
    };
    OrderFileRecord {
        index: source.index,
        title: record.record.work_title.clone(),
        target: target_text,
        lines,
        problem,
    }
}

/// The lines `record` plans, or the problem said.
fn planned(
    state: &AppState,
    context: &Context,
    record: &OrderRecord,
) -> Result<Vec<PlannedLine>, String> {
    let t = &state.inner.i18n;
    let order = read(&record.marc, &state.inner.config.marc_order)
        .map_err(|problem| file_problem_text(t, &problem))?;
    plan(&order, &context.funds, context.terms(state)).map_err(|problem| problem_text(t, &problem))
}

/// Why the fields of a record of a file are not an order.
pub(crate) fn file_problem_text(t: &I18n, problem: &FileOrderProblem) -> String {
    match problem {
        FileOrderProblem::Uneven { tag } => {
            t.get_texts("order-file-problem-uneven", &[("tag", &tag.to_string())])
        }
        FileOrderProblem::ItemQuantity { value } => {
            t.get_texts("order-file-problem-item-quantity", &[("value", value)])
        }
        FileOrderProblem::TooManyCopies { copies } => t.get_texts(
            "order-file-problem-too-many",
            &[("copies", &copies.to_string())],
        ),
    }
}

/// Why a value of a record of a file is not what it should be.
pub(crate) fn problem_text(t: &I18n, problem: &PlanProblem) -> String {
    match problem {
        PlanProblem::FundNotOffered(code) => {
            t.get_texts("order-file-problem-fund", &[("code", code)])
        }
        PlanProblem::Quantity(value) => {
            t.get_texts("order-file-problem-quantity", &[("value", value)])
        }
        PlanProblem::Price(value) => t.get_texts("order-file-problem-price", &[("value", value)]),
        PlanProblem::Discount(value) => {
            t.get_texts("order-file-problem-discount", &[("value", value)])
        }
        PlanProblem::CopyWithoutPlaces => t.get("order-file-problem-places"),
    }
}

/// One planned line: its fund, copies and price, and whether its Items take the fields
/// typed on the page.
fn said(t: &I18n, context: &Context, line: &PlannedLine, items_now: bool) -> String {
    let fund = match &line.fund {
        FileFund::Named(id) => context
            .funds
            .iter()
            .find(|fund| fund.id == *id)
            .map(|fund| format!("{} – {}", fund.code, fund.name))
            .unwrap_or_default(),
        FileFund::Page | FileFund::NotOffered(_) => t.get("order-file-page-fund"),
    };
    let copies = t.get_numbers(
        "order-line-suggestion-copies",
        &[("count", u64::from(line.terms.quantity))],
    );
    let price = if line.terms.uncertain {
        t.get("order-file-no-price")
    } else {
        amount_text(t, line.terms.list_price)
    };
    let said = t.get_texts(
        "order-file-line",
        &[("fund", &fund), ("copies", &copies), ("price", &price)],
    );
    if items_now && line.copies.is_empty() {
        format!("{said} · {}", t.get("order-file-typed-items"))
    } else {
        said
    }
}

/// The form as posted.
#[derive(Debug, Default)]
struct Posted {
    csrf: String,
    batch: String,
    revision: Option<u64>,
    fund: Option<FundId>,
    records: BTreeSet<u64>,
    /// The Items' fields for records whose file gives none.
    items: ItemsTyped,
}

impl Posted {
    /// The fields; `None` for too many.
    fn read(pairs: Vec<(String, String)>) -> Option<Self> {
        if pairs.len() > MAX_FIELDS {
            return None;
        }
        let mut posted = Self::default();
        for (name, value) in pairs {
            if posted.items.read(&name, &value) {
                continue;
            }
            match name.as_str() {
                "csrf" => posted.csrf = value,
                "lote" => posted.batch = value,
                "revisao" => posted.revision = value.trim().parse().ok(),
                "fund" => posted.fund = value.trim().parse().ok().map(FundId),
                "registro" => {
                    if let Ok(index) = value.trim().parse() {
                        posted.records.insert(index);
                    }
                }
                _ => {}
            }
        }
        Some(posted)
    }
}

/// `POST /equipe/aquisicao/cestas/{id}/linhas/arquivo` (item 15): makes the lines of the
/// records chosen, each record on its own, and says what was made and what was left.
pub(crate) async fn make(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let context = match context(&state, &headers, id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let Some(posted) = Posted::read(pairs) else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    if !tokens_match(&context.opened.session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(revision) = posted.revision else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let pick = OrderPick::Each(posted.records.clone());
    let order = match ordered(&state, &context, posted.batch.clone(), revision, pick).await {
        Ok(order) => order,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    // When the catalog settings cannot be read the file's format numbers the copies; the
    // writer still refuses a barcode another Item has.
    let auto_barcode = crate::catalog_settings::auto_barcode(&state)
        .await
        .unwrap_or(state.inner.config.auto_barcode);
    let chosen = Chosen {
        fund: posted.fund,
        typed: posted.items.copies(auto_barcode, today(&state)),
        auto_barcode,
    };
    let mut made = 0_u64;
    let mut left = Vec::new();
    let mut ordered = BTreeSet::new();
    for (source, target) in order.sources {
        let index = source.index;
        let title = source
            .read
            .as_ref()
            .map(|record| record.record.work_title.clone())
            .unwrap_or_default();
        match make_record(&state, &context, &chosen, source, target).await {
            Ok(count) => {
                made += count;
                ordered.insert(index);
            }
            Err(Left::Made(count, reason)) => {
                made += count;
                ordered.insert(index);
                left.push(
                    t.get_texts("order-file-left", &[("title", &title), ("reason", &reason)]),
                );
            }
            Err(Left::Said(reason)) => {
                left.push(
                    t.get_texts("order-file-left", &[("title", &title), ("reason", &reason)]),
                );
            }
            Err(Left::Ended(response)) => return response,
        }
    }
    if !ordered.is_empty() {
        let command = BatchCommand::Ordered(posted.batch.clone(), revision, ordered, order.read);
        match batches(&state, &context.opened, command).await {
            Some(Ok(_)) => {}
            None | Some(Err(_)) => return unavailable(),
        }
    }
    let made = OrderFileMade {
        summary: t.get_numbers("order-file-made", &[("count", made)]),
        left,
    };
    // The records made change what the batch's rule finds, so the batch is reviewed
    // again before it orders more.
    page(&state, &context, Some(made), None).await
}

/// Why a record was left without its lines, or without some of them.
enum Left {
    /// The reason, said.
    Said(String),
    /// The lines made before one was refused, and the reason, said.
    Made(u64, String),
    /// The answer that ends the request.
    Ended(Response),
}

/// What the page chose for every record.
struct Chosen {
    /// The fund of lines whose file names none.
    fund: Option<FundId>,
    /// The Items' fields of lines whose file gives no Items, or the field missing.
    typed: Result<Option<LineCopies>, &'static str>,
    /// How copies without a barcode are numbered.
    auto_barcode: AutoBarcode,
}

/// Makes the lines of one record; how many it made.
async fn make_record(
    state: &AppState,
    context: &Context,
    chosen: &Chosen,
    source: OrderSource,
    target: OrderTarget,
) -> Result<u64, Left> {
    let t = &state.inner.i18n;
    let record = source
        .read
        .map_err(|_| Left::Said(t.get("order-file-unreadable")))?;
    if target == OrderTarget::Skipped {
        return Err(Left::Said(t.get("order-file-target-skipped")));
    }
    let planned = planned(state, context, &record).map_err(Left::Said)?;
    let mut instance = match target {
        OrderTarget::Stored(instance) => Some(instance),
        OrderTarget::New | OrderTarget::Skipped => None,
    };
    let mut new_record = Some(record.record);
    let mut made = 0;
    for line in planned {
        let fund = match line.fund {
            FileFund::Named(fund) => fund,
            FileFund::Page | FileFund::NotOffered(_) => {
                (chosen.fund).ok_or_else(|| Left::Said(t.get("order-file-fund-missing")))?
            }
        };
        let order = line_order(state, context, chosen, fund, line).map_err(Left::Said)?;
        let command = match (instance, new_record.take()) {
            (Some(instance), _) => LineCommand::Add {
                send: None,
                basket: context.basket.id,
                instance,
                order,
                rounding: rounding(state),
                today: today(state),
                suggestion: None,
                subscription: None,
            },
            (None, Some(record)) => LineCommand::AddWithRecord {
                send: None,
                basket: context.basket.id,
                record,
                order,
                rounding: rounding(state),
                today: today(state),
                suggestion: None,
            },
            (None, None) => return Err(Left::Ended(unavailable())),
        };
        match send(&context.opened, &context.lines, command).await {
            Ok(Ok(LineOutput::Saved { id, .. })) => {
                made += 1;
                if instance.is_none() {
                    instance = stored_instance(context, id).await.map_err(Left::Ended)?;
                }
            }
            Ok(Ok(
                LineOutput::Removed(_)
                | LineOutput::Cancelled(_)
                | LineOutput::CancelReasonChanged
                | LineOutput::SheetModelChanged
                | LineOutput::Transferred(_)
                | LineOutput::Duplicated(_)
                | LineOutput::Switched(_),
            )) => {
                return Err(Left::Ended(unavailable()));
            }
            Ok(Err(refusal)) => {
                let reason = t.get(refusal.message_key());
                return Err(if made == 0 {
                    Left::Said(reason)
                } else {
                    Left::Made(made, reason)
                });
            }
            Err(response) => return Err(Left::Ended(*response)),
        }
    }
    Ok(made)
}

/// The record line `id` bought, which a record's next line orders too.
async fn stored_instance(
    context: &Context,
    id: elzevir_app::order_lines::LineId,
) -> Result<Option<InstanceId>, Response> {
    let reader = Arc::clone(&context.lines);
    let line = blocking(move || reader.line(id)).await.map_err(|r| *r)?;
    Ok(line.and_then(|line| line.instance))
}

/// The line `line` asks for, charged to `fund`: its copies take the file's Items, or else
/// the fields typed on the page, and the file's copies only count when the basket makes
/// its Items later; the reason, said, when the typed fields lack one.
fn line_order(
    state: &AppState,
    context: &Context,
    chosen: &Chosen,
    fund: FundId,
    line: PlannedLine,
) -> Result<LineOrder, String> {
    let library = state.technical().create_items().value;
    let items = if !context.terms(state).items_now {
        OrderItems::Checked {
            library,
            copies: None,
        }
    } else if line.copies.is_empty() {
        let copies = chosen
            .typed
            .clone()
            .map_err(|_| state.inner.i18n.get("receive-items-required"))?;
        OrderItems::Checked { library, copies }
    } else {
        OrderItems::File {
            library,
            copies: FileCopies {
                copies: line.copies,
                auto_barcode: chosen.auto_barcode,
                acquired_on: today(state),
            },
        }
    };
    Ok(LineOrder {
        branches: None,
        fund,
        currency: None,
        terms: line.terms,
        // Koha's `addorderiso2709.pl` asks no confirmation over the fund's limits.
        fund_check: elzevir_app::order_lines::FundCheck::Confirmed,
        items,
    })
}
