// SPDX-License-Identifier: GPL-3.0-or-later
//! The page that brings a basket's spreadsheet back
//! (docs/specs/acquisitions/order-sheets.md, items 10 to 17): the file, the preview of
//! what each row changes, and the writing of the rows chosen. Koha writes the file of a
//! basket and reads none back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Router;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::baskets::StoredBasket;
use elzevir_app::catalog::NewRecord;
use elzevir_app::order_line_items::{LineCopies, OrderItems, made_on_ordering};
use elzevir_app::order_lines::{
    FundCheck, LineChangeRefusal, LineCommand, LineId, LineOrder, LineOutput, OrderLines,
};
use elzevir_app::order_record::ShortRecord;
use elzevir_app::order_sheets::changes::{
    LineChange, NewLine, RowAction, RowProblem, RowRead, SheetRead, Terms, compare,
};
use elzevir_app::order_sheets::reading::{
    KnownHeadings, MAX_RETURNED_BYTES, ReturnedSheet, SheetProblem, read,
};
use elzevir_app::order_sheets::{SheetColumn, SheetLine, StoredSheetModel};
use elzevir_app::suggestion_cost::{CostChoices, FundChoice};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineDraft;
use elzevir_domain::catalog::{InstanceId, isbn13};
use elzevir_domain::language::Language;
use elzevir_domain::written_forms::DateForm;
use elzevir_web_templates::{
    BasketChoice, I18n, ReturnedChange, ReturnedMissing, ReturnedPreview, ReturnedResult,
    ReturnedRowView, StaffOrderSheetReturn,
};

use crate::baskets::{Opened, basket_page, blocking};
use crate::budgets::{amount_text, decimal_mark};
use crate::circulation::now;
use crate::duplicates::{Created, look_up};
use crate::order_line_items::{self, ItemsTyped};
use crate::order_line_pages::{include_tax, open_basket, rounding, send, warning_text};
use crate::order_sheets::{Facts, facts_of, models};
use crate::patron_sheet::bytes;
use crate::security::tokens_match;
use crate::serials::patterns::today;
use crate::suggestion_cost::fund_groups;
use crate::{AppState, render};

/// Most bytes of the file read, as the preview's form sends it again: JSON puts marks
/// around each cell.
const MAX_SHEET_FIELD: usize = 4 * MAX_RETURNED_BYTES;

/// Most bytes of a form.
const MAX_FORM: usize = MAX_SHEET_FIELD + 1024 * 1024;

/// Most bytes of another field; the longest is the list of the lines seen.
const MAX_FIELD: usize = 512 * 1024;

/// Most fields of a form: a box for each row and for each line, and the rest.
const MAX_FIELDS: usize = 12_000;

type Answer<T> = Result<T, Box<Response>>;

/// The page of this module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/equipe/aquisicao/cestas/{id}/planilha/trazer",
        get(show).post(sent).layer(DefaultBodyLimit::max(MAX_FORM)),
    )
}

/// Where the page of basket page `page` is.
pub(crate) fn return_of(page: &str) -> String {
    format!("{page}/planilha/trazer")
}

/// What the page needs besides the file.
struct Context {
    opened: Opened,
    lines: Arc<dyn OrderLines>,
    basket: StoredBasket,
    facts: Facts,
    funds: Vec<FundChoice>,
    models: Vec<StoredSheetModel>,
    stored: Vec<SheetLine>,
}

impl Context {
    fn items_now(&self, state: &AppState) -> bool {
        made_on_ordering(
            self.basket.basket.items_made,
            state.technical().create_items().value,
            self.basket.basket.standing,
        )
    }

    fn line(&self, id: LineId) -> Option<&SheetLine> {
        self.stored.iter().find(|line| line.line.id == id)
    }
}

async fn context(state: &AppState, headers: &HeaderMap, id: i64) -> Answer<Context> {
    let (opened, lines, basket) = open_basket(state, headers, id).await?;
    let facts = facts_of(state, &opened, &basket).await?;
    let (reader, staff) = (Arc::clone(&lines), opened.session.identity.id);
    let CostChoices { funds, .. } =
        blocking(move || reader.line_choices(staff, None, None)).await?;
    let (reader, which) = (Arc::clone(&lines), basket.id);
    let stored = blocking(move || reader.sheet_lines(&[which])).await?;
    let models = models(&lines).await?;
    Ok(Context {
        opened,
        lines,
        basket,
        facts,
        funds: funds.into_iter().filter(|fund| fund.active).collect(),
        models,
        stored,
    })
}

