// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/filas`: the titles with holds in their queue; and
//! `/equipe/circulacao/filas/{instance}`: the queue of one of them, where a hold gets
//! another position (docs/specs/circulation/holds.md, items 52 to 60).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::hold_queue::{
    MAX_REASON_CHARS, PageOf, ROWS_PER_PAGE, TitleHold, TitleOrder, TitleQueue, VolumeWanted,
    titles_page,
};
use elzevir_app::holds::Suspension;
use elzevir_app::patrons::{PatronCommand, PatronDesk, PatronDeskError};
use elzevir_app::purchase_suggestions::Suggestion;
use elzevir_app::recalls::RowRecall;
use elzevir_app::staff::Permission;
use elzevir_app::suggestion_catalog::in_progress;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::hold::{Found, HoldId};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    DeskOption, I18n, MoveForm, Notice, QueuePurchase, QueueRowView, QueueSuggestion,
    QueuedTitleView, QueuesShown, StaffHoldQueue, StaffHoldQueues,
};
use serde::Deserialize;

use crate::circulation::unavailable;
use crate::opac_suggestions::status_key;
use crate::patron_sight::{Elsewhere, split};
use crate::patrons::{failed, full_name, shown};
use crate::session::ActiveSession;
use crate::waiting_holds::sees_waiting_holds;
use crate::{AppState, render};

mod change;

/// The address of the titles with a queue.
const PATH: &str = "/equipe/circulacao/filas";

/// The address of the queue of `instance`.
pub(crate) fn url(instance: i64) -> String {
    format!("{PATH}/{instance}")
}

/// The routes of the two pages.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PATH, get(titles)).route(
        "/equipe/circulacao/filas/{instance}",
        get(queue).post(change::move_hold),
    )
}

