// SPDX-License-Identifier: GPL-3.0-or-later
//! The batches of subscriptions: the list, one batch and its undoing, and the names of what
//! a batch changes (docs/specs/serials/subscription-batches.md, items 10 to 15).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::catalog::{CatalogReader, CodeLists};
use elzevir_app::patron_batches::BatchId;
use elzevir_app::staff::Permission;
use elzevir_app::subscription_batches::{
    BatchRowState, ChangedSubscription, HeldBySubscription, ItemPlace, SubscriptionBatchRow,
    SubscriptionBatches, SubscriptionChange,
};
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionId, SubscriptionRefusal, SubscriptionsError,
};
use elzevir_app::vendors::{VendorId, VendorLine, Vendors};
use elzevir_web_templates::{
    I18n, Notice, StaffSubscriptionBatch, StaffSubscriptionBatches, SubscriptionBatchLine,
    SubscriptionBatchValue,
};
use jiff::Timestamp;

use super::subscriptions::{LIST, Ports, ports};
use crate::patron_batches::{PageQuery, UndoForm, about, around, count};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list's address.
pub(crate) const BATCHES: &str = "/equipe/periodicos/assinaturas/lotes";

/// Where a change is chosen, previewed and made; the expiry worklist sends its ticks here.
pub(super) const RENEW: &str = "/equipe/periodicos/assinaturas/lotes/nova";

/// The routes of the batches of subscriptions.
pub(crate) fn routes() -> Router<AppState> {
    use super::batch_change;
    Router::new()
        .route("/equipe/periodicos/assinaturas/lotes", get(list))
        .route(
            "/equipe/periodicos/assinaturas/lotes/nova",
            get(batch_change::choose).post(batch_change::change),
        )
        .route("/equipe/periodicos/assinaturas/lotes/{id}", get(batch))
        .route(
            "/equipe/periodicos/assinaturas/lotes/{id}/desfazer",
            post(undo),
        )
        .route(
            "/equipe/periodicos/assinaturas/lotes/{id}/cancelar",
            post(call_off),
        )
}

/// Whether the staff member may change many subscriptions at once: whoever edits or renews
/// them (item 4).
pub(crate) fn changes_many(state: &AppState, session: &ActiveSession) -> bool {
    state.subscription_batches.is_some()
        && (session.identity.can(Permission::EditSubscriptions)
            || session.identity.can(Permission::RenewSubscriptions))
}

/// Whether the session has the permission `change` asks for.
pub(super) fn may(session: &ActiveSession, change: SubscriptionChange) -> bool {
    session.identity.can(if change.renews() {
        Permission::RenewSubscriptions
    } else {
        Permission::EditSubscriptions
    })
}

/// The session and the ports, for who changes many subscriptions.
pub(super) struct Opened {
    pub(super) session: ActiveSession,
    pub(super) ports: Ports,
    batches: Arc<dyn SubscriptionBatches>,
}