/// `GET /equipe/aquisicao/cestas/{id}/planilha/trazer` (item 10): the form that takes the
/// file.
async fn show(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    match context(&state, &headers, id).await {
        Ok(context) => page(&state, &context, Shown::default()),
        Err(response) => *response,
    }
}

/// What the page shows besides the form that takes the file.
#[derive(Default)]
struct Shown {
    /// The model chosen.
    model: String,
    refused: Option<String>,
    preview: Option<ReturnedPreview>,
    result: Option<ReturnedResult>,
}

fn page(state: &AppState, context: &Context, shown: Shown) -> Response {
    let t = &state.inner.i18n;
    let back = basket_page(context.basket.id);
    render(&StaffOrderSheetReturn {
        t,
        csrf: &context.opened.session.csrf,
        basket: context.basket.basket.name.clone(),
        action: return_of(&back),
        basket_page: back,
        models: context
            .models
            .iter()
            .map(|stored| {
                let value = stored.id.0.to_string();
                BasketChoice {
                    selected: value == shown.model,
                    label: stored.model.name.clone(),
                    value,
                }
            })
            .collect(),
        refused: shown.refused,
        preview: shown.preview,
        result: shown.result,
    })
}

/// The form as sent: the file, or the preview's boxes.
#[derive(Default)]
struct Sent {
    csrf: String,
    model: String,
    file: Vec<u8>,
    /// The sheet read, when the preview is confirmed.
    sheet: Option<String>,
    /// The version of each line when the preview was made.
    seen: BTreeMap<i64, i64>,
    /// The rows to write, by their number in the file.
    rows: BTreeSet<u64>,
    /// The lines to take out.
    remove: BTreeSet<i64>,
    fund: Option<FundId>,
    past_limits: bool,
    items: ItemsTyped,
}

impl Sent {
    async fn read(form: &mut Multipart) -> Option<Self> {
        let mut sent = Self::default();
        let mut fields = 0;
        while let Some(field) = form.next_field().await.ok()? {
            fields += 1;
            if fields > MAX_FIELDS {
                return None;
            }
            let name = field.name()?.to_owned();
            if name == "file" {
                // One byte past the limit lets the reader refuse a file too big.
                sent.file = bytes(field, MAX_RETURNED_BYTES + 1).await?;
                continue;
            }
            let limit = if name == "sheet" {
                MAX_SHEET_FIELD
            } else {
                MAX_FIELD
            };
            let value = String::from_utf8(bytes(field, limit).await?).ok()?;
            if sent.items.read(&name, &value) {
                continue;
            }
            match name.as_str() {
                "csrf" => sent.csrf = value,
                "model" => sent.model = value,
                "sheet" => sent.sheet = Some(value),
                "seen" => sent.seen = serde_json::from_str(&value).ok()?,
                "row" => {
                    sent.rows.insert(value.parse().ok()?);
                }
                "remove" => {
                    sent.remove.insert(value.parse().ok()?);
                }
                "fund" => sent.fund = value.parse().ok().map(FundId),
                "past_limits" => sent.past_limits = true,
                _ => {}
            }
        }
        Some(sent)
    }
}