/// The page asked for, from 1.
fn page_number(text: Option<&str>) -> usize {
    text.and_then(|page| page.trim().parse().ok())
        .unwrap_or(1)
        .max(1)
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// "1 to 50 of 120", as the message `key` says it, when there is any row.
fn range<T>(t: &I18n, key: &str, page: &PageOf<T>) -> Option<String> {
    let first = (page.page - 1) * ROWS_PER_PAGE + 1;
    (!page.rows.is_empty()).then(|| {
        t.get_numbers(
            key,
            &[
                ("first", number(first)),
                ("last", number(first + page.rows.len() - 1)),
                ("total", number(page.total)),
            ],
        )
    })
}

/// Query string of the titles: their order, whether only the long queues, and the page.
#[derive(Deserialize)]
pub(crate) struct TitlesParams {
    ordem: Option<String>,
    longas: Option<String>,
    pagina: Option<String>,
}

/// The orders, with their name in the address and the message that offers them.
const ORDERS: [(TitleOrder, &str, &str); 3] = [
    (TitleOrder::Longest, "fila", "queues-order-longest"),
    (TitleOrder::PerCopy, "exemplar", "queues-order-per-copy"),
    (TitleOrder::Oldest, "espera", "queues-order-oldest"),
];

/// The address of `page` of the titles in the order named `order`, or of the long queues
/// alone.
fn titles_url(order: &str, only_long: bool, page: usize) -> String {
    let long = if only_long { "&longas=1" } else { "" };
    if page > 1 {
        format!("{PATH}?ordem={order}{long}&pagina={page}")
    } else {
        format!("{PATH}?ordem={order}{long}")
    }
}

/// `GET /equipe/circulacao/filas`: every title with holds in its queue. It names no
/// patron.
///
/// Koha: `circ/reserveratios.pl`
pub(crate) async fn titles(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<TitlesParams>,
) -> Response {
    if let Err(response) = crate::patrons::open(&state, &headers, sees_waiting_holds) {
        return *response;
    }
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let asked = params.ordem.as_deref().unwrap_or("fila");
    let Some((order, name, _)) = ORDERS.into_iter().find(|(_, name, _)| *name == asked) else {
        return (StatusCode::BAD_REQUEST, "unknown order").into_response();
    };
    let wanted = page_number(params.pagina.as_deref());
    let only_long = params.longas.as_deref() == Some("1");
    let read = tokio::task::spawn_blocking(move || {
        loans.queued_titles().map(|read| {
            let (long, long_past) = (read.long(), read.long_past);
            let page = titles_page(read.kept(only_long), order, wanted);
            (page, long, long_past)
        })
    })
    .await;
    let Ok(Ok((page, long, long_past))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    // A page past the end goes to the last one, as the other lists do.
    if page.page < wanted {
        return Redirect::to(&titles_url(name, only_long, page.page)).into_response();
    }
    let t = &state.inner.i18n;
    render(&StaffHoldQueues {
        t,
        summary: t.get_numbers(
            if only_long {
                "queues-long-summary"
            } else {
                "queues-summary"
            },
            &[
                ("count", number(page.total)),
                ("limit", u64::from(long_past.get())),
            ],
        ),
        long: (only_long || long > 0).then(|| QueuesShown {
            url: titles_url(name, !only_long, 1),
            text: if only_long {
                t.get("queues-show-all")
            } else {
                t.get_numbers(
                    "queues-show-long",
                    &[
                        ("count", number(long)),
                        ("limit", u64::from(long_past.get())),
                    ],
                )
            },
        }),
        range: range(t, "queues-range", &page),
        orders: ORDERS
            .into_iter()
            .map(|(_, other, label)| (titles_url(other, only_long, 1), t.get(label), other == name))
            .collect(),
        previous_url: (page.page > 1).then(|| titles_url(name, only_long, page.page - 1)),
        next_url: (page.page < page.pages).then(|| titles_url(name, only_long, page.page + 1)),
        rows: page
            .rows
            .into_iter()
            .map(|title| QueuedTitleView {
                to_buy: title.to_buy(long_past),
                url: url(title.instance.0),
                title: title.title,
                author: title.author,
                queued: title.queued,
                copies: title.copies,
                oldest: shown(t, title.oldest),
            })
            .collect(),
    })
}

/// Query string of a queue: the pickup branch and the page.
#[derive(Deserialize)]
pub(crate) struct QueueParams {
    retirada: Option<String>,
    pagina: Option<String>,
}

/// A pickup branch: an empty field is every branch, a bad one is refused.
fn branch(text: Option<&str>) -> Result<Option<BranchId>, std::num::ParseIntError> {
    match text.map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) => text.parse().map(|id| Some(BranchId(id))),
    }
}

/// `GET /equipe/circulacao/filas/{instance}`.
///
/// Koha: `reserve/request.pl`
pub(crate) async fn queue(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(instance): Path<i64>,
    Query(params): Query<QueueParams>,
) -> Response {
    let (session, patrons) = match crate::patrons::open(&state, &headers, sees_waiting_holds) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(pickup) = branch(params.retirada.as_deref()) else {
        return (StatusCode::BAD_REQUEST, "bad branch").into_response();
    };
    let place = Place {
        instance: InstanceId(instance),
        pickup,
        page: page_number(params.pagina.as_deref()),
    };
    show(&state, &session, patrons, place, Answer::default()).await
}

/// The part of a queue on the screen.
#[derive(Clone, Copy)]
struct Place {
    instance: InstanceId,
    pickup: Option<BranchId>,
    page: usize,
}

impl Place {
    fn url(self, page: usize) -> String {
        let base = url(self.instance.0);
        match (self.pickup, page > 1) {
            (None, false) => base,
            (None, true) => format!("{base}?pagina={page}"),
            (Some(pickup), false) => format!("{base}?retirada={}", pickup.0),
            (Some(pickup), true) => format!("{base}?retirada={}&pagina={page}", pickup.0),
        }
    }
}

/// What the page shows of the move just asked for.
#[derive(Default)]
struct Answer {
    notice: Option<Notice>,
    /// The hold chosen: the page is the one that has it, and the focus goes to it.
    hold: Option<HoldId>,
    /// What was typed, given back when the move was refused.
    position: String,
    reason: String,
}

