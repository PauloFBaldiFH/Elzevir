// SPDX-License-Identifier: GPL-3.0-or-later
//! An invoice's adjustments on its page and the library's reasons for them
//! (docs/specs/acquisitions/receiving.md, items 6 and 7): each adjustment's form, the form
//! of a new one, and the page `/equipe/aquisicao/motivos-de-ajuste`. Staff with
//! `invoices` change them; any acquisitions permission sees them.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::accounts::SendId;
use elzevir_app::invoice_adjustments::{
    AdjustmentChange, AdjustmentId, AdjustmentReasonChange, AdjustmentReasonId, InvoiceAdjustment,
    StoredAdjustment,
};
use elzevir_app::invoices::{
    InvoiceChangeRefusal, InvoiceCommand, InvoiceId, InvoiceOutput, StoredInvoice,
};
use elzevir_app::staff::Permission;
use elzevir_app::suggestion_cost::FundChoice;
use elzevir_domain::acquisitions::adjustment::{Adjustment, AdjustmentRefusal};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::totals::Balance;
use elzevir_web_templates::{
    AdjustmentView, AdjustmentsView, BasketChoice, I18n, Notice, StaffAdjustmentReasons,
};
use serde::Deserialize;

use crate::baskets::blocking;
use crate::budgets::{amount_field, balance_text, decimal_mark};
use crate::circulation::{ok, refused};
use crate::invoices::{Opened, Page, invoice_page, open, open_to_post, page, read, send};
use crate::security::sending;
use crate::suggestion_cost::fund_groups;
use crate::{AppState, render};

/// The reasons page's address.
pub(crate) const REASONS: &str = "/equipe/aquisicao/motivos-de-ajuste";

/// An adjustment's form as posted.
#[derive(Debug, Default, Clone, Deserialize)]
pub(crate) struct Posted {
    csrf: String,
    #[serde(default)]
    row_version: Option<i64>,
    /// The name of this sending of a new adjustment's form (orders.md, item 29).
    #[serde(default)]
    send: String,
    #[serde(default)]
    valor: String,
    #[serde(default)]
    motivo: String,
    #[serde(default)]
    nota: String,
    #[serde(default)]
    fundo: String,
    #[serde(default)]
    empenhar: Option<String>,
    /// Sent by the delete button.
    #[serde(default)]
    apagar: Option<String>,
}

/// An adjustment's form as typed, with the adjustment it belongs to (none for a new one)
/// and the field a refusal names.
#[derive(Debug, Clone)]
pub(crate) struct Typed {
    id: Option<AdjustmentId>,
    posted: Posted,
    refused_field: &'static str,
}

impl Posted {
    /// The fields of a stored adjustment.
    fn of(t: &I18n, stored: &InvoiceAdjustment) -> Self {
        let adjustment = &stored.adjustment;
        Self {
            valor: signed_field(t, adjustment.amount),
            motivo: adjustment.reason.clone().unwrap_or_default(),
            nota: adjustment.note.clone(),
            fundo: stored
                .fund
                .map(|fund| fund.0.to_string())
                .unwrap_or_default(),
            empenhar: adjustment.encumber_while_open.then(String::new),
            ..Self::default()
        }
    }

    /// The adjustment typed; the field that cannot be read.
    fn adjustment(&self, t: &I18n) -> Result<InvoiceAdjustment, &'static str> {
        let amount = signed(t, &self.valor).ok_or("amount")?;
        let fund = match self.fundo.trim() {
            "" => None,
            id => Some(FundId(id.parse().map_err(|_| "fund")?)),
        };
        Ok(InvoiceAdjustment {
            adjustment: Adjustment {
                amount,
                reason: Some(self.motivo.clone()).filter(|reason| !reason.trim().is_empty()),
                note: self.nota.clone(),
                encumber_while_open: self.empenhar.is_some(),
            },
            fund,
        })
    }
}

/// A signed amount typed with the language's decimal mark: empty is zero, a leading minus
/// a credit.
fn signed(t: &I18n, text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0);
    }
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest.trim()),
        None => (false, text),
    };
    let millionths = Amount::parse(digits, decimal_mark(t)).ok()?.millionths();
    Some(if negative { -millionths } else { millionths })
}