/// `POST /equipe/aquisicao/cestas/{id}/planilha/trazer`: the preview of a file (item 16),
/// or the writing of the rows chosen in one (item 17).
async fn sent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let context = match context(&state, &headers, id).await {
        Ok(context) => context,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(sent) = Sent::read(&mut form).await else {
        // Past a limit: nothing of the form can be trusted, so the page starts again.
        let refused = state.inner.i18n.get(SheetProblem::TooLarge.message_key());
        return page(
            &state,
            &context,
            Shown {
                refused: Some(refused),
                ..Shown::default()
            },
        );
    };
    if !tokens_match(&context.opened.session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let answer = match &sent.sheet {
        None => preview(&state, &context, &sent).await,
        Some(sheet) => match serde_json::from_str::<ReturnedSheet>(sheet) {
            Ok(sheet) if sheet.fits() => write(&state, &context, &sent, &sheet).await,
            _ => return StatusCode::BAD_REQUEST.into_response(),
        },
    };
    match answer {
        Ok(shown) => page(&state, &context, shown),
        Err(response) => *response,
    }
}

/// The interface's words in every language, which a file may be written in.
fn languages() -> Vec<I18n> {
    [Language::English, Language::Portuguese]
        .into_iter()
        .filter_map(|language| I18n::of(language).ok())
        .collect()
}

/// The headings a file may have (item 11): those of `model` when one is chosen, else the
/// interface's, and those of each model.
fn headings(context: &Context, model: &str) -> Vec<KnownHeadings> {
    let mut standard = KnownHeadings::default();
    for t in languages() {
        for column in SheetColumn::ALL {
            standard.name(&t.get(column.message_key()), *column);
        }
    }
    let of = |stored: &StoredSheetModel| {
        let mut known = standard.clone();
        for chosen in &stored.model.columns {
            if let Some(heading) = &chosen.heading {
                known.name(heading, chosen.column);
            }
        }
        known
    };
    let chosen = context
        .models
        .iter()
        .find(|stored| stored.id.0.to_string() == model);
    match chosen {
        Some(stored) => vec![of(stored)],
        None => std::iter::once(standard.clone())
            .chain(context.models.iter().map(of))
            .collect(),
    }
}

/// Compares `sheet` with the basket.
fn compared(state: &AppState, context: &Context, sheet: &ReturnedSheet) -> SheetRead {
    let t = &state.inner.i18n;
    let said = |key: &str| -> Vec<String> {
        languages()
            .iter()
            .map(|t| t.get(key).to_lowercase())
            .collect()
    };
    let (yes, no) = (said("order-sheet-yes"), said("order-sheet-no"));
    let date = match (t.forms().date, t.language()) {
        (DateForm::Language, Language::English) => DateForm::YearMonthDay,
        (DateForm::Language, Language::Portuguese) => DateForm::DayMonthYear,
        (form, _) => form,
    };
    let terms = Terms {
        mark: decimal_mark(t),
        date,
        yes_no: (&yes, &no),
        funds: &context.funds,
        vendor: &context.facts.vendor.vendor.purchasing,
    };
    compare(sheet, &context.stored, &terms, |line, column| {
        context.facts.cell(t, column, line)
    })
}

/// The preview of the file sent (item 16).
async fn preview(state: &AppState, context: &Context, sent: &Sent) -> Answer<Shown> {
    let t = &state.inner.i18n;
    let refused = |text: String| Shown {
        model: sent.model.clone(),
        refused: Some(text),
        ..Shown::default()
    };
    if sent.file.is_empty() {
        return Ok(refused(t.get("order-sheet-back-no-file")));
    }
    let known = headings(context, &sent.model);
    let file = sent.file.clone();
    let read = tokio::task::spawn_blocking(move || read(&file, &known)).await;
    let sheet = match read {
        Ok(Ok(sheet)) => sheet,
        Ok(Err(problem)) => return Ok(refused(problem_text(t, problem))),
        Err(_) => return Err(Box::new(crate::baskets::unavailable())),
    };
    let found = compared(state, context, &sheet);
    let mut rows = Vec::new();
    let mut same = 0_u64;
    let (mut brought, mut unfunded) = (false, false);
    let mut repeated = Repeated::of(context);
    for row in found.rows {
        if row.action == RowAction::Same && row.not_written.is_empty() {
            same += 1;
            continue;
        }
        let shown = match &row.action {
            RowAction::Same => same_row(t, context, &sheet, &row),
            RowAction::Change(change) => changed_row(t, context, &row, change),
            RowAction::Left(problem) => left_row(row.number, row_problem_text(t, problem)),
            RowAction::New(line) => {
                let shown = new_row(state, context, &mut repeated, row.number, line).await?;
                brought |= shown.offered;
                unfunded |= shown.offered && line.fund.is_none();
                shown
            }
        };
        rows.push(shown);
    }
    let missing = found
        .missing
        .iter()
        .filter_map(|id| context.line(*id))
        .map(|line| ReturnedMissing {
            line: line.line.id.0,
            title: line.line.title.clone(),
        })
        .collect();
    let grows = rows.iter().any(|row| row.more_copies);
    let items = if context.items_now(state) && (brought || grows) {
        Some(item_fields(state).await?)
    } else {
        None
    };
    Ok(Shown {
        model: sent.model.clone(),
        preview: Some(ReturnedPreview {
            sheet: serde_json::to_string(&sheet)
                .map_err(|_| Box::new(crate::baskets::unavailable()))?,
            seen: serde_json::to_string(&seen(context))
                .map_err(|_| Box::new(crate::baskets::unavailable()))?,
            same: (same > 0).then(|| t.get_numbers("order-sheet-back-same", &[("count", same)])),
            unread: (!sheet.unread.is_empty()).then(|| sheet.unread.join("; ")),
            unnumbered: !sheet.has(SheetColumn::Line),
            funds: if unfunded {
                fund_groups(t, &context.funds, "")
            } else {
                Vec::new()
            },
            rows,
            missing,
            items,
        }),
        ..Shown::default()
    })
}

/// The version of each line of the basket now.
fn seen(context: &Context) -> BTreeMap<i64, i64> {
    context
        .stored
        .iter()
        .map(|line| (line.line.id.0, line.line.row_version))
        .collect()
}

async fn item_fields(state: &AppState) -> Answer<elzevir_web_templates::OrderLineItems> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let codes = blocking(move || catalog.codes_for_new_items()).await?;
    let auto_barcode = crate::catalog_settings::auto_barcode(state).await?;
    Ok(order_line_items::fields(
        &state.inner.i18n,
        &codes,
        &ItemsTyped::default(),
        (0, None),
        auto_barcode,
    ))
}

