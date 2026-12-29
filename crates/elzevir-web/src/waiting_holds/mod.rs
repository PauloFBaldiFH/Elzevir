// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/aguardando`: the holds waiting for pickup, as a work list, and
//! the actions on the holds ticked there (docs/specs/circulation/holds.md, items 26 to
//! 46).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patrons::{PatronCommand, PatronDesk};
use elzevir_app::staff::Permission;
use elzevir_app::waiting_holds::{
    LeftOnShelf, PageOf, PassedOnHold, QueuedRequest, ROWS_PER_PAGE, WaitingGroup, WaitingHold,
    WaitingPage, page_of,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use serde::Deserialize;

use elzevir_web_templates::{
    I18n, LeftOnShelfView, Notice, PassedOnView, QueuedRequestView, StaffWaitingHolds,
    WaitingGroupView, WaitingRowView,
};

use crate::circulation::unavailable;
use crate::patron_sight::{Elsewhere, split, work_at};
use crate::patrons::{failed, full_name, shown, today};
use crate::session::ActiveSession;
use crate::{AppState, render};

mod actions;
mod collect;

pub(crate) use actions::act;

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/aguardando";

/// Most pages asked for; the list is far shorter.
const MAX_PAGE: usize = 10_000;

/// Query string of the page: the pickup branch and the page.
#[derive(Deserialize)]
pub(crate) struct WaitingParams {
    biblioteca: Option<String>,
    pagina: Option<String>,
}

impl WaitingParams {
    /// The branch chosen; an empty field is every branch, a bad one is refused.
    fn branch(&self) -> Result<Option<BranchId>, std::num::ParseIntError> {
        match self.biblioteca.as_deref().map(str::trim) {
            None | Some("") => Ok(None),
            Some(text) => text.parse().map(|id| Some(BranchId(id))),
        }
    }

    fn page(&self) -> usize {
        self.pagina
            .as_deref()
            .and_then(|page| page.trim().parse().ok())
            .unwrap_or(1)
            .clamp(1, MAX_PAGE)
    }
}

/// The address of `page` of the list at `branch`.
fn page_url(branch: Option<BranchId>, page: usize) -> String {
    match (branch, page > 1) {
        (None, false) => PATH.to_owned(),
        (None, true) => format!("{PATH}?pagina={page}"),
        (Some(branch), false) => format!("{PATH}?biblioteca={}", branch.0),
        (Some(branch), true) => format!("{PATH}?biblioteca={}&pagina={page}", branch.0),
    }
}

/// Whether the operator may open the list: it exists to act on holds (holds.md, item 30).
pub(crate) fn sees_waiting_holds(session: &ActiveSession) -> bool {
    session.identity.can(Permission::Holds)
}

/// What the page read: the branches, the page or the last page's number, the holds that took
/// an Item by themselves, those in the queue whose patrons asked to cancel, the library's
/// cancellation reasons, and the patrons the operator does not see.
type Read = (
    Vec<elzevir_app::catalog::Named<BranchId>>,
    PageOf,
    Vec<PassedOnHold>,
    Vec<LeftOnShelf>,
    Vec<QueuedRequest>,
    Vec<elzevir_app::hold_reasons::CancellationReason>,
    BTreeMap<PatronId, BranchId>,
);

/// `GET /equipe/circulacao/aguardando`: every branch unless one is chosen.
///
/// Koha: `circ/waitingreserves.pl`
pub(crate) async fn waiting_holds(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<WaitingParams>,
) -> Response {
    let (session, patrons) = match crate::patrons::open(&state, &headers, sees_waiting_holds) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(chosen) = params.branch() else {
        return (StatusCode::BAD_REQUEST, "bad branch").into_response();
    };
    show(
        &state,
        &session,
        patrons,
        (chosen, params.page()),
        Answer::default(),
    )
    .await
}

/// What the page shows of the action just done.
#[derive(Default)]
struct Answer {
    /// The result lines.
    notices: Vec<Notice>,
    /// The barcode collected last, so that reading it twice in a row is told apart from
    /// an Item with no hold (interaction pattern 1.12, rule 6).
    collected: String,
}

/// An Item still on the hold shelf after its hold ended.
fn left_view(t: &I18n, item: LeftOnShelf) -> LeftOnShelfView {
    LeftOnShelfView {
        barcode: item.barcode.unwrap_or_else(|| "—".to_owned()),
        title: item.title,
        at: item.at,
        since: shown(t, item.since),
    }
}

/// The list at `chosen`, page `asked`, under the result lines of an action.
async fn show(
    state: &AppState,
    session: &ActiveSession,
    patrons: Arc<dyn PatronDesk>,
    (chosen, asked): (Option<BranchId>, usize),
    answer: Answer,
) -> Response {
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let at = match work_at(state, session, chosen, Permission::Holds).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let chosen = at.branch;
    let actor = session.identity.id;
    let now = today(state);
    // After an action the list may be shorter: its result lines stay with the last page.
    let clamp = !answer.notices.is_empty();
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let codes = catalog.codes().map_err(|error| {
            elzevir_app::patrons::PatronDeskError::Unavailable(error.to_string())
        })?;
        if chosen.is_some_and(|id| !codes.branches.iter().any(|branch| branch.id == id)) {
            return Ok(None);
        }
        let holds = loans.waiting_holds(chosen).map_err(unavailable)?;
        let passed_on = loans.passed_on_holds(chosen).map_err(unavailable)?;
        let left = loans.left_on_hold_shelf(chosen).map_err(unavailable)?;
        let queued = loans.queued_requests(chosen).map_err(unavailable)?;
        let page = match page_of(holds.clone(), now, asked) {
            PageOf::PastTheEnd(last) if clamp => page_of(holds, now, last),
            page => page,
        };
        let mut elsewhere = BTreeMap::new();
        if let PageOf::Shown(shown) = &page {
            let (seen, others) = split(&*patrons, actor, named(shown, &passed_on, &queued))?;
            elsewhere = others;
            // The opening is logged before the names leave the server (holds.md, item 30).
            patrons.apply(
                actor,
                PatronCommand::ViewWaitingHolds {
                    branch: chosen,
                    patrons: seen,
                },
            )?;
        }
        let reasons = loans.cancellation_reasons().map_err(unavailable)?;
        Ok::<Option<Read>, elzevir_app::patrons::PatronDeskError>(Some((
            codes.branches,
            page,
            passed_on,
            left,
            queued,
            reasons,
            elsewhere,
        )))
    })
    .await;
    let (branches, page, passed_on, left, queued, reasons, elsewhere) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return (StatusCode::NOT_FOUND, "no such branch").into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let page = match page {
        PageOf::Shown(page) => page,
        // A page past the end goes to the last one, as the patron list does.
        PageOf::PastTheEnd(last) => return Redirect::to(&page_url(chosen, last)).into_response(),
    };
    let elsewhere = Elsewhere::said(state, elsewhere).await;
    let t = &state.inner.i18n;
    render(&StaffWaitingHolds {
        t,
        csrf: &session.csrf,
        notices: answer.notices,
        collected: answer.collected,
        branch: chosen.map(|branch| branch.0),
        page: page.page,
        today: now.to_string(),
        reasons: reasons
            .into_iter()
            .map(|reason| (reason.id.0, reason.name))
            .collect(),
        every: at.every(),
        branches: at.options(branches),
        counts: counts(t, &page),
        range: range(t, &page),
        previous_url: (page.page > 1).then(|| page_url(chosen, page.page - 1)),
        next_url: (page.page < page.pages).then(|| page_url(chosen, page.page + 1)),
        passed_on_heading: t
            .get_numbers("waiting-passed-on", &[("count", number(passed_on.len()))]),
        passed_on: passed_on
            .into_iter()
            .map(|hold| passed_on_view(t, &elsewhere, hold))
            .collect(),
        left_heading: t.get_numbers("waiting-left", &[("count", number(left.len()))]),
        left: left.into_iter().map(|item| left_view(t, item)).collect(),
        queued_heading: t.get_numbers("waiting-queued", &[("count", number(queued.len()))]),
        queued: queued
            .into_iter()
            .map(|request| queued_view(t, &elsewhere, request))
            .collect(),
        groups: groups(t, &elsewhere, page),
    })
}