/// A signed amount as a form field shows it, every decimal place kept.
fn signed_field(t: &I18n, millionths: i64) -> String {
    // An adjustment's amount is within an amount's bounds either way (item 6).
    let field = i64::try_from(millionths.unsigned_abs())
        .ok()
        .and_then(|value| Amount::from_millionths(value).ok())
        .map(|amount| amount_field(t, amount))
        .unwrap_or_default();
    if millionths < 0 {
        format!("-{field}")
    } else {
        field
    }
}

/// The field a refusal of the adjustment names.
const fn refused_field(refusal: AdjustmentRefusal) -> &'static str {
    match refusal {
        AdjustmentRefusal::Empty | AdjustmentRefusal::AmountTooLarge => "amount",
        AdjustmentRefusal::ReasonTooLong => "reason",
        AdjustmentRefusal::NoteTooLong => "note",
    }
}

/// The reasons offered: "none" first, the library's list by name, and `chosen` when the
/// list no longer has it, since an adjustment keeps the name it was given (item 7).
fn reason_choices(t: &I18n, reasons: &[String], chosen: &str) -> Vec<BasketChoice> {
    let mut choices = vec![BasketChoice {
        value: String::new(),
        label: t.get("adjustment-no-reason"),
        selected: chosen.is_empty(),
    }];
    if !chosen.is_empty() && !reasons.iter().any(|reason| reason == chosen) {
        choices.push(BasketChoice {
            value: chosen.to_owned(),
            label: chosen.to_owned(),
            selected: true,
        });
    }
    choices.extend(reasons.iter().map(|reason| BasketChoice {
        value: reason.clone(),
        label: reason.clone(),
        selected: reason == chosen,
    }));
    choices
}

/// What every adjustment form offers.
struct Offered {
    reasons: Vec<String>,
    /// The funds offered with nothing kept.
    funds: Vec<FundChoice>,
}

/// One adjustment's view: its form for staff with `invoices`, its facts otherwise.
fn row_view(
    t: &I18n,
    action: Option<String>,
    row_version: Option<i64>,
    posted: &Posted,
    funds: &[FundChoice],
    reasons: &[String],
    refused_field: &str,
) -> AdjustmentView {
    let fund = funds
        .iter()
        .find(|choice| choice.id.0.to_string() == posted.fundo.trim())
        .map(|choice| format!("{} – {}", choice.code, choice.name))
        .unwrap_or_default();
    AdjustmentView {
        action,
        row_version,
        send: match row_version {
            Some(_) => String::new(),
            None => sending(&posted.send),
        },
        amount: posted.valor.clone(),
        amount_text: balance_text(
            t,
            Balance::from_millionths(i128::from(signed(t, &posted.valor).unwrap_or(0))),
        ),
        reasons: reason_choices(t, reasons, posted.motivo.trim()),
        reason: posted.motivo.clone(),
        note: posted.nota.clone(),
        funds: fund_groups(t, funds, &posted.fundo),
        no_fund: posted.fundo.trim().is_empty(),
        fund,
        encumber: posted.empenhar.is_some(),
        refused_field: refused_field.to_owned(),
    }
}