fn column_text(t: &I18n, column: SheetColumn) -> String {
    t.get(column.message_key())
}

fn problem_text(t: &I18n, problem: SheetProblem) -> String {
    match problem {
        SheetProblem::RepeatedColumn(column) => {
            t.get_with(problem.message_key(), "column", &column_text(t, column))
        }
        _ => t.get(problem.message_key()),
    }
}

fn row_problem_text(t: &I18n, problem: &RowProblem) -> String {
    let (column, text) = problem.about();
    let column = column
        .map(|column| column_text(t, column))
        .unwrap_or_default();
    t.get_texts(
        problem.message_key(),
        &[("column", &column), ("value", text)],
    )
}

/// A row that writes nothing, and why.
fn left_row(number: u64, problem: String) -> ReturnedRowView {
    ReturnedRowView {
        number,
        problem: Some(problem),
        ..ReturnedRowView::default()
    }
}

/// The columns whose other value is not written, said.
fn not_written(t: &I18n, row: &RowRead) -> Option<String> {
    (!row.not_written.is_empty()).then(|| {
        let names: Vec<_> = row
            .not_written
            .iter()
            .map(|column| column_text(t, *column))
            .collect();
        t.get_with("order-sheet-back-not-written", "columns", &names.join(", "))
    })
}

/// A row that changes nothing but says something else in a column nothing is read from.
fn same_row(t: &I18n, context: &Context, sheet: &ReturnedSheet, row: &RowRead) -> ReturnedRowView {
    let title = sheet
        .rows
        .iter()
        .find(|read| read.number == row.number)
        .and_then(|read| {
            sheet
                .cells(read)
                .find(|(column, _)| *column == SheetColumn::Line)
        })
        .and_then(|(_, id)| {
            context
                .stored
                .iter()
                .find(|l| l.line.id.0.to_string() == id)
        })
        .map(|line| line.line.title.clone())
        .unwrap_or_default();
    ReturnedRowView {
        number: row.number,
        title,
        what: t.get("order-sheet-back-unchanged"),
        note: not_written(t, row),
        ..ReturnedRowView::default()
    }
}

