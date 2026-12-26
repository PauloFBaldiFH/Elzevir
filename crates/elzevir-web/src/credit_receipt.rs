// SPDX-License-Identifier: GPL-3.0-or-later
//! The printed receipt of a payment or other credit (docs/specs/circulation/receipts.md).

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::{AccountLineId, CreditReceipt, LineKind};
use elzevir_app::patrons::{Patron, PatronCommand};
use elzevir_app::printing::{Receipt, ReceiptRow, ReceiptTexts};
use elzevir_domain::account::CreditType;
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronId;
use elzevir_domain::receipt_number::ReceiptNumbering;
use elzevir_web_templates::I18n;

use crate::AppState;
use crate::circulation::{money, open, unavailable};
use crate::patron_account::label_key;
use crate::patrons::{failed, shown};

/// The receipt as printed, in the interface's language (items 2 to 5). Where the library
/// numbers its receipts, one with no number of its own says that it shows the line of the
/// account (item 10).
///
/// Koha: `members/printfeercpt.pl`, letter `ACCOUNT_CREDIT`
fn receipt(t: &I18n, patron: &Patron, read: &CreditReceipt, numbers_receipts: bool) -> Receipt {
    let credit = &read.credit;
    let what = t.get(&label_key(credit.kind));
    let name = match patron.fields.called() {
        Some(first) => format!("{first} {}", patron.fields.surname),
        None => patron.fields.surname.clone(),
    };
    // Only a payment is money received (account.md, item 35).
    let patron_line = if credit.kind == LineKind::Credit(CreditType::Payment) {
        t.get_texts("receipt-received", &[("name", &name)])
    } else {
        t.get_texts("receipt-for", &[("what", &what), ("name", &name)])
    };
    let positive = |amount: Money| money(t, Money(-amount.0));
    Receipt {
        title: t.get_texts("receipt-title", &[("what", &what)]),
        branch: read.branch.clone(),
        day: shown(t, credit.day),
        number: match &credit.receipt_number {
            Some(number) => number.clone(),
            None => credit.id.0.to_string(),
        },
        patron: patron_line,
        cardnumber: patron.fields.cardnumber.clone(),
        method: credit
            .method
            .as_ref()
            .map(|method| t.get_texts("receipt-method", &[("method", method)])),
        void: credit.void,
        paid: read
            .paid
            .iter()
            .map(|debit| {
                let kind = t.get(&label_key(debit.kind));
                ReceiptRow {
                    what: match &debit.title {
                        Some(title) => format!("{kind} · {title}"),
                        None => kind,
                    },
                    amount: money(t, debit.amount),
                }
            })
            .collect(),
        available: (credit.outstanding.0 != 0 && !credit.void)
            .then(|| positive(credit.outstanding)),
        total: positive(credit.amount),
        owed: money(t, read.owed),
        texts: ReceiptTexts {
            number: t.get(if credit.receipt_number.is_some() || !numbers_receipts {
                "receipt-number"
            } else {
                "receipt-line"
            }),
            cardnumber: t.get("receipt-cardnumber"),
            paid: t.get("receipt-paid"),
            available: t.get("receipt-available"),
            total: t.get("receipt-total"),
            owed: t.get("receipt-owed"),
            void: t.get("receipt-void"),
        },
    }
}

/// `GET /equipe/leitores/{id}/conta/{line}/recibo`: the credit's receipt as a PDF, logged
/// as an opening of the record (items 1 and 6).
pub(crate) async fn print(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, line)): Path<(i64, i64)>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(printer) = state.printer.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let actor = session.identity.id;
    let id = PatronId(id);
    let i18n = state.clone();
    let numbers_receipts = match crate::policy_in_force::read(&state).await {
        Ok(policy) => policy.receipt_numbering().value != ReceiptNumbering::Line,
        Err(status) => return status.into_response(),
    };
    let typeset = tokio::task::spawn_blocking(move || {
        let Some(read) = loans
            .receipt(id, AccountLineId(line))
            .map_err(unavailable)?
        else {
            return Ok(None);
        };
        // The opening is logged before the data leaves the server.
        patrons.apply(actor, PatronCommand::View(id))?;
        let Some(patron) = patrons.patron(id)? else {
            return Ok(None);
        };
        Ok(Some(printer.receipt(&receipt(
            i18n.library_texts(),
            &patron,
            &read,
            numbers_receipts,
        ))))
    })
    .await;
    match typeset {
        Ok(Ok(Some(Ok(pdf)))) => {
            let mut response = (
                [
                    (header::CONTENT_TYPE, "application/pdf"),
                    (
                        header::CONTENT_DISPOSITION,
                        "inline; filename=\"recibo.pdf\"",
                    ),
                ],
                pdf,
            )
                .into_response();
            // The patron's record prints it from a frame of its own (item 13).
            crate::contents::framed_by_own_pages(&mut response);
            response
        }
        Ok(Ok(Some(Err(error)))) => {
            (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()
        }
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
