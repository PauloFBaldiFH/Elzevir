// SPDX-License-Identifier: GPL-3.0-or-later
//! The expiry worklist: open subscriptions that end before a date, renewed one by one or
//! several at once (docs/specs/serials/renewal-and-expiry.md, items 9 and 18).

use std::collections::HashMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::CatalogReader;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::subscription_expiry::renewal_of_several;
use elzevir_app::subscription_search::{Ending, MAX_WORDS_CHARS, SubscriptionQuery};
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionId, SubscriptionLine, SubscriptionRefusal, SubscriptionsError,
};
use elzevir_app::suggestion_catalog::renewal_suggestion;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::serial::frequency::FrequencyRule;
use elzevir_web_templates::{ContentChoice, ExpiryRow, I18n, PendingChip, StaffExpiryWorklist};
use jiff::civil::Date;
use serde::Deserialize;

use super::patterns::today;
use super::renewal::renew_url;
use super::subscriptions::{LIST, Ports, ports};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The worklist's address.
pub(crate) const WORKLIST: &str = "/equipe/periodicos/vencimentos";

/// The most subscriptions the worklist shows at once.
const MAX_ROWS: usize = 500;

/// The most subscriptions renewed by one "Renew selected".
const MAX_TICKS: usize = MAX_ROWS;

/// Whether the staff member may open the worklist (items 14 and 18).
pub(crate) fn checks_expiry(state: &AppState, session: &ActiveSession) -> bool {
    state.subscriptions.is_some() && session.identity.can(Permission::CheckExpiry)
}

/// The worklist's form, as the address or the posted form carries it (item 18).
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct WorklistParams {
    ate: Option<String>,
    busca: Option<String>,
    biblioteca: Option<String>,
    vencidas: Option<String>,
}

/// How far ahead the staff home counts subscriptions about to end (item 19).
const HOME_DAYS: i64 = 30;

/// The count of open subscriptions whose end date is in the next 30 days or already
/// past, on the Serials card of the staff home, for holders of "check expiry"; none when
/// it is zero or cannot be counted, since the home works without it (item 19).
pub(crate) async fn home_chip(state: &AppState, session: &ActiveSession) -> Option<PendingChip> {
    if !checks_expiry(state, session) {
        return None;
    }
    let (count, href) = expiring(state).await?;
    Some(PendingChip {
        module: "module-serials",
        text: state
            .inner
            .i18n
            .get_numbers("home-pending-expiring", &[("count", count)]),
        href: Some(href),
    })
}

/// The open subscriptions ending in the next 30 days or already past, and the worklist's
/// address that lists exactly them (item 19); `None` when there is none or they cannot be
/// counted. The staff home and the Serials hub page show the same count (interface §22
/// item 19).
pub(crate) async fn expiring(state: &AppState) -> Option<(u64, String)> {
    let index = state.subscription_index.clone()?;
    let today = today(state);
    // "Before" the day after the last one counted.
    let before = today
        .checked_add(jiff::Span::new().days(HOME_DAYS + 1))
        .ok()?;
    let count = tokio::task::spawn_blocking(move || {
        let query = SubscriptionQuery {
            words: "",
            branch: None,
            vendor: None,
            state: None,
            ending: Some(Ending {
                before,
                expired_too: true,
            }),
            today,
        };
        index.search(&query, 0, 0).map(|found| found.total)
    })
    .await
    .ok()?
    .ok()?;
    let count = u64::try_from(count).ok().filter(|count| *count > 0)?;
    Some((count, format!("{WORKLIST}?ate={before}&vencidas=1")))
}

/// What the form asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    /// "Expiring before", as typed.
    typed: String,
    before: Option<Date>,
    search: String,
    branch: Option<BranchId>,
    expired_too: bool,
}

impl Asked {
    fn read(params: &WorklistParams) -> Self {
        let typed = params.ate.as_deref().unwrap_or_default().trim().to_owned();
        let search: String = params
            .busca
            .as_deref()
            .unwrap_or_default()
            .trim()
            .chars()
            .take(MAX_WORDS_CHARS)
            .collect();
        Self {
            before: typed.parse().ok(),
            typed,
            search: search.trim().to_owned(),
            branch: params
                .biblioteca
                .as_deref()
                .and_then(|branch| branch.trim().parse().ok())
                .map(BranchId),
            expired_too: params
                .vencidas
                .as_deref()
                .is_some_and(|ticked| !ticked.is_empty()),
        }
    }
}

/// What the worklist reads.
struct Found {
    total: usize,
    lines: Vec<SubscriptionLine>,
    branches: Vec<(BranchId, String)>,
}