/// What the page read: the queue, the page of it shown, and the purchase suggestion in
/// progress for the title, for who works them, and the patrons the operator does not see, with
/// the recalls of the queue.
type Read = (
    TitleQueue,
    PageOf<TitleHold>,
    Option<Suggestion>,
    (BTreeMap<PatronId, BranchId>, Recalls),
);

/// The holds that asked, or may ask, for a loan to be returned sooner.
type Recalls = BTreeMap<HoldId, RowRecall>;

/// The queue at `place`, under the answer to a move.
async fn show(
    state: &AppState,
    session: &ActiveSession,
    patrons: Arc<dyn PatronDesk>,
    place: Place,
    answer: Answer,
) -> Response {
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let actor = session.identity.id;
    let recalls = crate::recalls::recalls(state, session);
    let today = crate::circulation::now(state).date();
    let chosen = answer.hold;
    let buys = crate::staff_bar::works_suggestions(state, session);
    let suggestions = state.suggestions.clone().filter(|_| buys);
    let read = tokio::task::spawn_blocking(move || {
        let Some(queue) = loans.title_queue(place.instance).map_err(unavailable)? else {
            return Ok(None);
        };
        let wanted = chosen
            .and_then(|hold| queue.page_with(place.pickup, hold))
            .unwrap_or(place.page);
        let page = queue.page(place.pickup, wanted);
        let mut named: Vec<PatronId> = queue
            .set_aside
            .iter()
            .chain(&page.rows)
            .map(|hold| hold.patron)
            .collect();
        named.sort_unstable();
        named.dedup();
        let (named, elsewhere) = split(&*patrons, actor, named)?;
        if !named.is_empty() {
            // The opening is logged before the names leave the server (item 59).
            patrons.apply(
                actor,
                PatronCommand::ViewHoldQueue {
                    instance: place.instance,
                    patrons: named,
                },
            )?;
        }
        let made = suggestions
            .map(|port| port.of_instance(place.instance))
            .transpose()
            .map_err(|error| PatronDeskError::Unavailable(error.to_string()))?
            .and_then(|made| in_progress(&made).cloned());
        let asked = if recalls {
            loans.queue_recalls(place.instance, today)
        } else {
            Ok(BTreeMap::new())
        };
        let asked = asked.map_err(unavailable)?;
        Ok::<Option<Read>, PatronDeskError>(Some((queue, page, made, (elsewhere, asked))))
    })
    .await;
    let (queue, page, made, (elsewhere, asked)) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return (StatusCode::NOT_FOUND, "no such title").into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    if chosen.is_none() && answer.notice.is_none() && page.page < place.page {
        return Redirect::to(&place.url(page.page)).into_response();
    }
    let t = &state.inner.i18n;
    let elsewhere = Elsewhere::said(state, elsewhere).await;
    let purchase = purchase(t, &queue, buys.then_some((place.instance, made)));
    render(&view(
        t,
        session,
        place,
        answer,
        (queue, page, &elsewhere),
        (purchase, &asked),
    ))
}

/// What the page says about buying more Items (item 61); `buys` has the title, and the
/// suggestion in progress for it, when the operator works the purchase suggestions.
fn purchase(
    t: &I18n,
    queue: &TitleQueue,
    buys: Option<(InstanceId, Option<Suggestion>)>,
) -> Option<QueuePurchase> {
    let long = queue.to_buy().map(|more| {
        t.get_numbers(
            "queue-long",
            &[
                ("copies", u64::from(queue.in_circulation())),
                ("limit", u64::from(queue.long_past.get())),
                ("more", u64::from(more)),
            ],
        )
    });
    let (made, suggest_url) = match buys {
        None => (None, None),
        Some((_, Some(made))) => (
            Some(QueueSuggestion {
                url: format!("/equipe/aquisicao/sugestoes/{}", made.id.0),
                text: t.get_texts(
                    "queue-suggested",
                    &[
                        ("date", &shown(t, made.suggested_on)),
                        ("status", &t.get(status_key(made.status))),
                    ],
                ),
            }),
            None,
        ),
        Some((instance, None)) => (
            None,
            (!queue.queue.is_empty())
                .then(|| format!("/equipe/aquisicao/sugestoes/nova?fila={}", instance.0)),
        ),
    };
    (long.is_some() || made.is_some() || suggest_url.is_some()).then_some(QueuePurchase {
        long,
        made,
        suggest_url,
    })
}

