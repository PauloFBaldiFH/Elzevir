// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the block matrix of the desk: each situation with the answer in force, the
//! answers the library may choose and the choice that holds it
//! (docs/specs/circulation/desk-exceptions.md, item 19).

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_settings::in_force;
use elzevir_app::desk_exceptions::{MatrixAnswer, MatrixRow, MatrixSituation, block_matrix};
use elzevir_domain::renewal::OverduesBlockRenewing;
use elzevir_web_templates::{I18n, MatrixRowShown, StaffBlockMatrix};

use crate::circulation_choices::{open, source_text};
use crate::{AppState, render};

const fn situation_key(situation: MatrixSituation) -> &'static str {
    match situation {
        MatrixSituation::DebtOverLimit => "block-matrix-debt-over",
        MatrixSituation::DebtUnderLimit => "block-matrix-debt-under",
        MatrixSituation::LoanLimit => "block-matrix-loan-limit",
        MatrixSituation::NotForLoan => "block-matrix-not-for-loan",
        MatrixSituation::LostItem => "block-matrix-lost-item",
        MatrixSituation::OverdueAtRenewal => "block-matrix-overdue-renewal",
        MatrixSituation::OnLoanToAnother => "block-matrix-on-loan-to-another",
        MatrixSituation::TitleOnLoan => "block-matrix-title-on-loan",
        MatrixSituation::HeldForAnother => "block-matrix-held-for-another",
        MatrixSituation::OverdueAtCheckout => "block-matrix-overdue-checkout",
        MatrixSituation::TooYoung => "block-matrix-too-young",
        MatrixSituation::HadBefore => "block-matrix-had-before",
        MatrixSituation::RestrictedAtRenewal => "block-matrix-restricted-renewal",
        MatrixSituation::WithdrawnAtCheckin => "block-matrix-withdrawn-return",
        MatrixSituation::LostAtCheckin => "block-matrix-lost-return",
        MatrixSituation::WithdrawnOnLoan => "block-matrix-withdraw-on-loan",
        MatrixSituation::WithdrawnInTransit => "block-matrix-withdraw-in-transit",
        MatrixSituation::HoldRefused => "block-matrix-hold-refused",
        MatrixSituation::RenewalLimit => "block-matrix-renewal-limit",
        MatrixSituation::DebtAtRenewal => "block-matrix-debt-renewal",
        MatrixSituation::HeldAtRenewal => "block-matrix-held-renewal",
    }
}

const fn answer_key(answer: MatrixAnswer) -> &'static str {
    match answer {
        MatrixAnswer::Blocks => "block-matrix-answer-blocks",
        MatrixAnswer::NeedsException => "block-matrix-answer-needs-exception",
        MatrixAnswer::AsksToConfirm => "block-matrix-answer-asks-to-confirm",
        MatrixAnswer::OnlyWarns => "block-matrix-answer-only-warns",
        MatrixAnswer::Allows => "block-matrix-answer-allows",
    }
}

/// The answer in force; for the overdue row, which loans it stops.
fn answer_text(t: &I18n, row: &MatrixRow) -> String {
    let answer = t.get(answer_key(row.answer));
    match row.reach {
        Some(OverduesBlockRenewing::Block) => {
            format!("{answer}, {}", t.get("block-matrix-reach-block"))
        }
        Some(OverduesBlockRenewing::BlockItem) => {
            format!("{answer}, {}", t.get("block-matrix-reach-blockitem"))
        }
        Some(OverduesBlockRenewing::Allow) | None => answer,
    }
}

/// `GET /equipe/admin/escolhas/matriz`.
pub(crate) async fn matrix(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(Ok(policy)) = tokio::task::spawn_blocking(move || store.policies_in_force()).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let rows: Vec<MatrixRowShown> = block_matrix(&policy.circulation)
        .iter()
        .map(|row| {
            let held = in_force(&policy, row.choice);
            MatrixRowShown {
                situation: t.get(situation_key(row.situation)),
                answer: answer_text(t, row),
                offered: row
                    .offered
                    .iter()
                    .map(|answer| t.get(answer_key(*answer)))
                    .collect::<Vec<_>>()
                    .join(" · "),
                source: source_text(t, row.choice, held.value, held.source),
                change: format!(
                    "/equipe/admin/escolhas#{}",
                    row.choice.info().key.replace('.', "-")
                ),
            }
        })
        .collect();
    render(&StaffBlockMatrix {
        t,
        total: t.get_numbers(
            "block-matrix-caption",
            &[("count", u64::try_from(rows.len()).unwrap_or(u64::MAX))],
        ),
        rows,
        reasons_link: crate::circulation_choices::keeps_reasons(&state, &session),
        profiles_link: crate::staff_bar::manages_staff(&state, &session),
    })
}