/// A row that changes a line: each value before and after.
fn changed_row(t: &I18n, context: &Context, row: &RowRead, change: &LineChange) -> ReturnedRowView {
    let Some(before) = context.line(change.line) else {
        return left_row(row.number, row_problem_text(t, &RowProblem::OtherLine));
    };
    let terms = match change.terms.clone().checked(context.basket.basket.standing) {
        Ok(terms) => terms,
        Err(refusal) => {
            return ReturnedRowView {
                title: before.line.title.clone(),
                ..left_row(row.number, t.get(refusal.message_key()))
            };
        }
    };
    let mut after = before.clone();
    after.line.terms = terms;
    after.line.currency = change.currency;
    if let Some(fund) = context.funds.iter().find(|fund| fund.id == change.fund) {
        after.line.fund_code.clone_from(&fund.code);
    }
    let shown = |line: &SheetLine, column| match context.facts.cell(t, column, line) {
        elzevir_app::reports::file::FileCell::Empty => t.get("order-sheet-back-empty"),
        elzevir_app::reports::file::FileCell::Text(text) => text,
        elzevir_app::reports::file::FileCell::Number { shown, .. } => shown,
    };
    ReturnedRowView {
        number: row.number,
        title: before.line.title.clone(),
        what: t.get("order-sheet-back-changes"),
        changes: change
            .changed
            .iter()
            .map(|column| ReturnedChange {
                column: column_text(t, *column),
                before: shown(before, *column),
                after: shown(&after, *column),
            })
            .collect(),
        note: not_written(t, row),
        offered: true,
        ticked: true,
        more_copies: change.terms.quantity > before.line.items,
        ..ReturnedRowView::default()
    }
}

/// The records this basket and the rows above already order.
struct Repeated {
    records: BTreeSet<InstanceId>,
    described: BTreeSet<(String, String, String)>,
}

impl Repeated {
    fn of(context: &Context) -> Self {
        Self {
            records: context
                .stored
                .iter()
                .filter_map(|line| line.line.instance)
                .collect(),
            described: BTreeSet::new(),
        }
    }

    /// Whether what `record` or `short` describes is ordered already; from now on it is.
    fn seen(&mut self, record: Option<InstanceId>, short: &ShortRecord) -> bool {
        match record {
            Some(id) => !self.records.insert(id),
            None => !self.described.insert((
                short.title.to_lowercase(),
                short.author.to_lowercase(),
                short.isbn.clone(),
            )),
        }
    }
}

/// What a new line orders.
enum Bought {
    /// A record the catalog has, with its title.
    Stored(InstanceId, String),
    /// A new record; `true` when the catalog has one with its title and author.
    New(Box<NewRecord>, bool),
}

/// What the new line of a row orders (item 15); the reason, said, when that is not known.
async fn bought(
    state: &AppState,
    context: &Context,
    short: &ShortRecord,
) -> Answer<Result<Bought, String>> {
    let t = &state.inner.i18n;
    if let Some(key) = isbn13(&short.isbn) {
        let reader = Arc::clone(&context.lines);
        let mut same = blocking(move || reader.records_of_isbn(&key)).await?;
        if same.len() > 1 {
            let said = t.get_with("order-sheet-back-many-records", "isbn", &short.isbn);
            return Ok(Err(said));
        }
        if let Some((id, title)) = same.pop() {
            return Ok(Ok(Bought::Stored(id, title)));
        }
    }
    if short.title.is_empty() {
        let said = t.get_with("order-sheet-back-unknown-isbn", "isbn", &short.isbn);
        return Ok(Err(said));
    }
    Ok(match short.record() {
        Ok(record) => {
            let alike = look_up(state, Created::Family(Box::new(record.clone()))).await;
            Ok(Bought::New(Box::new(record), !alike.is_empty()))
        }
        Err(errors) => Err(t.get(
            errors
                .first()
                .map_or("order-line-error-record-refused", |error| error.message_key),
        )),
    })
}

