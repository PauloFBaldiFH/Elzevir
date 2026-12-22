// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the day's loan counts of a patron (docs/specs/circulation/loan-counts.md).

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::patrons::{PatronCommand, ReadingHistory};
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::loan_counts::{DayCounts, LoanCountFields};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{LoanCountLine, StaffLoanCounts};

use crate::circulation::{open, unavailable};
use crate::patrons::{failed, full_name, today};
use crate::{AppState, render};

/// The counts in the order of the columns.
const fn shown(day: DayCounts) -> [u64; 4] {
    [day.before, day.lent, day.returned, day.now]
}

/// `GET /equipe/leitores/{id}/contagens`: how many loans the patron had, took, brought back
/// and has today, logged as an opening of the record.
///
/// Koha: `members/statistics.pl`
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let actor = session.identity.id;
    let id = PatronId(id);
    let day = today(&state);
    let read = tokio::task::spawn_blocking(move || {
        let Some(patron) = patrons.patron(id)? else {
            return Ok(None);
        };
        // The opening is logged before the data leaves the server.
        patrons.apply(actor, PatronCommand::View(id))?;
        let counts = loans.loan_counts(id, day).map_err(unavailable)?;
        Ok(Some((patron, counts)))
    })
    .await;
    let (patron, counts) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let none = t.get("loan-counts-no-name");
    // Without a field, the only line is the totals'.
    let lines = if counts.fields == LoanCountFields::NONE {
        Vec::new()
    } else {
        counts
            .lines
            .into_iter()
            .map(|(names, day)| LoanCountLine {
                names: names
                    .into_iter()
                    .map(|name| name.unwrap_or_else(|| none.clone()))
                    .collect(),
                day: shown(day),
            })
            .collect()
    };
    let question = ChoiceKey::LoanCountFields.info().question;
    render(&StaffLoanCounts {
        t,
        name: full_name(&patron.fields.surname, patron.fields.first_name.as_deref()),
        cardnumber: patron.fields.cardnumber.clone(),
        record: format!("/equipe/leitores/{}?secao=historico", id.0),
        keeps_history: patron.fields.reading_history == ReadingHistory::Kept,
        // The columns are named as the choice names its values.
        columns: counts
            .fields
            .iter()
            .map(|field| t.get(&format!("{question}-{}", field.koha_name())))
            .collect(),
        lines,
        total: shown(counts.total),
    })
}
