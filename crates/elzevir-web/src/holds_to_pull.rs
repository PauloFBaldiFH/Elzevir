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
    NotOnShelf, NotOnShelfDone, OlderHolds, PullBy, PullFilter, PullListItem, PullListRow,
    PullLoss, PullOrder, PullPage, PullPart, ROWS_PER_PAGE, Reason,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::hold::HoldId;
use elzevir_web_templates::{
    I18n, Notice, OverdueSort, PullItemView, PullRowView, StaffHoldsToPull, url_encode,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{Opened, back_office, now, ok, refusal_notices, refused};
use crate::patron_sight::{Elsewhere, work_at};
use crate::patrons::{full_name, shown, today};
use crate::security::tokens_match;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/separar";

/// `ordem` of the list by title; any other value is the default, the order of the shelves.
const BY_TITLE: &str = "titulo";

/// `pagina` of the whole list on one page, for the paper.
const WHOLE: &str = "todas";

/// Query string of the page: the first and last days, the branch, the order and the page.
#[derive(Default, Deserialize)]
pub(crate) struct PullParams {
    de: Option<String>,
    ate: Option<String>,
    biblioteca: Option<String>,
    #[serde(default)]
    ordem: String,
    #[serde(default)]
    pagina: String,
}

/// The part of the list a `pagina` asks for; anything that is no page is the first.
fn part(text: &str) -> PullPart {
    match text.trim() {
        WHOLE => PullPart::Whole,
        page => PullPart::Page(page.parse().unwrap_or(1)),
    }
}

/// The address of `part` of the list of `filter` in `order`.
fn address(filter: PullFilter, order: PullOrder, part: PullPart) -> String {
    let mut address = format!("{PATH}?de={}&ate={}", filter.first, filter.last);
    if let Some(branch) = filter.branch {
        address = format!("{address}&biblioteca={}", branch.0);
    }
    if order == PullOrder::Title {
        address = format!("{address}&ordem={BY_TITLE}");
    }
    match part {
        PullPart::Whole => format!("{address}&pagina={WHOLE}"),
        PullPart::Page(page) if page > 1 => format!("{address}&pagina={page}"),
        PullPart::Page(_) => address,
    }
}

impl PullParams {
    /// The address of the list these ask for.
    fn address(&self) -> String {
        let named = [
            ("de", self.de.as_deref()),
            ("ate", self.ate.as_deref()),
            ("biblioteca", self.biblioteca.as_deref()),
            ("ordem", Some(self.ordem.as_str())),
            ("pagina", Some(self.pagina.as_str())),
        ];
        let asked: Vec<String> = named
            .into_iter()
            .filter_map(|(name, value)| Some((name, value?)))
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
pub(crate) fn branch(text: Option<&str>) -> Result<Option<BranchId>, std::num::ParseIntError> {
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

/// Why the branch of a row is the one that pulls (item 19).
const fn pulled_by_key(reason: Reason) -> &'static str {
    match reason {
        Reason::AskedItem => "pull-by-asked-item",
        Reason::Pickup => "pull-by-pickup",
        Reason::GoesHome => "pull-by-goes-home",
        Reason::Kept | Reason::Order => "pull-by-order",
    }
}

fn row_view(t: &I18n, elsewhere: &Elsewhere, row: PullListRow) -> PullRowView {
    let hold = row.first_hold;
    let (patron, patron_url) = elsewhere.person(
        hold.patron,
        full_name(&hold.surname, hold.first_name.as_deref()),
        format!("/equipe/leitores/{}", hold.patron.0),
    );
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
        patron_url,
        patron,
        hold_line: t.get_texts(
            "pull-hold-line",
            &[
                ("date", &shown(t, hold.placed_on)),
                ("pickup", &hold.pickup),
            ],
        ),
        pulled_by: row
            .pulled_by
            .map(|(branch, reason)| t.get_with(pulled_by_key(reason), "branch", &branch)),
        only_item: match (&hold.only_item, &hold.volume) {
            (Some(barcode), _) => Some(t.get_with("pull-only-item", "barcode", barcode)),
            (None, Some(volume)) => Some(t.get_with("hold-volume-wanted", "volume", volume)),
            (None, None) => None,
        },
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

/// The days and the branch of the list in one sentence.
fn summary(t: &I18n, filter: PullFilter, branch: Option<&str>) -> String {
    let (first, last) = (shown(t, filter.first), shown(t, filter.last));
    match branch {
        Some(name) => t.get_texts(
            "pull-summary-branch",
            &[("first", &first), ("last", &last), ("branch", name)],
        ),
        None => t.get_texts("pull-summary-every", &[("first", &first), ("last", &last)]),
    }
}

/// The orders of the list; choosing one goes to its first page, or keeps the whole list.
fn orders(t: &I18n, filter: PullFilter, order: PullOrder, part: PullPart) -> Vec<OverdueSort> {
    let part = match part {
        PullPart::Whole => PullPart::Whole,
        PullPart::Page(_) => PullPart::Page(1),
    };
    [
        (PullOrder::Shelf, "pull-by-shelf"),
        (PullOrder::Title, "overdue-by-title"),
    ]
    .into_iter()
    .map(|(one, key)| OverdueSort {
        text: t.get(key),
        href: address(filter, one, part),
        current: one == order,
    })
    .collect()
}

/// "Titles 51 to 100 of 120"; `None` when the page has every title.
fn range(t: &I18n, list: &PullPage) -> Option<String> {
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    let before = (list.page - 1).saturating_mul(ROWS_PER_PAGE);
    (list.rows.len() < list.titles).then(|| {
        t.get_numbers(
            "pull-range",
            &[
                ("first", number(before + 1)),
                ("last", number(before + list.rows.len())),
                ("total", number(list.titles)),
            ],
        )
    })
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

/// `page` with the status of what it answers: a refusal is not a success.
pub(crate) fn answered(mut page: Response, refusal: bool) -> Response {
    if refusal && page.status() == StatusCode::OK {
        *page.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    page
}

/// The order `params` ask for: the shelves', unless they say the titles.
fn order_asked(params: &PullParams) -> PullOrder {
    if params.ordem == BY_TITLE {
        PullOrder::Title
    } else {
        PullOrder::Shelf
    }
}

/// How many titles wait since before the first day of the list, and the list with them.
fn older_link(
    t: &I18n,
    filter: PullFilter,
    order: PullOrder,
    waiting: &OlderHolds,
) -> (String, String) {
    let since = PullFilter {
        first: waiting.since,
        ..filter
    };
    let titles = u64::try_from(waiting.titles).unwrap_or(u64::MAX);
    (
        t.get_numbers("pull-older", &[("titles", titles)]),
        address(since, order, PullPart::Page(1)),
    )
}

/// The days the list opens with, and whether each hold is pulled by one branch.
async fn opening(
    state: &AppState,
    loans: &Arc<dyn LoanDesk>,
) -> Result<(PullFilter, bool), StatusCode> {
    let now = today(state);
    let desk = Arc::clone(loans);
    let Ok(Ok(oldest)) = tokio::task::spawn_blocking(move || desk.pull_opens_since()).await else {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    };
    let policy = crate::policy_in_force::read(state).await?;
    Ok((
        PullFilter::opening(now, policy.holds_counted_until(now), oldest),
        policy.pull_by().value == PullBy::OneBranch,
    ))
}

/// The list `params` ask for, with what was just done or refused.
async fn page(
    state: &AppState,
    (session, _, loans): Opened,
    params: &PullParams,
    notices: Vec<Notice>,
) -> Response {
    let now = today(state);
    let (counted, one_pulls) = match opening(state, &loans).await {
        Ok(opening) => opening,
        Err(status) => return status.into_response(),
    };
    let (Some(first), Some(last), Some(chosen)) = (
        day(params.de.as_deref(), counted.first),
        day(params.ate.as_deref(), counted.last),
        branch(params.biblioteca.as_deref()).ok(),
    ) else {
        return (StatusCode::BAD_REQUEST, "bad filter").into_response();
    };
    let at = match work_at(state, &session, chosen, Permission::CirculationBackOffice).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let chosen = at.branch;
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let filter = PullFilter {
        first,
        last,
        branch: chosen,
    };
    let order = order_asked(params);
    let part = part(&params.pagina);
    let read = tokio::task::spawn_blocking(move || {
        let codes = catalog.codes().map_err(|_| ())?;
        let found = loans
            .holds_to_pull(filter, now, order, part)
            .map_err(|_| ())?;
        let loss = loans.pull_loss().map_err(|_| ())?;
        Ok::<_, ()>((codes, found, loss))
    })
    .await;
    let Ok(Ok((codes, found, loss))) = read else {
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
    let named = found.rows.iter().map(|row| row.first_hold.patron).collect();
    let elsewhere = match Elsewhere::among(state, &session, named).await {
        Ok(elsewhere) => elsewhere,
        Err(status) => return status.into_response(),
    };
    let titles = u64::try_from(found.titles).unwrap_or(u64::MAX);
    let last_page = found.titles.div_ceil(ROWS_PER_PAGE).max(1);
    let paged = part != PullPart::Whole;
    let to = |part| address(filter, order, part);
    let refusal = notices.iter().any(|notice| notice.refused);
    let page = render(&StaffHoldsToPull {
        t,
        csrf: &session.csrf,
        notices,
        marks_lost: one_pulls || loss != PullLoss::DoNotAllow,
        not_found_url: one_pulls.then_some(crate::items_not_found::PATH),
        tells: loss == PullLoss::AllowAndNotify,
        branch: chosen.map(|branch| branch.0),
        first: first.to_string(),
        last: last.to_string(),
        summary: summary(t, filter, branch_name.as_deref()),
        order: (order == PullOrder::Title).then_some(BY_TITLE),
        orders: orders(t, filter, order, part),
        range: range(t, &found),
        part: match part {
            PullPart::Whole => WHOLE.to_owned(),
            PullPart::Page(_) => found.page.to_string(),
        },
        previous_url: (paged && found.page > 1).then(|| to(PullPart::Page(found.page - 1))),
        next_url: (paged && found.page < last_page).then(|| to(PullPart::Page(found.page + 1))),
        whole_url: (paged && last_page > 1).then(|| to(PullPart::Whole)),
        pages_url: (!paged && last_page > 1).then(|| to(PullPart::Page(1))),
        every: at.every(),
        branches: at.options(codes.branches),
        swapped: first > last,
        older: (found.older)
            .filter(|_| first <= last)
            .map(|older| older_link(t, filter, order, &older)),
        totals: t.get_numbers(
            "pull-totals",
            &[("titles", titles), ("items", found.to_pull)],
        ),
        rows: found
            .rows
            .into_iter()
            .map(|row| row_view(t, &elsewhere, row))
            .collect(),
    });
    answered(page, refusal)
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
    #[serde(default)]
    ordem: String,
    #[serde(default)]
    pagina: String,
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
        ordem: form.ordem,
        pagina: form.pagina,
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
    if done.passed_on {
        return "pull-not-found-done";
    }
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
            pagina: "2".to_owned(),
            ..PullParams::default()
        };
        assert_eq!(
            asked.address(),
            format!("{PATH}?de=2026-11-18&biblioteca=3&pagina=2")
        );
    }

    #[test]
    fn an_address_keeps_the_filter_the_order_and_the_part() {
        let filter = PullFilter {
            first: "2026-12-01".parse().unwrap(),
            last: "2026-12-03".parse().unwrap(),
            branch: None,
        };
        let opening = "/equipe/circulacao/separar?de=2026-12-01&ate=2026-12-03";
        assert_eq!(
            address(filter, PullOrder::Shelf, PullPart::Page(1)),
            opening
        );
        let branch = PullFilter {
            branch: Some(BranchId(2)),
            ..filter
        };
        assert_eq!(
            address(branch, PullOrder::Title, PullPart::Page(3)),
            format!("{opening}&biblioteca=2&ordem=titulo&pagina=3")
        );
        assert_eq!(
            address(filter, PullOrder::Shelf, PullPart::Whole),
            format!("{opening}&pagina=todas")
        );
        assert_eq!(part("todas"), PullPart::Whole);
        assert_eq!(part(" 4 "), PullPart::Page(4));
        assert_eq!([part(""), part("-1")], [PullPart::Page(1); 2]);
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