/// A row that brings a line: the record it orders and its terms.
async fn new_row(
    state: &AppState,
    context: &Context,
    repeated: &mut Repeated,
    number: u64,
    line: &NewLine,
) -> Answer<ReturnedRowView> {
    let t = &state.inner.i18n;
    let named = |view: ReturnedRowView| ReturnedRowView {
        title: line.record.title.clone(),
        ..view
    };
    if let Err(refusal) = line.terms.clone().checked(context.basket.basket.standing) {
        return Ok(named(left_row(number, t.get(refusal.message_key()))));
    }
    let (id, title, what, alike) = match bought(state, context, &line.record).await? {
        Err(problem) => return Ok(named(left_row(number, problem))),
        Ok(Bought::Stored(id, title)) => (Some(id), title, "order-file-target-stored", false),
        Ok(Bought::New(_, alike)) => (
            None,
            line.record.title.clone(),
            "order-file-target-new",
            alike,
        ),
    };
    let warning = if repeated.seen(id, &line.record) {
        Some(t.get("order-sheet-back-already-ordered"))
    } else if alike {
        Some(t.get("order-sheet-back-alike"))
    } else {
        None
    };
    Ok(ReturnedRowView {
        number,
        title,
        what: t.get(what),
        terms: Some(terms_text(t, context, line)),
        offered: true,
        ticked: warning.is_none(),
        warning,
        ..ReturnedRowView::default()
    })
}

/// The fund, copies and price of a new line.
fn terms_text(t: &I18n, context: &Context, line: &NewLine) -> String {
    let fund = line
        .fund
        .and_then(|id| context.funds.iter().find(|fund| fund.id == id))
        .map_or_else(
            || t.get("order-file-page-fund"),
            |fund| format!("{} – {}", fund.code, fund.name),
        );
    let copies = t.get_numbers(
        "order-line-suggestion-copies",
        &[("count", u64::from(line.terms.quantity))],
    );
    let price = if line.terms.list_price.millionths() == 0 && line.terms.uncertain {
        t.get("order-file-no-price")
    } else {
        let price = amount_text(t, line.terms.list_price);
        line.currency.map_or_else(
            || price.clone(),
            |code| format!("{price} {}", code.as_str()),
        )
    };
    t.get_texts(
        "order-file-line",
        &[("fund", &fund), ("copies", &copies), ("price", &price)],
    )
}

/// What the preview's form says about every line written.
struct Choices<'a> {
    sent: &'a Sent,
    fund_check: FundCheck,
    copies: Result<Option<LineCopies>, &'static str>,
}

/// Writes the rows and removals ticked, each on its own (item 17).
async fn write(
    state: &AppState,
    context: &Context,
    sent: &Sent,
    sheet: &ReturnedSheet,
) -> Answer<Shown> {
    let t = &state.inner.i18n;
    let choices = Choices {
        sent,
        fund_check: if sent.past_limits {
            FundCheck::Confirmed
        } else {
            FundCheck::Warn {
                include_tax: include_tax(state),
            }
        },
        // When the catalog settings cannot be read the file's format numbers the copies;
        // the writer still refuses a barcode another Item has.
        copies: sent.items.copies(
            crate::catalog_settings::auto_barcode(state)
                .await
                .unwrap_or(state.inner.config.auto_barcode),
            today(state),
        ),
    };
    let grown = context
        .stored
        .iter()
        .any(|line| !sent.seen.contains_key(&line.line.id.0));
    let (mut changed, mut added, mut removed) = (0_u64, 0_u64, 0_u64);
    let mut left = Vec::new();
    let found = compared(state, context, sheet);
    for row in &found.rows {
        if !sent.rows.contains(&row.number) {
            continue;
        }
        let (title, done) = match &row.action {
            RowAction::Same => continue,
            RowAction::Left(problem) => (String::new(), Err(row_problem_text(t, problem))),
            RowAction::Change(change) => (
                context
                    .line(change.line)
                    .map(|line| line.line.title.clone())
                    .unwrap_or_default(),
                edit(state, context, &choices, change).await?,
            ),
            RowAction::New(line) => (
                line.record.title.clone(),
                if grown {
                    Err(t.get("order-sheet-back-basket-changed"))
                } else {
                    add(state, context, &choices, line).await?
                },
            ),
        };
        match (done, &row.action) {
            (Ok(()), RowAction::New(_)) => added += 1,
            (Ok(()), _) => changed += 1,
            (Err(reason), _) => left.push(t.get_texts(
                "order-sheet-back-left",
                &[
                    ("row", &row.number.to_string()),
                    ("title", &title),
                    ("reason", &reason),
                ],
            )),
        }
    }
    for id in found
        .missing
        .iter()
        .filter(|id| sent.remove.contains(&id.0))
    {
        let Some(line) = context.line(*id) else {
            continue;
        };
        let command = LineCommand::Remove {
            id: *id,
            row_version: sent.seen.get(&id.0).copied().unwrap_or_default(),
            at: now(state),
        };
        match run(state, context, command).await? {
            Ok(()) => removed += 1,
            Err(reason) => left.push(t.get_texts(
                "order-file-left",
                &[("title", &line.line.title), ("reason", &reason)],
            )),
        }
    }
    Ok(Shown {
        result: Some(ReturnedResult {
            summary: t.get_numbers(
                "order-sheet-back-done",
                &[("changed", changed), ("added", added), ("removed", removed)],
            ),
            left,
        }),
        ..Shown::default()
    })
}