/// The page, in the words of the screen.
fn view<'a>(
    t: &'a I18n,
    session: &'a ActiveSession,
    place: Place,
    answer: Answer,
    (queue, page, elsewhere): (TitleQueue, PageOf<TitleHold>, &Elsewhere),
    (purchase, asked): (Option<QueuePurchase>, &Recalls),
) -> StaffHoldQueue<'a> {
    let may_move = session.identity.can(Permission::ReorderHolds);
    let copies = u64::from(queue.in_circulation());
    let queued = number(queue.queue.len());
    let chosen = answer.hold;
    StaffHoldQueue {
        t,
        csrf: &session.csrf,
        address: url(place.instance.0),
        back_url: PATH,
        summary: t.get_numbers("queue-summary", &[("holds", queued), ("copies", copies)]),
        range: range(t, "queue-range", &page),
        pickup: place.pickup.map(|pickup| pickup.0),
        page: page.page,
        previous_url: (page.page > 1).then(|| place.url(page.page - 1)),
        next_url: (page.page < page.pages).then(|| place.url(page.page + 1)),
        pickups: pickups(&queue, place.pickup),
        read_only: (!may_move).then(|| {
            t.get_with(
                "queue-read-only",
                "permission",
                &t.get(&format!(
                    "staff-permission-{}",
                    Permission::ReorderHolds.as_str()
                )),
            )
        }),
        move_form: (may_move && queue.queue.len() > 1 && !page.rows.is_empty()).then_some(
            MoveForm {
                last: queue.queue.len(),
                position: answer.position,
                reason: answer.reason,
                longest_reason: MAX_REASON_CHARS,
            },
        ),
        notice: answer.notice,
        purchase,
        set_aside: queue
            .set_aside
            .iter()
            .map(|hold| row(t, elsewhere, hold, (false, None)))
            .collect(),
        rows: page
            .rows
            .iter()
            .map(|hold| {
                row(
                    t,
                    elsewhere,
                    hold,
                    (chosen == Some(hold.hold), asked.get(&hold.hold)),
                )
            })
            .collect(),
        title: queue.title,
        author: queue.author,
        copies: queue
            .copies
            .into_iter()
            .map(|at| (at.branch, at.on_shelf, at.out, at.out_of_circulation))
            .collect(),
    }
}

/// The pickup branches of the queue, when there is a choice to make among them.
fn pickups(queue: &TitleQueue, chosen: Option<BranchId>) -> Vec<DeskOption> {
    let mut branches: Vec<(&str, BranchId)> = queue
        .queue
        .iter()
        .map(|hold| (hold.pickup.as_str(), hold.pickup_id))
        .collect();
    branches.sort_unstable();
    branches.dedup();
    if branches.len() < 2 && chosen.is_none() {
        return Vec::new();
    }
    branches
        .into_iter()
        .map(|(name, id)| DeskOption {
            id: id.0,
            selected: Some(id) == chosen,
            name: name.to_owned(),
        })
        .collect()
}

/// The volume the hold asks for, and whether the title has it no more.
fn wanted_volume(t: &I18n, wanted: Option<&VolumeWanted>) -> String {
    wanted.map_or_else(String::new, |wanted| {
        let key = if wanted.gone {
            "queue-volume-gone"
        } else {
            "queue-volume"
        };
        t.get_with(key, "volume", &wanted.volume)
    })
}

