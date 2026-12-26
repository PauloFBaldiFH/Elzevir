// SPDX-License-Identifier: GPL-3.0-or-later
//! The report of what each use of the registers received
//! (docs/specs/circulation/cash-register.md, item 43).

use elzevir_app::cash::{CashError, EndedUse};
use elzevir_app::reports::Period;
use elzevir_domain::catalog::Money;
use elzevir_web_templates::{I18n, ReportTable};

use super::{stored_moment, with};
use crate::AppState;
use crate::circulation::money;
use crate::session::ActiveSession;

/// The headers after the branch, the register, the use, and when it ended.
const AMOUNTS: [&str; 7] = [
    "reports-cash-in-drawer",
    "reports-cash-other",
    "reports-handed-back",
    "cash-expected",
    "cash-counted",
    "reports-cash-missing",
    "reports-cash-over",
];

/// The uses that ended in `period` at the branches the account works at, with the totals.
/// `None` while the module is off.
pub(crate) async fn table(
    state: &AppState,
    session: &ActiveSession,
    period: Period,
) -> Result<Option<ReportTable>, CashError> {
    let Some(drawers) = state.modules.cash() else {
        return Ok(None);
    };
    let mut uses = with(drawers, move |port| port.ended(period)).await?;
    let within = crate::active_branch::branches(state, session).await;
    uses.retain(|one| within.iter().any(|branch| branch.id == one.branch.0));
    Ok(Some(lines(&state.inner.i18n, &uses, |id| {
        within
            .iter()
            .find(|branch| branch.id == id)
            .map_or_else(String::new, |branch| branch.name.clone())
    })))
}

/// The amounts of a use in the order of [`AMOUNTS`]. What was missing and what was too much
/// stand in columns of their own, so that no amount needs a sign.
fn amounts(one: &EndedUse) -> [Option<Money>; 7] {
    let difference = one
        .counted
        .map(|(expected, counted)| counted.0.saturating_sub(expected.0));
    let part = |amount: i64| (amount > 0).then_some(Money(amount));
    [
        Some(one.in_drawer),
        Some(one.other),
        Some(one.given_back),
        one.counted.map(|(expected, _)| expected),
        one.counted.map(|(_, counted)| counted),
        difference.and_then(|off| part(off.saturating_neg())),
        difference.and_then(part),
    ]
}

fn lines(t: &I18n, uses: &[EndedUse], branch: impl Fn(i64) -> String) -> ReportTable {
    let mut totals = [0_i64; 7];
    let mut rows: Vec<Vec<String>> = Vec::with_capacity(uses.len() + 1);
    for one in uses {
        let mut row = vec![
            branch(one.branch.0),
            one.register.clone(),
            one.id.0.to_string(),
            stored_moment(t, &one.ended_at),
        ];
        for (total, amount) in totals.iter_mut().zip(amounts(one)) {
            *total = total.saturating_add(amount.map_or(0, |amount| amount.0));
            row.push(amount.map_or_else(String::new, |amount| money(t, amount)));
        }
        rows.push(row);
    }
    let mut total = vec![
        t.get("reports-total"),
        String::new(),
        String::new(),
        String::new(),
    ];
    total.extend(totals.map(|amount| money(t, Money(amount))));
    rows.push(total);
    let headers = [
        "reports-branch",
        "cash-register",
        "cash-use",
        "reports-cash-ended",
    ];
    ReportTable {
        charts: Vec::new(),
        headers: (headers.iter().chain(&AMOUNTS))
            .map(|key| t.get(key))
            .collect(),
        rows,
    }
}
