// SPDX-License-Identifier: GPL-3.0-or-later
//! The section of `/equipe/admin/tarefas` with the loans whose due date cannot be read, and the
//! form that gives one of them another (docs/specs/operations/tasks.md, item 19a).

use std::sync::Arc;

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationDeskError, CirculationRefusal};
use elzevir_app::staff::Permission;
use elzevir_app::unread_loans::{GiveDueDate, UnreadLoans};
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{I18n, Notice, UnreadLoanList, UnreadLoanRow};
use jiff::civil::Date;
use serde::Deserialize;

use crate::AppState;
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::tasks::{Asked, now, open, show};

/// Where the form goes.
pub(crate) const PATH: &str = "/equipe/admin/tarefas/data-de-devolucao";

/// The day typed for a loan, which is in doubt.
pub(crate) struct Typed {
    item: ItemId,
    day: Date,
}

/// The posted form. `certo` is the day the page asked about, so another day asks anew.
#[derive(Deserialize)]
pub(crate) struct Given {
    csrf: String,
    exemplar: i64,
    dia: String,
    #[serde(default)]
    certo: String,
}

/// `POST /equipe/admin/tarefas/data-de-devolucao`: gives the loan its new due date and shows
/// the list anew under the result.
pub(crate) async fn give(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Given>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !session.identity.can(Permission::ChooseDueDate) {
        return crate::refusal::lacks(&[Permission::ChooseDueDate]);
    }
    let t = &state.inner.i18n;
    let refused = |text| Notice {
        refused: true,
        text,
    };
    let item = ItemId(form.exemplar);
    let Ok(day) = form.dia.trim().parse::<Date>() else {
        let notice = refused(t.get("unread-loans-error-typed"));
        return show(&state, &session, ports, Asked::DueDate(notice, None)).await;
    };
    let asked = GiveDueDate {
        item,
        day,
        sure: form.certo == form.dia,
        at: now(&state),
    };
    let (desk, staff) = (Arc::clone(&ports.loans), session.identity.id);
    let done = tokio::task::spawn_blocking(move || {
        // The title, before the loan leaves the list.
        let title = desk
            .unread_loans()?
            .first
            .into_iter()
            .find(|loan| loan.item == item)
            .map(|loan| loan.title)
            .unwrap_or_default();
        desk.give_due_date(staff, asked).map(|due| (title, due))
    });
    let (notice, typed) = match done.await {
        Ok(Ok((title, due))) => {
            let date = shown(t, due.date());
            let told = [("title", title.as_str()), ("date", date.as_str())];
            let text = t.get_texts("unread-loans-given", &told);
            (
                Notice {
                    refused: false,
                    text,
                },
                None,
            )
        }
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::GiveDueDate(refusal)))) => {
            let text = t.get_with(refusal.message_key(), "date", &shown(t, day));
            let typed = refusal.in_doubt().map(|day| Typed { item, day });
            (refused(text), typed)
        }
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    show(&state, &session, ports, Asked::DueDate(notice, typed)).await
}

/// The section, when there is any such loan.
pub(crate) fn section(
    t: &I18n,
    session: &ActiveSession,
    loans: &UnreadLoans,
    typed: Option<&Typed>,
) -> Option<UnreadLoanList> {
    if loans.total == 0 {
        return None;
    }
    let count = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    let needed = Permission::ChooseDueDate;
    let mut rows: Vec<_> = loans
        .first
        .iter()
        .map(|loan| UnreadLoanRow {
            item: loan.item.0,
            title: loan.title.clone(),
            barcode: loan.barcode.clone(),
            lent: loan.lent.map(|day| shown(t, day)),
            doubted: typed
                .filter(|typed| typed.item == loan.item)
                .map(|typed| typed.day.to_string()),
        })
        .collect();
    // The one the page asks about comes first, under the question.
    rows.sort_by_key(|row| row.doubted.is_none());
    Some(UnreadLoanList {
        about: t.get_numbers("unread-loans-about", &[("count", count(loans.total))]),
        cut: (loans.total > loans.first.len())
            .then(|| t.get_numbers("unread-loans-cut", &[("count", count(loans.first.len()))])),
        closed: (!session.identity.can(needed)).then(|| {
            let name = t.get(&format!("staff-permission-{}", needed.as_str()));
            let name = name.split(':').next().unwrap_or(&name);
            t.get_with("unread-loans-closed", "permission", name)
        }),
        action: PATH,
        rows,
    })
}