pub(super) fn opened(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let (Some(ports), Some(batches)) = (ports(state), state.subscription_batches.clone()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !changes_many(state, &session) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(Opened {
        session,
        ports,
        batches,
    })
}

/// The answer to a reading or a writing that failed.
pub(super) fn failed(error: &SubscriptionsError) -> Response {
    match error {
        SubscriptionsError::Refused(
            SubscriptionRefusal::Unknown | SubscriptionRefusal::UnknownBatch,
        ) => StatusCode::NOT_FOUND.into_response(),
        SubscriptionsError::Refused(_) => StatusCode::CONFLICT.into_response(),
        SubscriptionsError::Busy | SubscriptionsError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// Runs a reading of the store away from the async threads.
pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SubscriptionsError> + Send + 'static,
) -> Result<T, Response> {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(error)) => Err(failed(&error)),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The names of what a batch changes: the vendors, and the branches with their places.
pub(super) struct Names {
    pub(super) codes: CodeLists,
    pub(super) vendors: Vec<VendorLine>,
}

impl Names {
    pub(super) fn read(
        catalog: &dyn CatalogReader,
        vendors: Option<&dyn Vendors>,
    ) -> Result<Self, SubscriptionsError> {
        let unavailable = |error: String| SubscriptionsError::Unavailable(error);
        Ok(Self {
            codes: catalog
                .codes()
                .map_err(|error| unavailable(error.to_string()))?,
            // A server without the vendor registry offers no vendor.
            vendors: match vendors {
                Some(port) => port
                    .vendors()
                    .map_err(|error| unavailable(error.to_string()))?,
                None => Vec::new(),
            },
        })
    }

    fn vendor(&self, t: &I18n, id: VendorId) -> String {
        self.vendors
            .iter()
            .find(|vendor| vendor.id == id)
            .map_or_else(
                || t.get("subscription-batch-vendor-gone"),
                |vendor| vendor.name.clone(),
            )
    }

    pub(super) fn vendor_or_none(&self, t: &I18n, id: Option<VendorId>) -> String {
        id.map_or_else(
            || t.get("subscription-batch-no-vendor"),
            |id| self.vendor(t, id),
        )
    }

    /// The branch, with the shelving place and the collection when there are.
    fn place(&self, t: &I18n, place: ItemPlace) -> String {
        let gone = || t.get("subscription-batch-place-gone");
        let codes = &self.codes;
        let branch = codes.branches.iter().find(|row| row.id == place.branch);
        let mut parts = vec![branch.map_or_else(gone, |row| row.name.clone())];
        if let Some(id) = place.sublocation {
            let found = codes.locations.iter().find(|row| row.id == id);
            parts.push(found.map_or_else(gone, |row| row.name.clone()));
        }
        if let Some(id) = place.collection {
            let found = codes.collections.iter().find(|row| row.id == id);
            parts.push(found.map_or_else(gone, |row| row.name.clone()));
        }
        parts.join(" · ")
    }

    /// A value before or after, as shown.
    pub(super) fn held(&self, t: &I18n, held: HeldBySubscription) -> String {
        match held {
            HeldBySubscription::Vendor(vendor) => self.vendor_or_none(t, vendor),
            HeldBySubscription::Place(place) => self.place(t, place),
            HeldBySubscription::Term(term) => {
                let start = shown(t, term.start);
                match term.end_date {
                    Some(end) => t.get_texts(
                        "subscription-batch-term",
                        &[("start", &start), ("end", &shown(t, end))],
                    ),
                    None => t.get_with("subscription-batch-term-open", "start", &start),
                }
            }
        }
    }

    /// What a batch changes, in words.
    fn change(&self, t: &I18n, change: SubscriptionChange) -> String {
        match change {
            SubscriptionChange::Renew => t.get("subscription-batch-change-renew"),
            SubscriptionChange::Vendor(vendor) => t.get_with(
                "subscription-batch-change-vendor",
                "vendor",
                &self.vendor(t, vendor),
            ),
            SubscriptionChange::Place(place) => t.get_with(
                "subscription-batch-change-place",
                "place",
                &self.place(t, place),
            ),
        }
    }
}

/// Reads the names, and what `work` reads beside them.
async fn with_names<T: Send + 'static>(
    state: &AppState,
    opened: &Opened,
    work: impl FnOnce(&dyn SubscriptionBatches) -> Result<T, SubscriptionsError> + Send + 'static,
) -> Result<(Names, T), Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let vendors = state.vendors.clone();
    let batches = Arc::clone(&opened.batches);
    blocking(move || {
        let done = work(&*batches)?;
        Ok((Names::read(&*catalog, vendors.as_deref())?, done))
    })
    .await
}

/// What came of a batch, before any undoing (items 10 and 16 to 19).
fn outcome(t: &I18n, row: &SubscriptionBatchRow) -> String {
    let changed = t.get_numbers("subscription-batch-changed", &[("count", row.changed)]);
    let Some(plan) = &row.plan else {
        return changed;
    };
    let day = shown(t, plan.on);
    if row.waits {
        let waiting = [("count", count(plan.waiting.len()))];
        let waiting = t.get_numbers("subscription-batch-waiting-count", &waiting);
        return t.get_texts(
            "subscription-batch-waiting",
            &[("waiting", &waiting), ("day", &day)],
        );
    }
    let what = match plan.stopped {
        Some(why) => t.get(why.message_key()),
        None => changed,
    };
    t.get_texts(
        "subscription-batch-planned",
        &[("day", &day), ("what", &what)],
    )
}

