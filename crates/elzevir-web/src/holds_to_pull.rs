// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/separar`: the Items on the shelves that fill holds in the queue, and
//! the one said not to be there (docs/specs/circulation/holds-to-pull.md).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use elzevir_app::holds_to_pull::{
    NotOnShelf, NotOnShelfDone, PullFilter, PullListItem, PullListRow, PullLoss,
};
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::hold::HoldId;
use elzevir_web_templates::{
    DeskOption, I18n, Notice, PullItemView, PullRowView, StaffHoldsToPull, url_encode,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{Opened, back_office, now, ok, refusal_notices, refused};
use crate::patrons::{full_name, shown, today};
use crate::security::tokens_match;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/separar";

/// Query string of the page: the first and last days and the branch.
#[derive(Default, Deserialize)]
pub(crate) struct PullParams {
    de: Option<String>,
    ate: Option<String>,
    biblioteca: Option<String>,
}

impl PullParams {
    /// The address of the list these ask for.
    fn address(&self) -> String {
        let named = [
            ("de", &self.de),
            ("ate", &self.ate),
            ("biblioteca", &self.biblioteca),
        ];
        let asked: Vec<String> = named
            .into_iter()
            .filter_map(|(name, value)| Some((name, value.as_deref()?)))
            .filter(|(_, value)| !value.is_empty())
            .map(|(name, value)| format!("{name}={}", url_encode(value)))
            .collect();
        if asked.is_empty() {
            PATH.to_owned()
        } else {
            format!("{PATH}?{}", asked.join("&"))
        }
    }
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
        id: item.item.0,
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
        hold: hold.hold.0,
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
    let opened = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let notices = match after_post::take(&state, &headers, &opened.0, &params.address()) {
        Some(Kept::Notices(notices)) => notices,
        _ => Vec::new(),
    };
    page(&state, opened, &params, notices).await
}

/// The list `params` ask for, with what was just done or refused.
async fn page(
    state: &AppState,
    (session, _, loans): Opened,
    params: &PullParams,
    notices: Vec<Notice>,
) -> Response {
    let now = today(state);
    let (Some(first), Some(last), Some(chosen)) = (
        day(params.de.as_deref(), PullFilter::opening(now).first),
        day(params.ate.as_deref(), now),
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
        let loss = loans.pull_loss().map_err(|_| ())?;
        Ok::<_, ()>((codes, rows, loss))
    })
    .await;
    let Ok(Ok((codes, rows, loss))) = read else {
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
    let summary = summary(t, (first, last), branch_name.as_deref());
    let items: u64 = rows.iter().map(|row| u64::from(row.to_pull)).sum();
    let titles = u64::try_from(rows.len()).unwrap_or(u64::MAX);
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffHoldsToPull {
        t,
        csrf: &session.csrf,
        notices,
        marks_lost: loss != PullLoss::DoNotAllow,
        tells: loss == PullLoss::AllowAndNotify,
        branch: chosen.map(|branch| branch.0),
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
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The days and the branch of the list in one sentence.
fn summary(t: &I18n, (first, last): (Date, Date), branch: Option<&str>) -> String {
    let (first, last) = (shown(t, first), shown(t, last));
    match branch {
        Some(name) => t.get_texts(
            "pull-summary-branch",
            &[("first", &first), ("last", &last), ("branch", name)],
        ),
        None => t.get_texts("pull-summary-every", &[("first", &first), ("last", &last)]),
    }
}

/// The form that says an Item is not on the shelf, with the list it was sent from.
#[derive(Deserialize)]
pub(crate) struct NotOnShelfForm {
    csrf: String,
    hold: i64,
    #[serde(default)]
    de: Option<String>,
    #[serde(default)]
    ate: Option<String>,
    #[serde(default)]
    biblioteca: Option<String>,
}

/// `POST /equipe/circulacao/separar/{item}/nao-encontrado` (item 10).
///
/// Koha: `circ/pendingreserves.pl`, `cud-mark_as_lost`.
pub(crate) async fn not_on_shelf(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(item): Path<i64>,
    Form(form): Form<NotOnShelfForm>,
) -> Response {
    let opened = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.0.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let params = PullParams {
        de: form.de,
        ate: form.ate,
        biblioteca: form.biblioteca,
    };
    let t = &state.inner.i18n;
    let command = CirculationCommand::NotOnShelf(NotOnShelf {
        item: ItemId(item),
        hold: HoldId(form.hold),
        reason: t.get("pull-lost-reason"),
        at: now(&state),
    });
    let (writer, actor) = (Arc::clone(&opened.2), opened.0.identity.id);
    let sent = tokio::task::spawn_blocking(move || writer.circulate(actor, command)).await;
    let notices = match sent {
        Ok(Ok(CirculationOutput::NotOnShelf(done))) => {
            let address = params.address();
            let kept = Kept::Notices(vec![ok(t.get(done_key(done)))]);
            let to = (address.as_str(), address.as_str());
            match after_post::see_other(&state, (&headers, &opened.0), to, kept) {
                Ok(response) => return response,
                Err(Kept::Notices(notices)) => notices,
                Err(_) => Vec::new(),
            }
        }
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_notices(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    page(&state, opened, &params, notices).await
}

/// What the page says was done.
const fn done_key(done: NotOnShelfDone) -> &'static str {
    match (done.ended, done.told) {
        (None, _) => "pull-lost-done",
        (Some(_), false) => "pull-lost-done-ended",
        (Some(_), true) => "pull-lost-done-told",
    }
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
    fn the_address_keeps_what_the_list_was_asked_with() {
        assert_eq!(PullParams::default().address(), PATH);
        let asked = PullParams {
            de: Some("2026-11-18".to_owned()),
            ate: Some(String::new()),
            biblioteca: Some("3".to_owned()),
        };
        assert_eq!(
            asked.address(),
            format!("{PATH}?de=2026-11-18&biblioteca=3")
        );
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