/// The adjustments of `stored` for its page; `typed` is a form shown again after a
/// refusal.
pub(crate) async fn view(
    state: &AppState,
    opened: &Opened,
    stored: &StoredInvoice,
    typed: Option<&Typed>,
) -> Result<AdjustmentsView, Box<Response>> {
    let t = &state.inner.i18n;
    let invoices = Arc::clone(&opened.invoices);
    let invoice = stored.id;
    let staff = opened.session.identity.id;
    let (adjustments, offered) = blocking(move || {
        let adjustments = invoices.adjustments(invoice)?;
        let reasons = invoices
            .adjustment_reasons()?
            .into_iter()
            .map(|reason| reason.name)
            .collect();
        let funds = invoices.fund_choices(staff, None)?;
        Ok::<_, elzevir_app::invoices::InvoicesError>((adjustments, Offered { reasons, funds }))
    })
    .await?;
    let changes = opened.session.identity.can(Permission::Invoices);
    let mut rows = Vec::with_capacity(adjustments.len());
    let mut total: i128 = 0;
    // What no fund counts: the shipping cost and the adjustments that name none (receiving.md,
    // item 8).
    let shipping = stored.invoice.shipping.map_or(0, Amount::millionths);
    let mut outside = match stored.shipping_fund {
        Some(_) => 0,
        None => i128::from(shipping),
    };
    for adjustment in &adjustments {
        let amount = i128::from(adjustment.adjustment.adjustment.amount);
        total += amount;
        if adjustment.adjustment.fund.is_none() {
            outside += amount;
        }
        rows.push(stored_row(state, opened, adjustment, &offered, typed, changes).await?);
    }
    let new = changes.then(|| {
        let (posted, refused) = match typed {
            Some(typed) if typed.id.is_none() => (typed.posted.clone(), typed.refused_field),
            _ => (Posted::default(), ""),
        };
        row_view(
            t,
            Some(format!("{}/ajustes", invoice_page(stored.id))),
            None,
            &posted,
            &offered.funds,
            &offered.reasons,
            refused,
        )
    });
    Ok(AdjustmentsView {
        rows,
        new,
        total: balance_text(t, Balance::from_millionths(total)),
        outside: (outside != 0).then(|| {
            let amount = balance_text(t, Balance::from_millionths(outside));
            t.get_with("invoice-outside-funds", "amount", &amount)
        }),
    })
}

/// A stored adjustment's view, its own fund offered beside the others (item 6).
async fn stored_row(
    state: &AppState,
    opened: &Opened,
    adjustment: &StoredAdjustment,
    offered: &Offered,
    typed: Option<&Typed>,
    changes: bool,
) -> Result<AdjustmentView, Box<Response>> {
    let t = &state.inner.i18n;
    let kept = adjustment.adjustment.fund;
    let funds = match kept {
        Some(fund) if !offered.funds.iter().any(|choice| choice.id == fund) => {
            let invoices = Arc::clone(&opened.invoices);
            let staff = opened.session.identity.id;
            blocking(move || invoices.fund_choices(staff, Some(fund))).await?
        }
        _ => offered.funds.clone(),
    };
    let (posted, refused) = match typed {
        Some(typed) if typed.id == Some(adjustment.id) => {
            (typed.posted.clone(), typed.refused_field)
        }
        _ => (Posted::of(t, &adjustment.adjustment), ""),
    };
    Ok(row_view(
        t,
        changes.then(|| {
            format!(
                "{}/ajustes/{}",
                invoice_page(adjustment.invoice),
                adjustment.id.0
            )
        }),
        Some(adjustment.row_version),
        &posted,
        &funds,
        &offered.reasons,
        refused,
    ))
}

/// Sends `change` and answers with the invoice's page.
async fn changed(
    state: &AppState,
    opened: &Opened,
    invoice: InvoiceId,
    typed: Typed,
    change: Result<AdjustmentChange, &'static str>,
) -> Response {
    let stored = match read(&opened.invoices, invoice).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let change = match change {
        Ok(change) => change,
        Err(field) => {
            let key = if field == "fund" {
                "invoice-error-unknown-fund"
            } else {
                "adjustment-error-amount"
            };
            return again(state, opened, stored, typed, field, key).await;
        }
    };
    match send(opened, InvoiceCommand::Adjustment(change)).await {
        Ok(
            Ok(InvoiceOutput::AdjustmentSaved { .. } | InvoiceOutput::AdjustmentDeleted(_))
            | Err(InvoiceChangeRefusal::AlreadySent(_)),
        ) => Redirect::to(&format!("{}?ajuste=1", invoice_page(invoice))).into_response(),
        Ok(Ok(_)) => crate::baskets::unavailable(),
        Ok(Err(refusal)) => {
            let field = match refusal {
                InvoiceChangeRefusal::Adjustment(refusal) => refused_field(refusal),
                InvoiceChangeRefusal::UnknownFund(_)
                | InvoiceChangeRefusal::FundClosed
                | InvoiceChangeRefusal::FundNotYours => "fund",
                _ => "",
            };
            again(state, opened, stored, typed, field, refusal.message_key()).await
        }
        Err(response) => *response,
    }
}