fn line(state: &AppState, names: &Names, row: &SubscriptionBatchRow) -> SubscriptionBatchLine {
    let t = &state.inner.i18n;
    let changed = outcome(t, row);
    // Undone while it waited: it was called off.
    let called_off = (row.plan.as_ref())
        .filter(|plan| !plan.waiting.is_empty())
        .map(|plan| shown(t, plan.on));
    SubscriptionBatchLine {
        id: row.id.0,
        change: names.change(t, row.change),
        about: about(state, row.at, row.author.as_ref()),
        state: match (&row.undone, called_off) {
            (Some((at, who)), Some(day)) => t.get_texts(
                "subscription-batch-called-off",
                &[("about", &about(state, *at, who.as_ref())), ("day", &day)],
            ),
            (Some((at, who)), None) => t.get_texts(
                "subscription-batch-undone",
                &[
                    ("changed", &changed),
                    ("about", &about(state, *at, who.as_ref())),
                ],
            ),
            (None, _) => changed,
        },
    }
}

/// `GET /equipe/periodicos/assinaturas/lotes` (item 10).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let page = query.page();
    let read = with_names(&state, &opened, move |batches| {
        batches.subscription_batches(page)
    });
    let (names, (rows, total)) = match read.await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let (previous, next) = around(BATCHES, page, total);
    render(&StaffSubscriptionBatches {
        t,
        total: t.get_numbers("subscription-batches-found", &[("count", count(total))]),
        rows: rows.iter().map(|row| line(&state, &names, row)).collect(),
        previous,
        next,
    })
}

/// `GET /equipe/periodicos/assinaturas/lotes/{id}` (item 10).
async fn batch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<PageQuery>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let notice = match query.feito {
        Some(1) => Some("subscription-batch-done"),
        Some(2) => Some("subscription-batch-undone-now"),
        Some(3) => Some("subscription-batch-planned-now"),
        Some(4) => Some("subscription-batch-called-off-now"),
        _ => None,
    }
    .map(|key| Notice {
        refused: false,
        text: state.inner.i18n.get(key),
    });
    batch_page(&state, &opened, BatchId(id), notice, StatusCode::OK).await
}

fn changed_row(t: &I18n, names: &Names, row: ChangedSubscription) -> SubscriptionBatchValue {
    SubscriptionBatchValue {
        url: format!("{LIST}/{}", row.id.0),
        title: row.title,
        before: names.held(t, row.before),
        after: names.held(t, row.after),
        since: match row.state {
            BatchRowState::Changed => None,
            BatchRowState::GivenBack => Some(t.get("subscription-batch-given-back")),
            BatchRowState::ChangedSince(now) => {
                Some(t.get_with("subscription-batch-now", "value", &names.held(t, now)))
            }
        },
    }
}