/// The patrons of the lists of the page, each once.
fn named(
    page: &WaitingPage,
    passed_on: &[PassedOnHold],
    queued: &[QueuedRequest],
) -> Vec<PatronId> {
    let mut named = page.patrons();
    let others = (passed_on.iter().map(|hold| hold.patron))
        .chain(queued.iter().map(|request| request.patron));
    for patron in others {
        if !named.contains(&patron) {
            named.push(patron);
        }
    }
    named
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

fn counts(t: &I18n, page: &WaitingPage) -> String {
    let [today, waiting, past, asked] = page.counts.map(number);
    t.get_numbers(
        "waiting-counts",
        &[
            ("today", today),
            ("waiting", waiting),
            ("past", past),
            ("asked", asked),
            ("total", number(page.total())),
        ],
    )
}

fn range(t: &I18n, page: &WaitingPage) -> Option<String> {
    let first = (page.page - 1) * ROWS_PER_PAGE + 1;
    (!page.rows.is_empty()).then(|| {
        t.get_numbers(
            "waiting-range",
            &[
                ("first", number(first)),
                ("last", number(first + page.rows.len() - 1)),
                ("total", number(page.total())),
            ],
        )
    })
}

/// The group's heading id, heading key and hint key.
const fn group_keys(group: WaitingGroup) -> (&'static str, &'static str, &'static str) {
    match group {
        WaitingGroup::DueToday => (
            "waiting-due-today",
            "waiting-due-today",
            "waiting-due-today-hint",
        ),
        WaitingGroup::Waiting => ("waiting-waiting", "waiting-waiting", "waiting-waiting-hint"),
        WaitingGroup::Past => ("waiting-past", "waiting-past", "waiting-past-hint"),
        WaitingGroup::AskedToCancel => ("waiting-asked", "waiting-asked", "waiting-asked-hint"),
    }
}

fn groups(t: &I18n, elsewhere: &Elsewhere, page: WaitingPage) -> Vec<WaitingGroupView> {
    let counts = page.counts;
    let mut views: Vec<WaitingGroupView> = Vec::new();
    let mut current = None;
    for row in page.rows {
        if current != Some(row.group) {
            current = Some(row.group);
            let (id, heading, hint) = group_keys(row.group);
            let count = WaitingGroup::ALL
                .iter()
                .zip(counts)
                .find_map(|(group, count)| (*group == row.group).then_some(count))
                .unwrap_or_default();
            views.push(WaitingGroupView {
                id,
                heading: t.get_numbers(heading, &[("count", number(count))]),
                hint: t.get(hint),
                rows: Vec::new(),
            });
        }
        if let Some(view) = views.last_mut() {
            view.rows.push(row_view(t, elsewhere, row.hold));
        }
    }
    views
}

fn day(t: &I18n, day: Option<Date>) -> String {
    day.map_or_else(|| t.get("waiting-unknown-day"), |day| shown(t, day))
}

fn row_view(t: &I18n, elsewhere: &Elsewhere, hold: WaitingHold) -> WaitingRowView {
    let (patron, patron_url) = elsewhere.person(
        hold.patron,
        full_name(&hold.surname, hold.first_name.as_deref()),
        patron_url(hold.patron.0),
    );
    WaitingRowView {
        hold: hold.hold.0,
        slip_url: crate::hold_slip::url(hold.hold.0),
        patron,
        patron_url,
        title: hold.title,
        barcode: hold.barcode.unwrap_or_else(|| "—".to_owned()),
        pickup: hold.pickup,
        since: day(t, hold.waiting_since),
        last_day: day(t, hold.last_day),
    }
}

fn passed_on_view(t: &I18n, elsewhere: &Elsewhere, hold: PassedOnHold) -> PassedOnView {
    let (patron, patron_url) = elsewhere.person(
        hold.patron,
        full_name(&hold.surname, hold.first_name.as_deref()),
        patron_url(hold.patron.0),
    );
    PassedOnView {
        slip_url: hold
            .send_to
            .is_none()
            .then(|| crate::hold_slip::url(hold.hold.0)),
        patron,
        patron_url,
        title: hold.title,
        barcode: hold.barcode.unwrap_or_else(|| "—".to_owned()),
        at: hold.at,
        next: hold.send_to.map_or_else(
            || t.get("waiting-passed-on-shelf"),
            |branch| t.get_with("waiting-passed-on-send", "branch", &branch),
        ),
        since: shown(t, hold.since),
    }
}

fn queued_view(t: &I18n, elsewhere: &Elsewhere, request: QueuedRequest) -> QueuedRequestView {
    let (patron, patron_url) = elsewhere.person(
        request.patron,
        full_name(&request.surname, request.first_name.as_deref()),
        patron_url(request.patron.0),
    );
    QueuedRequestView {
        hold: request.hold.0,
        patron,
        patron_url,
        title: request.title,
        pickup: request.pickup,
        priority: request.priority,
        asked_on: shown(t, request.asked_on),
    }
}

/// The holds on the patron's record.
fn patron_url(patron: i64) -> String {
    format!("/equipe/leitores/{patron}?secao=reservas#holds-title")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(biblioteca: Option<&str>, pagina: Option<&str>) -> WaitingParams {
        WaitingParams {
            biblioteca: biblioteca.map(str::to_owned),
            pagina: pagina.map(str::to_owned),
        }
    }

    #[test]
    fn an_empty_branch_is_every_branch_and_a_bad_one_is_refused() {
        assert_eq!(params(None, None).branch(), Ok(None));
        assert_eq!(params(Some(" "), None).branch(), Ok(None));
        assert_eq!(params(Some("3"), None).branch(), Ok(Some(BranchId(3))));
        assert!(params(Some("x"), None).branch().is_err());
    }

    #[test]
    fn the_page_starts_at_one_and_the_address_keeps_the_branch() {
        assert_eq!(params(None, None).page(), 1);
        assert_eq!(params(None, Some("0")).page(), 1);
        assert_eq!(params(None, Some("x")).page(), 1);
        assert_eq!(params(None, Some("3")).page(), 3);
        assert_eq!(page_url(None, 1), PATH);
        assert_eq!(page_url(None, 2), format!("{PATH}?pagina=2"));
        assert_eq!(
            page_url(Some(BranchId(4)), 2),
            format!("{PATH}?biblioteca=4&pagina=2")
        );
    }
}