fn row(
    t: &I18n,
    elsewhere: &Elsewhere,
    hold: &TitleHold,
    (chosen, asked): (bool, Option<&RowRecall>),
) -> QueueRowView {
    let (patron, patron_url) = elsewhere.person(
        hold.patron,
        full_name(&hold.surname, hold.first_name.as_deref()),
        format!(
            "/equipe/leitores/{}?secao=reservas#holds-title",
            hold.patron.0
        ),
    );
    QueueRowView {
        hold: hold.hold.0,
        position: hold.position,
        chosen,
        patron,
        patron_url,
        placed_on: shown(t, hold.placed_on),
        pickup: hold.pickup.clone(),
        wants: match (&hold.barcode, hold.one_item) {
            (_, false) if hold.volume.is_some() => wanted_volume(t, hold.volume.as_ref()),
            (Some(barcode), true) => t.get_with("queue-one-item", "barcode", barcode),
            (None, true) => t.get("queue-one-item-unmarked"),
            (_, false) => t.get("queue-any-item"),
        },
        state: match (hold.found, hold.suspended) {
            (Some(Found::Waiting), _) => t.get("queue-waiting"),
            (Some(Found::InTransit), _) => t.get("queue-in-transit"),
            (None, Some(Suspension::Until(day))) => {
                t.get_with("queue-suspended-until", "date", &shown(t, day))
            }
            (None, Some(Suspension::Indefinite)) => t.get("queue-suspended"),
            (None, None) => t.get("queue-queued"),
        },
        barcode: hold.barcode.clone(),
        recall: asked.map(|asked| recall(t, hold.hold, asked)),
        history_url: elsewhere.words(hold.patron).is_none().then(|| {
            format!(
                "/equipe/leitores/{}/reservas/{}/historico",
                hold.patron.0, hold.hold.0
            )
        }),
    }
}

/// The way to the recall of a hold: asked for already, or that may be asked for now
/// (docs/specs/circulation/recall.md, items 19 and 20).
fn recall(t: &I18n, hold: HoldId, asked: &RowRecall) -> (String, String) {
    let text = match asked {
        RowRecall::Offered => t.get("recall-ask-link"),
        RowRecall::Asked(due) => t.get_with(
            "recall-asked-link",
            "date",
            &crate::circulation::due_text(t, due),
        ),
    };
    (crate::recalls::address(hold), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_addresses_keep_the_order_the_branch_and_the_page() {
        assert_eq!(titles_url("fila", false, 1), format!("{PATH}?ordem=fila"));
        assert_eq!(
            titles_url("fila", false, 2),
            format!("{PATH}?ordem=fila&pagina=2")
        );
        assert_eq!(
            titles_url("espera", false, 1),
            format!("{PATH}?ordem=espera")
        );
        assert_eq!(
            titles_url("espera", false, 3),
            format!("{PATH}?ordem=espera&pagina=3")
        );
        assert_eq!(
            titles_url("fila", true, 2),
            format!("{PATH}?ordem=fila&longas=1&pagina=2")
        );
        let place = |pickup| Place {
            instance: InstanceId(7),
            pickup,
            page: 1,
        };
        assert_eq!(place(None).url(1), format!("{PATH}/7"));
        assert_eq!(place(None).url(2), format!("{PATH}/7?pagina=2"));
        assert_eq!(
            place(Some(BranchId(4))).url(2),
            format!("{PATH}/7?retirada=4&pagina=2")
        );
    }

    #[test]
    fn an_empty_branch_is_every_branch_and_a_bad_page_is_the_first() {
        assert_eq!(branch(Some(" ")), Ok(None));
        assert_eq!(branch(Some("3")), Ok(Some(BranchId(3))));
        assert!(branch(Some("x")).is_err());
        assert_eq!(page_number(None), 1);
        assert_eq!(page_number(Some("0")), 1);
        assert_eq!(page_number(Some("x")), 1);
        assert_eq!(page_number(Some("3")), 3);
    }
}