/// Runs `command`; the refusal, said.
async fn run(
    state: &AppState,
    context: &Context,
    command: LineCommand,
) -> Answer<Result<(), String>> {
    let t = &state.inner.i18n;
    match send(&context.opened, &context.lines, command).await? {
        Ok(LineOutput::Saved { .. } | LineOutput::Removed(_)) => Ok(Ok(())),
        Ok(_) => Err(Box::new(crate::baskets::unavailable())),
        Err(LineChangeRefusal::FundWarned(warned)) => Ok(Err(warned
            .each()
            .map(|warning| warning_text(t, warning))
            .collect::<Vec<_>>()
            .join(" "))),
        Err(refusal) => Ok(Err(t.get(refusal.message_key()))),
    }
}

/// The order of a line with `more` copies to make when its basket makes them now.
fn order(
    state: &AppState,
    context: &Context,
    choices: &Choices<'_>,
    fund: FundId,
    currency: Option<elzevir_domain::acquisitions::currency::CurrencyCode>,
    (terms, more): (&LineDraft, bool),
) -> Result<LineOrder, String> {
    let copies = if more && context.items_now(state) {
        choices
            .copies
            .clone()
            .map_err(|_| state.inner.i18n.get("receive-items-required"))?
    } else {
        None
    };
    Ok(LineOrder {
        branches: None,
        fund,
        currency,
        terms: terms.clone(),
        fund_check: choices.fund_check,
        items: OrderItems::Checked {
            library: state.technical().create_items().value,
            copies,
        },
    })
}

async fn edit(
    state: &AppState,
    context: &Context,
    choices: &Choices<'_>,
    change: &LineChange,
) -> Answer<Result<(), String>> {
    let more = context
        .line(change.line)
        .is_some_and(|line| change.terms.quantity > line.line.items);
    let terms = (&change.terms, more);
    let order = match order(state, context, choices, change.fund, change.currency, terms) {
        Ok(order) => order,
        Err(reason) => return Ok(Err(reason)),
    };
    let command = LineCommand::Edit {
        id: change.line,
        // The version of the preview: a line changed since then is refused as stale.
        row_version: choices
            .sent
            .seen
            .get(&change.line.0)
            .copied()
            .unwrap_or_default(),
        order,
        rounding: rounding(state),
    };
    run(state, context, command).await
}

async fn add(
    state: &AppState,
    context: &Context,
    choices: &Choices<'_>,
    line: &NewLine,
) -> Answer<Result<(), String>> {
    let t = &state.inner.i18n;
    let Some(fund) = line.fund.or(choices.sent.fund) else {
        return Ok(Err(t.get("order-file-fund-missing")));
    };
    let order = match order(
        state,
        context,
        choices,
        fund,
        line.currency,
        (&line.terms, true),
    ) {
        Ok(order) => order,
        Err(reason) => return Ok(Err(reason)),
    };
    let command = match bought(state, context, &line.record).await? {
        Err(reason) => return Ok(Err(reason)),
        Ok(Bought::Stored(instance, _)) => LineCommand::Add {
            send: None,
            basket: context.basket.id,
            instance,
            order,
            rounding: rounding(state),
            today: today(state),
            suggestion: None,
            subscription: None,
        },
        Ok(Bought::New(record, _)) => LineCommand::AddWithRecord {
            send: None,
            basket: context.basket.id,
            record,
            order,
            rounding: rounding(state),
            today: today(state),
            suggestion: None,
        },
    };
    run(state, context, command).await
}
