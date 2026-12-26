// SPDX-License-Identifier: GPL-3.0-or-later
//! What of a patron the library lets staff see: the contacts on the record and the reading
//! history of who keeps one (docs/specs/circulation/patrons.md, item 8a;
//! docs/specs/circulation/lgpd.md, item 55).

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::patron_account::{HistoryAsk, HistoryOrder, ReadLoan, ReadingHistoryPage};
use elzevir_app::patrons::{Patron, PatronCommand, ReadingHistory};
use elzevir_app::staff::Permission;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    HistoryOrderLink, I18n, StaffReadLoan, StaffReadingHistory, StaffReadings, StaffReadingsPage,
};

use crate::opac_reading_history::{HistoryParams, ask_of};
use crate::patron_login::no_store;
use crate::patrons::{failed, full_name, open, sees_patrons, shown};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// What the library chose that staff see of a patron.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sight {
    hides_contacts: bool,
    sees_history: bool,
}

impl Sight {
    /// The choices in force now, or 503 when they cannot be read.
    pub(crate) async fn read(state: &AppState) -> Result<Self, StatusCode> {
        let policy = crate::policy_in_force::read_staff(state).await?;
        Ok(Self {
            hides_contacts: policy.hide_patron_contacts().value,
            sees_history: policy.staff_see_history().value,
        })
    }

    /// Whether the record opens without the e-mail, the telephone and the address.
    pub(crate) const fn hides_contacts(self) -> bool {
        self.hides_contacts
    }

    /// The address of the reading history of `patron`, where the library shows it, the
    /// patron keeps one and `session` may see it.
    pub(crate) fn link(self, session: &ActiveSession, patron: &Patron) -> Option<String> {
        (self.sees_history
            && patron.fields.reading_history == ReadingHistory::Kept
            && may_see(session))
        .then(|| address(patron.id))
    }
}

/// Whether the page of reading histories opens for `session`.
pub(crate) fn sees_histories(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some() && state.accounts.is_some() && may_see(session)
}

/// Whether `session` sees the reading history of patrons who keep one. Koha:
/// `borrowers.view_checkout_history`.
fn may_see(session: &ActiveSession) -> bool {
    sees_patrons(session) && session.identity.can(Permission::PatronPrivacy)
}

/// The address of the reading history of `patron` for the staff.
fn address(patron: PatronId) -> String {
    format!("/equipe/leitores/{}/leituras", patron.0)
}

/// `GET /equipe/leitores/{id}/leituras`: the returned loans of a patron who keeps a reading
/// history, logged before they are read. Where the library does not show histories to the
/// staff, or the patron keeps none, the page says so and nothing is read.
///
/// Koha: `members/readingrec.pl`
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<HistoryParams>,
) -> Response {
    let (session, desk) = match open(&state, &headers, may_see) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let sight = match Sight::read(&state).await {
        Ok(sight) => sight,
        Err(status) => return status.into_response(),
    };
    let (actor, patron) = (session.identity.id, PatronId(id));
    let days = state.inner.config.reading_history_days;
    let ask = ask_of(&state, params);
    let asked = ask.clone();
    let read = tokio::task::spawn_blocking(move || {
        let Some(found) = desk.patron(patron)? else {
            return Ok(None);
        };
        let keeps = found.fields.reading_history == ReadingHistory::Kept;
        if !sight.sees_history || !keeps {
            return Ok(Some((found, None)));
        }
        // The opening is logged before the data leaves the server.
        desk.apply(actor, PatronCommand::ViewReadingHistory(patron))?;
        Ok(Some((found, Some(accounts.reading_history(patron, asked)))))
    })
    .await;
    let (found, history) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let (status, readings) = match history {
        Some(Err(_)) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Some(Ok(Some(history))) => (
            StatusCode::OK,
            StaffReadings::Kept(Box::new(view(t, &address(patron), &history, &ask))),
        ),
        // No consent when the page was read.
        Some(Ok(None)) => (StatusCode::OK, StaffReadings::NotKept),
        None if sight.sees_history => (StatusCode::OK, StaffReadings::NotKept),
        None => (StatusCode::FORBIDDEN, StaffReadings::Closed),
    };
    let mut response = render(&StaffReadingHistory {
        t,
        name: full_name(&found.fields.surname, found.fields.called()),
        cardnumber: found.fields.cardnumber.clone(),
        record: format!("/equipe/leitores/{id}"),
        address: address(patron),
        retention: days
            .map(|days| t.get_numbers("opac-history-retention", &[("days", u64::from(days))])),
        search: ask.search,
        readings,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    no_store(response)
}

/// The page `ask` names, as shown at `address`.
fn view(
    t: &I18n,
    address: &str,
    history: &ReadingHistoryPage,
    ask: &HistoryAsk,
) -> StaffReadingsPage {
    let number = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    let (pages, page) = (history.pages(), history.page);
    let count = if ask.search.is_some() {
        "opac-history-found"
    } else {
        "opac-history-count"
    };
    let search = ask.search.as_deref().map_or_else(String::new, |search| {
        format!("&busca={}", crate::staff_bar::query_value(search))
    });
    let url = |order: HistoryOrder, page: usize| {
        format!("{address}?ordem={}&pagina={page}{search}", order.code())
    };
    StaffReadingsPage {
        count: t.get_numbers(count, &[("count", number(history.total))]),
        page_text: t.get_numbers(
            "opac-history-page",
            &[("page", number(page)), ("pages", number(pages))],
        ),
        orders: [
            (HistoryOrder::Returned, "opac-history-order-date"),
            (HistoryOrder::Title, "opac-history-order-title"),
            (HistoryOrder::Author, "opac-history-order-author"),
        ]
        .into_iter()
        .map(|(order, key)| HistoryOrderLink {
            label: t.get(key),
            url: url(order, 1),
            current: order == ask.order,
        })
        .collect(),
        loans: history.loans.iter().map(|loan| line(t, loan)).collect(),
        previous: (page > 1).then(|| url(ask.order, page - 1)),
        next: (page < pages).then(|| url(ask.order, page + 1)),
    }
}

fn line(t: &I18n, loan: &ReadLoan) -> StaffReadLoan {
    StaffReadLoan {
        title: loan
            .title
            .clone()
            .unwrap_or_else(|| t.get("opac-history-untitled")),
        author: loan.author.clone(),
        issued: shown(t, loan.issued),
        returned: shown(t, loan.returned),
    }
}