/// The invoice's page with the adjustment's form as typed and the refusal `key`.
async fn again(
    state: &AppState,
    opened: &Opened,
    stored: StoredInvoice,
    typed: Typed,
    field: &'static str,
    key: &str,
) -> Response {
    let t = &state.inner.i18n;
    let shown = Page {
        stored: Some(stored),
        notices: vec![refused(t.get(key))],
        adjustment: Some(Typed {
            refused_field: field,
            ..typed
        }),
        ..Page::default()
    };
    page(state, opened, None, shown).await
}

/// `POST /equipe/aquisicao/notas-fiscais/{id}/ajustes` (item 6): adds an adjustment.
pub(crate) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    let opened = match open_to_post(&state, &headers, &posted.csrf, Permission::Invoices) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let invoice = InvoiceId(id);
    let send = SendId::parse(&posted.send);
    let change = posted
        .adjustment(&state.inner.i18n)
        .map(|adjustment| AdjustmentChange::Add {
            send,
            invoice,
            adjustment,
        });
    let typed = Typed {
        id: None,
        posted,
        refused_field: "",
    };
    changed(&state, &opened, invoice, typed, change).await
}

/// `POST /equipe/aquisicao/notas-fiscais/{id}/ajustes/{adjustment}` (item 6): saves or,
/// with `apagar`, deletes an adjustment.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, adjustment)): Path<(i64, i64)>,
    Form(posted): Form<Posted>,
) -> Response {
    let opened = match open_to_post(&state, &headers, &posted.csrf, Permission::Invoices) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let invoice = InvoiceId(id);
    let adjustment_id = AdjustmentId(adjustment);
    let row_version = posted.row_version.unwrap_or_default();
    let change = if posted.apagar.is_some() {
        Ok(AdjustmentChange::Delete {
            id: adjustment_id,
            row_version,
        })
    } else {
        posted
            .adjustment(&state.inner.i18n)
            .map(|adjustment| AdjustmentChange::Edit {
                id: adjustment_id,
                row_version,
                adjustment,
            })
    };
    let typed = Typed {
        id: Some(adjustment_id),
        posted,
        refused_field: "",
    };
    changed(&state, &opened, invoice, typed, change).await
}

/// The reasons page, with the notices of the last change.
async fn reasons_page(state: &AppState, opened: &Opened, notices: Vec<Notice>) -> Response {
    let invoices = Arc::clone(&opened.invoices);
    let reasons = match blocking(move || invoices.adjustment_reasons()).await {
        Ok(reasons) => reasons,
        Err(response) => return *response,
    };
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffAdjustmentReasons {
        t: &state.inner.i18n,
        csrf: &opened.session.csrf,
        notices,
        reasons: reasons
            .into_iter()
            .map(|reason| (reason.id.0, reason.name))
            .collect(),
        changes: opened.session.identity.can(Permission::Invoices),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/motivos-de-ajuste` (item 7).
pub(crate) async fn reasons(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok(opened) => reasons_page(&state, &opened, Vec::new()).await,
        Err(response) => *response,
    }
}

/// A reason added, renamed or removed.
#[derive(Deserialize)]
pub(crate) struct ReasonForm {
    csrf: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    remove: Option<String>,
}

impl ReasonForm {
    /// The change the form asks for.
    fn change(self) -> AdjustmentReasonChange {
        match (self.id.map(AdjustmentReasonId), self.remove.is_some()) {
            (Some(id), true) => AdjustmentReasonChange::Remove { id },
            (Some(id), false) => AdjustmentReasonChange::Rename {
                id,
                name: self.name,
            },
            (None, _) => AdjustmentReasonChange::Add { name: self.name },
        }
    }
}

/// `POST /equipe/aquisicao/motivos-de-ajuste` (item 7).
pub(crate) async fn change_reason(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ReasonForm>,
) -> Response {
    let opened = match open_to_post(&state, &headers, &form.csrf, Permission::Invoices) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notices = match send(&opened, InvoiceCommand::AdjustmentReason(form.change())).await {
        Ok(Ok(InvoiceOutput::ReasonChanged)) => vec![ok(t.get("cancel-reasons-saved"))],
        Ok(Err(refusal)) => vec![refused(t.get(refusal.message_key()))],
        Ok(Ok(_)) => return crate::baskets::unavailable(),
        Err(response) => return *response,
    };
    reasons_page(&state, &opened, notices).await
}