async fn find(state: &AppState, ports: Ports, asked: Asked, today: Date) -> Option<Found> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let (total, lines) = match asked.before {
            Some(before) => {
                let query = SubscriptionQuery {
                    words: &asked.search,
                    branch: asked.branch,
                    vendor: None,
                    state: None,
                    ending: Some(Ending {
                        before,
                        expired_too: asked.expired_too,
                    }),
                    today,
                };
                let found = ports.index.search(&query, 0, MAX_ROWS).ok()?;
                (
                    found.total,
                    ports.subscriptions.lines(&found.subscriptions).ok()?,
                )
            }
            None => (0, Vec::new()),
        };
        let branches = catalog
            .codes()
            .ok()?
            .branches
            .into_iter()
            .map(|branch| (branch.id, branch.name))
            .collect();
        Some(Found {
            total,
            lines,
            branches,
        })
    });
    read.await.ok().flatten()
}

/// What "Renew selected" did.
#[derive(Debug, Default)]
struct Outcome {
    renewed: u64,
    /// The title and the Fluent key of why, for each subscription left alone.
    skipped: Vec<(String, &'static str)>,
}

fn row(t: &I18n, names: &HashMap<BranchId, String>, line: SubscriptionLine) -> ExpiryRow {
    let subscription = &line.subscription;
    let terms = &subscription.draft.terms;
    ExpiryRow {
        tick: format!("{}:{}", subscription.id.0, subscription.row_version),
        tick_label: t.get_with("expiry-tick", "title", &line.title),
        url: format!("{LIST}/{}", subscription.id.0),
        issn: line.issns.join(", "),
        branch: names
            .get(&subscription.draft.branch)
            .cloned()
            .unwrap_or_default(),
        public_note: terms.note.clone().unwrap_or_default(),
        staff_note: terms.staff_note.clone().unwrap_or_default(),
        end_date: subscription
            .end_date
            .map(|day| shown(t, day))
            .unwrap_or_default(),
        renew_url: renew_url(subscription.id),
        title: line.title,
    }
}

/// The worklist page, with what "Renew selected" did when it was used.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    ports: Ports,
    asked: Asked,
    outcome: Option<Outcome>,
) -> Response {
    let Some(found) = find(state, ports, asked.clone(), today(state)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let names: HashMap<BranchId, String> = found.branches.iter().cloned().collect();
    let shown_rows = found.lines.len();
    let (done, skipped) = outcome.map_or((None, Vec::new()), |outcome| {
        let skipped = outcome
            .skipped
            .into_iter()
            .map(|(title, key)| {
                t.get_texts(
                    "expiry-skipped-line",
                    &[("title", &title), ("reason", &t.get(key))],
                )
            })
            .collect();
        let done = t.get_numbers("expiry-renewed", &[("count", outcome.renewed)]);
        (Some(done), skipped)
    });
    render(&StaffExpiryWorklist {
        t,
        csrf: &session.csrf,
        action: WORKLIST,
        before_error: (!asked.typed.is_empty() && asked.before.is_none())
            .then(|| t.get("expiry-before-error")),
        before: asked.typed,
        search: asked.search,
        branches: found
            .branches
            .into_iter()
            .map(|(id, name)| ContentChoice {
                value: id.0.to_string(),
                label: name,
                selected: asked.branch == Some(id),
            })
            .collect(),
        expired_too: asked.expired_too,
        asked: asked.before.is_some(),
        rows: found
            .lines
            .into_iter()
            .map(|line| row(t, &names, line))
            .collect(),
        total: t.get_numbers(
            "subscriptions-total",
            &[("count", u64::try_from(found.total).unwrap_or(u64::MAX))],
        ),
        more: (found.total > shown_rows).then(|| {
            t.get_numbers(
                "expiry-more",
                &[("shown", u64::try_from(shown_rows).unwrap_or(u64::MAX))],
            )
        }),
        renews: session.identity.can(Permission::RenewSubscriptions),
        done,
        skipped,
    })
    .into_response()
}

/// The signed-in staff member who may check expiry, with the ports, or the answer that
/// ends the request.
fn opened(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Ports), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(ports) = ports(state) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !checks_expiry(state, &session) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, ports))
}

/// `GET /equipe/periodicos/vencimentos` (item 18).
pub(crate) async fn worklist(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<WorklistParams>,
) -> Response {
    let (session, ports) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    page(&state, &session, ports, Asked::read(&params), None).await
}

/// A ticked subscription and the version the page read: `id:version`.
fn tick_of(value: &str) -> Option<(SubscriptionId, i64)> {
    let (id, version) = value.trim().split_once(':')?;
    Some((SubscriptionId(id.parse().ok()?), version.parse().ok()?))
}

/// What "Renew selected" needs besides the ticks.
struct Renewing {
    actor: StaffId,
    today: Date,
    adds_suggestion: bool,
}