async fn batch_page(
    state: &AppState,
    opened: &Opened,
    id: BatchId,
    notice: Option<Notice>,
    status: StatusCode,
) -> Response {
    let read = with_names(state, opened, move |batches| batches.subscription_batch(id));
    let (names, found) = match read.await {
        Ok((names, Some(found))) => (names, found),
        Ok((_, None)) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let standing = |wanted: fn(&BatchRowState) -> bool| {
        count(found.rows.iter().filter(|row| wanted(&row.state)).count())
    };
    let holding = standing(|state| *state == BatchRowState::Changed);
    let since = standing(|state| matches!(state, BatchRowState::ChangedSince(_)));
    let undone = found.batch.undone.is_some();
    let offers = !undone && holding > 0 && may(&opened.session, found.batch.change);
    let key = if undone {
        "subscription-batch-kept"
    } else {
        "subscription-batch-changed-since"
    };
    let waits = found.batch.waits;
    let plan = found.batch.plan.as_ref();
    let title = |id: &SubscriptionId| {
        let gone = || t.get_with("subscription-batch-gone", "number", &id.0.to_string());
        found.titles.get(id).cloned().unwrap_or_else(gone)
    };
    let mut waiting: Vec<_> = (plan.iter().flat_map(|plan| &plan.waiting))
        .map(|one| (format!("{LIST}/{}", one.id.0), title(&one.id)))
        .collect();
    waiting.sort_by_cached_key(|(_, title)| elzevir_domain::names::plain(title));
    let left = (plan.iter().flat_map(|plan| &plan.left))
        .map(|(id, why)| {
            let reason = t.get(why.message_key());
            t.get_texts(
                "expiry-skipped-line",
                &[("title", &title(id)), ("reason", &reason)],
            )
        })
        .collect();
    let mut response = render(&StaffSubscriptionBatch {
        t,
        call_off: waits && may(&opened.session, found.batch.change),
        waiting,
        left,
        csrf: &opened.session.csrf,
        batch: line(state, &names, &found.batch),
        notice,
        changed_since: (since > 0).then(|| t.get_numbers(key, &[("count", since)])),
        to_undo: offers.then_some(holding),
        rows: found
            .rows
            .into_iter()
            .map(|row| changed_row(t, &names, row))
            .collect(),
    });
    *response.status_mut() = status;
    response
}

/// `POST /equipe/periodicos/assinaturas/lotes/{id}/desfazer` (items 13 to 15).
async fn undo(
    state: State<AppState>,
    headers: HeaderMap,
    id: Path<i64>,
    form: Form<UndoForm>,
) -> Response {
    take_back(state, headers, id, form, |batch, renewal| {
        let at = Timestamp::now();
        (SubscriptionCommand::UndoSeveral { batch, renewal, at }, 2)
    })
    .await
}

/// `POST /equipe/periodicos/assinaturas/lotes/{id}/cancelar` (item 17).
async fn call_off(
    state: State<AppState>,
    headers: HeaderMap,
    id: Path<i64>,
    form: Form<UndoForm>,
) -> Response {
    take_back(state, headers, id, form, |batch, renewal| {
        let at = Timestamp::now();
        (
            SubscriptionCommand::CallOffSeveral { batch, renewal, at },
            4,
        )
    })
    .await
}

/// Undoes a batch or calls it off, by the command `asked` gives with the number of its notice.
async fn take_back(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<UndoForm>,
    asked: impl FnOnce(BatchId, bool) -> (SubscriptionCommand, u8),
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let batch = BatchId(id);
    let batches = Arc::clone(&opened.batches);
    let change = match blocking(move || batches.subscription_batch(batch)).await {
        Ok(Some(found)) => found.batch.change,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    if !may(&opened.session, change) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (command, notice) = asked(batch, change.renews());
    let subscriptions = Arc::clone(&opened.ports.subscriptions);
    let actor = opened.session.identity.id;
    match tokio::task::spawn_blocking(move || subscriptions.change(actor, command)).await {
        Ok(Ok(_)) => Redirect::to(&format!("{BATCHES}/{id}?feito={notice}")).into_response(),
        // Someone else did it first (edge cases 7 and 9).
        Ok(Err(SubscriptionsError::Refused(
            refusal @ (SubscriptionRefusal::BatchUndone | SubscriptionRefusal::BatchNotWaiting),
        ))) => {
            let notice = Notice {
                refused: true,
                text: state.inner.i18n.get(refusal.message_key()),
            };
            batch_page(&state, &opened, batch, Some(notice), StatusCode::CONFLICT).await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The addresses of a list with these filters: the change of what it found, and the batches
/// made, for who may use them (items 1 and 10).
pub(super) fn links(
    state: &AppState,
    session: &ActiveSession,
    query: &str,
) -> (Option<String>, Option<&'static str>) {
    if changes_many(state, session) {
        (Some(format!("{BATCHES}/nova?{query}")), Some(BATCHES))
    } else {
        (None, None)
    }
}
