// SPDX-License-Identifier: GPL-3.0-or-later
//! `GET /equipe/circulacao/separar`: the Items on the shelves that fill holds in the queue
//! (docs/specs/circulation/holds-to-pull.md).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::holds_to_pull::{PullFilter, PullListItem, PullListRow};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{DeskOption, I18n, PullItemView, PullRowView, StaffHoldsToPull};
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::back_office;
use crate::patrons::{full_name, shown, today};
use crate::{AppState, render};

/// Query string of the page: the first and last days and the branch.
#[derive(Deserialize)]
pub(crate) struct PullParams {
    de: Option<String>,
    ate: Option<String>,
    biblioteca: Option<String>,
}

/// A day from the query string; an empty field takes the default.
fn day(text: Option<&str>, default: Date) -> Option<Date> {
    match text.map(str::trim).filter(|text| !text.is_empty()) {
        None => Some(default),
        Some(text) => text.parse().ok(),
    }
}

/// The branch chosen; an empty field is every branch.
fn branch(text: Option<&str>) -> Result<Option<BranchId>, std::num::ParseIntError> {
    match text.map(str::trim).filter(|text| !text.is_empty()) {
        None => Ok(None),
        Some(text) => text.parse().map(|id| Some(BranchId(id))),
    }
}

fn joined(parts: &[Option<&str>]) -> Option<String> {
    let parts: Vec<&str> = parts
        .iter()
        .flatten()
        .copied()
        .filter(|part| !part.trim().is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn item_view(t: &I18n, item: PullListItem) -> PullItemView {
    PullItemView {
        call_number: item.call_number.unwrap_or_else(|| "—".to_owned()),
        place: joined(&[
            Some(&item.branch),
            item.location.as_deref(),
            item.collection.as_deref(),
        ])
        .unwrap_or_default(),
        copy: item.copy_number,
        barcode: if item.barcode.is_empty() {
            t.get("pull-no-barcode")
        } else {
            item.barcode
        },
    }
}

fn row_view(t: &I18n, row: PullListRow) -> PullRowView {
    let hold = row.first_hold;
    let available = u64::try_from(row.items.len()).unwrap_or(u64::MAX);
    PullRowView {
        byline: joined(&[
            row.author.as_deref(),
            row.edition.as_deref(),
            row.date.as_deref(),
        ]),
        title: row.title,
        to_pull: row.to_pull,
        counts: t.get_numbers(
            "pull-counts",
            &[
                ("patrons", u64::from(row.patrons)),
                ("available", available),
            ],
        ),
        patron_url: format!("/equipe/leitores/{}", hold.patron.0),
        patron: full_name(&hold.surname, hold.first_name.as_deref()),
        hold_line: t.get_texts(
            "pull-hold-line",
            &[
                ("date", &shown(t, hold.placed_on)),
                ("pickup", &hold.pickup),
            ],
        ),
        only_item: hold
            .only_item
            .map(|barcode| t.get_with("pull-only-item", "barcode", &barcode)),
        note: hold
            .note
            .map(|note| t.get_with("holds-note-of", "note", &note)),
        has_copy: row.items.iter().any(|item| item.copy_number.is_some()),
        items: row
            .items
            .into_iter()
            .map(|item| item_view(t, item))
            .collect(),
    }
}

/// `GET /equipe/circulacao/separar`: the list, every branch unless one is chosen.
pub(crate) async fn holds_to_pull(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PullParams>,
) -> Response {
    let (_, _, loans) = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let now = today(&state);
    let counted = match crate::policy_in_force::read(&state).await {
        Ok(policy) => PullFilter::opening(now, policy.holds_counted_until(now)),
        Err(status) => return status.into_response(),
    };
    let (Some(first), Some(last), Some(chosen)) = (
        day(params.de.as_deref(), counted.first),
        day(params.ate.as_deref(), counted.last),
        branch(params.biblioteca.as_deref()).ok(),
    ) else {
        return (StatusCode::BAD_REQUEST, "bad filter").into_response();
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let filter = PullFilter {
        first,
        last,
        branch: chosen,
    };
    let read = tokio::task::spawn_blocking(move || {
        let codes = catalog.codes().map_err(|_| ())?;
        let rows = loans.holds_to_pull(filter).map_err(|_| ())?;
        Ok::<_, ()>((codes, rows))
    })
    .await;
    let Ok(Ok((codes, rows))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let branch_name = codes
        .branches
        .iter()
        .find(|branch| Some(branch.id) == chosen)
        .map(|branch| branch.name.clone());
    if chosen.is_some() && branch_name.is_none() {
        return (StatusCode::NOT_FOUND, "no such branch").into_response();
    }
    let (first_text, last_text) = (shown(t, first), shown(t, last));
    let summary = match &branch_name {
        Some(name) => t.get_texts(
            "pull-summary-branch",
            &[
                ("first", &first_text),
                ("last", &last_text),
                ("branch", name),
            ],
        ),
        None => t.get_texts(
            "pull-summary-every",
            &[("first", &first_text), ("last", &last_text)],
        ),
    };
    let items: u64 = rows.iter().map(|row| u64::from(row.to_pull)).sum();
    let titles = u64::try_from(rows.len()).unwrap_or(u64::MAX);
    render(&StaffHoldsToPull {
        t,
        first: first.to_string(),
        last: last.to_string(),
        summary,
        branches: codes
            .branches
            .into_iter()
            .map(|branch| DeskOption {
                id: branch.id.0,
                selected: Some(branch.id) == chosen,
                name: branch.name,
            })
            .collect(),
        swapped: first > last,
        totals: t.get_numbers("pull-totals", &[("titles", titles), ("items", items)]),
        rows: rows.into_iter().map(|row| row_view(t, row)).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_field_takes_the_default_and_a_bad_one_is_refused() {
        let default: Date = "2026-12-01".parse().unwrap();
        assert_eq!(day(None, default), Some(default));
        assert_eq!(day(Some(" "), default), Some(default));
        assert_eq!(
            day(Some("2026-11-20"), default),
            Some("2026-11-20".parse().unwrap())
        );
        assert_eq!(day(Some("20/11/2026"), default), None);
        assert_eq!(branch(Some("")), Ok(None));
        assert_eq!(branch(Some("3")), Ok(Some(BranchId(3))));
        assert!(branch(Some("x")).is_err());
    }

    #[test]
    fn empty_parts_are_left_out_of_a_line() {
        assert_eq!(
            joined(&[Some("Central"), None, Some(" "), Some("Infantil")]),
            Some("Central · Infantil".to_owned())
        );
        assert_eq!(joined(&[None, Some("")]), None);
    }
}