/// Renews each ticked subscription with its own command, so one refusal does not stop the
/// others (item 9); `None` when the subscriptions cannot be read.
///
/// Koha: `serials/subscription-renew.pl` (`cud-multi_renew`)
fn renew_several(
    ports: &Ports,
    catalog: &dyn CatalogReader,
    ticks: &[(SubscriptionId, i64)],
    renewing: &Renewing,
) -> Option<Outcome> {
    let mut outcome = Outcome::default();
    let ids: Vec<SubscriptionId> = ticks.iter().map(|(id, _)| *id).collect();
    let lines = ports.subscriptions.lines(&ids).ok()?;
    let frequencies = ports.settings.frequencies().ok()?;
    let rules: HashMap<_, FrequencyRule> = frequencies
        .into_iter()
        .map(|frequency| (frequency.id, frequency.rule))
        .collect();
    let versions: HashMap<SubscriptionId, i64> = ticks.iter().copied().collect();
    // A subscription deleted meanwhile is left out, as in Koha.
    for line in lines {
        let subscription = &line.subscription;
        let rule = rules
            .get(&subscription.draft.frequency)
            .copied()
            .unwrap_or(FrequencyRule::Irregular);
        let form = match renewal_of_several(subscription, rule) {
            Ok(form) => form,
            Err(skipped) => {
                outcome.skipped.push((line.title, skipped.message_key()));
                continue;
            }
        };
        let suggestion = if renewing.adds_suggestion {
            let Ok(Some(view)) = catalog.instance(subscription.draft.instance) else {
                outcome.skipped.push((line.title, "expiry-skipped-failed"));
                continue;
            };
            // No note, and the subscription's branch (item 10).
            Some(Box::new(renewal_suggestion(
                &view,
                Some(subscription.draft.branch),
                None,
            )))
        } else {
            None
        };
        let command = SubscriptionCommand::Renew {
            id: subscription.id,
            row_version: versions.get(&subscription.id).copied().unwrap_or_default(),
            form,
            today: renewing.today,
            suggestion,
        };
        match ports.subscriptions.change(renewing.actor, command) {
            Ok(_) => outcome.renewed += 1,
            Err(SubscriptionsError::Refused(SubscriptionRefusal::Unknown)) => {}
            Err(SubscriptionsError::Refused(refusal)) => {
                outcome.skipped.push((line.title, refusal.message_key()));
            }
            Err(_) => outcome.skipped.push((line.title, "expiry-skipped-failed")),
        }
    }
    Some(outcome)
}

/// `POST /equipe/periodicos/vencimentos`: renews the ticked subscriptions, then shows the
/// worklist again with how many were renewed and those left alone (item 9).
pub(crate) async fn renew(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, ports) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let value = |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };
    if !session.identity.can(Permission::RenewSubscriptions)
        || !tokens_match(&session.csrf, &value("csrf").unwrap_or_default())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let params = WorklistParams {
        ate: value("ate"),
        busca: value("busca"),
        biblioteca: value("biblioteca"),
        vencidas: value("vencidas"),
    };
    let ticks: Vec<(SubscriptionId, i64)> = pairs
        .iter()
        .filter(|(key, _)| key == "assinatura")
        .filter_map(|(_, value)| tick_of(value))
        .take(MAX_TICKS)
        .collect();
    let renewing = Renewing {
        actor: session.identity.id,
        today: today(&state),
        adds_suggestion: state.inner.config.renewal_adds_suggestion,
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let outcome = tokio::task::spawn_blocking(move || {
        renew_several(&ports, catalog.as_ref(), &ticks, &renewing).map(|outcome| (ports, outcome))
    })
    .await;
    let Ok(Some((ports, outcome))) = outcome else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    page(&state, &session, ports, Asked::read(&params), Some(outcome)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_reads_its_date_search_branch_and_expired() {
        let asked = Asked::read(&WorklistParams {
            ate: Some(" 2027-02-01 ".to_owned()),
            busca: Some("  revista ".to_owned()),
            biblioteca: Some("2".to_owned()),
            vencidas: Some("1".to_owned()),
        });
        assert_eq!(asked.before, Some(jiff::civil::date(2027, 2, 1)));
        assert_eq!(asked.search, "revista");
        assert_eq!(asked.branch, Some(BranchId(2)));
        assert!(asked.expired_too);
        let empty = Asked::read(&WorklistParams::default());
        assert_eq!(empty.before, None);
        assert!(!empty.expired_too);
        assert_eq!(
            Asked::read(&WorklistParams {
                ate: Some("amanhã".to_owned()),
                ..WorklistParams::default()
            })
            .before,
            None
        );
    }

    #[test]
    fn a_tick_names_the_subscription_and_the_version_read() {
        assert_eq!(tick_of("12:3"), Some((SubscriptionId(12), 3)));
        assert_eq!(tick_of("12"), None);
        assert_eq!(tick_of("x:3"), None);
    }
}
