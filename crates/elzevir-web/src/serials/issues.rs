// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's issues: the list of issues and the latest issues on its page
//! (docs/specs/serials/receiving.md, items 26 to 28).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::serial_issues::{Issue, IssueId, SerialIssues};
use elzevir_app::serials::Pattern;
use elzevir_app::staff::Permission;
use elzevir_app::subscriptions::{SubscriptionDraft, SubscriptionId};
use elzevir_domain::serial::receiving::{HistoryLists, IssueState, still_held};
use elzevir_web_templates::{
    DeleteConfirm, GenerateFields, I18n, IssueRow, StaffSubscriptionIssues,
};

use super::receive::receive_url;
use super::receive_items::taken_of;
use super::subscription_page::{Read, read};
use super::subscriptions::{LIST, number_of, open};
use crate::patrons::shown;
use crate::session::ActiveSession;
use crate::{AppState, render};
use serde::Deserialize;

/// The list of issues' address under a subscription's (item 28).
pub(super) const ISSUES: &str = "fasciculos";

/// The address of subscription `id`'s list of issues.
pub(super) fn issues_url(id: SubscriptionId) -> String {
    format!("{LIST}/{}/{ISSUES}", id.0)
}

/// The chip class of `state` (item 28): arrivals green, what is on its way amber, what
/// is late orange, what is missing red, and what will never come plain.
pub(super) const fn state_class(state: IssueState) -> &'static str {
    match state {
        IssueState::Expected => "issue-expected",
        IssueState::Arrived => "issue-arrived",
        IssueState::Circulating | IssueState::OutForBinding | IssueState::Bound => "issue-shelf",
        IssueState::Late | IssueState::Claimed => "issue-late",
        IssueState::Missing(_) => "issue-missing",
        IssueState::NotIssued | IssueState::Stopped => "issue-none",
    }
}

/// `state` in the interface's language.
pub(super) fn state_label(t: &I18n, state: IssueState) -> String {
    t.get(&format!("issue-state-{}", state.as_str()))
}

/// The number of `issue` as the list reads it (item 16): as typed, or the pattern's on
/// its published date, else its planned date, else the first issue's date.
pub(super) fn issue_number(
    t: &I18n,
    pattern: Option<&Pattern>,
    draft: &SubscriptionDraft,
    issue: &Issue,
) -> String {
    issue.number.clone().unwrap_or_else(|| {
        let on = issue
            .published
            .or(issue.planned)
            .unwrap_or(draft.terms.first_issue);
        number_of(t, pattern, draft.language, issue.values, on)
    })
}

/// A date, or the words for none.
pub(super) fn day(t: &I18n, date: Option<jiff::civil::Date>) -> String {
    date.map_or_else(|| t.get("subscriptions-no-date"), |date| shown(t, date))
}

/// The rows of `issues`, in their order.
pub(super) fn rows(t: &I18n, found: &Read, issues: &[Issue]) -> Vec<IssueRow> {
    let draft = &found.line.subscription.draft;
    issues
        .iter()
        .map(|issue| issue_row(t, found.pattern.as_ref(), draft, issue))
        .collect()
}

/// The row of `issue`, with no tick box.
pub(super) fn issue_row(
    t: &I18n,
    pattern: Option<&Pattern>,
    draft: &SubscriptionDraft,
    issue: &Issue,
) -> IssueRow {
    IssueRow {
        id: issue.id.0,
        number: issue_number(t, pattern, draft, issue),
        planned: day(t, issue.planned),
        published: day(t, issue.published),
        published_on: issue.published_on.clone().unwrap_or_default(),
        state: state_label(t, issue.state),
        state_class: state_class(issue.state),
        note: issue.note.clone().unwrap_or_default(),
        tick: None,
        ticked: false,
    }
}

/// A list of numbers, or the words for none (item 9).
pub(super) fn list_text(t: &I18n, list: &str) -> String {
    // Koha stores the list as typed text with English "not issued" markers, and a
    // deletion leaves its separators behind: show the entries alone, translated.
    let entries: Vec<String> = list
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| match entry.strip_prefix("not issued ") {
            Some(number) => t.get_with("subscription-issues-not-issued", "number", number),
            None => entry.to_owned(),
        })
        .collect();
    if entries.is_empty() {
        t.get("subscription-issues-none-listed")
    } else {
        entries.join("; ")
    }
}

/// The receiving form's address, for staff who may receive while the subscription is
/// open (items 17 and 27).
pub(super) fn receive_link(
    session: &ActiveSession,
    found: &Read,
    id: SubscriptionId,
) -> Option<String> {
    (session.identity.can(Permission::ReceiveIssues) && !found.line.subscription.closed)
        .then(|| receive_url(id))
}

/// The issues and lists of subscription `id`.
pub(super) async fn read_issues(
    issues: &Arc<dyn SerialIssues>,
    id: SubscriptionId,
) -> Result<(Vec<Issue>, HistoryLists), ()> {
    let issues = Arc::clone(issues);
    let read = tokio::task::spawn_blocking(move || {
        Ok((
            issues.issues(id).map_err(drop)?,
            issues.history(id).map_err(drop)?,
        ))
    });
    read.await.map_err(drop)?
}

/// The query of the list after a deletion: how many Items went with the issues (item 14).
pub(super) const ITEMS_DELETED: &str = "exemplares_apagados";
/// The query of the list after a deletion: the Items kept, `reason<TAB>barcode` a line.
pub(super) const KEPT: &str = "mantidos";

/// What the list of issues says after a change (item 30).
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Done {
    /// How many issues the change changed.
    #[serde(rename = "alterados")]
    changed: Option<u64>,
    /// Whether it added an issue.
    #[serde(rename = "acrescentado")]
    added: Option<u8>,
    /// How many issues were deleted.
    #[serde(rename = "apagados")]
    deleted: Option<u64>,
    /// How many issues "generate next" made.
    #[serde(rename = "gerados")]
    generated: Option<u64>,
    /// How many Items the change made (receiving.md, item 22).
    #[serde(rename = "exemplares")]
    items: Option<u64>,
    /// The copies not made because their barcode was taken (item 22.6).
    #[serde(rename = "ocupados")]
    taken: Option<String>,
    /// How many Items went with the deleted issues (item 14).
    #[serde(rename = "exemplares_apagados")]
    items_deleted: Option<u64>,
    /// The Items kept when their issues went, each with its reason (item 14).
    #[serde(rename = "mantidos")]
    kept: Option<String>,
}

impl Done {
    /// The line that says it, if the list follows a change; a taken barcode names its
    /// issue as `issues` number it.
    fn text(&self, t: &I18n, found: &Read, issues: &[Issue]) -> Option<String> {
        let counted = |count: Option<u64>, key: &str| {
            count
                .filter(|count| *count > 0)
                .map(|count| t.get_numbers(key, &[("count", count)]))
        };
        let lines: Vec<String> = [
            counted(self.changed, "subscription-issues-done"),
            self.added
                .is_some()
                .then(|| t.get("subscription-issues-done-added")),
            counted(self.deleted, "subscription-issues-done-deleted"),
            counted(self.generated, "subscription-issues-done-generated"),
            counted(self.items, "subscription-issues-done-items"),
            counted(self.items_deleted, "subscription-issues-done-items-deleted"),
        ]
        .into_iter()
        .flatten()
        .chain(self.taken_lines(t, found, issues))
        .chain(self.kept_lines(t))
        .collect();
        (!lines.is_empty()).then(|| lines.join(" "))
    }
}

impl Done {
    /// One line per Item kept when its issue was deleted, with its reason (item 14).
    fn kept_lines(&self, t: &I18n) -> Vec<String> {
        self.kept
            .as_deref()
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (reason, barcode) = line.split_once('\t')?;
                Some(t.get_texts(
                    "subscription-issues-done-kept",
                    &[("barcode", barcode), ("reason", reason)],
                ))
            })
            .collect()
    }

    /// One line per copy not made, its issue named as the list numbers it.
    fn taken_lines(&self, t: &I18n, found: &Read, issues: &[Issue]) -> Vec<String> {
        let draft = &found.line.subscription.draft;
        taken_of(self.taken.as_deref().unwrap_or_default())
            .into_iter()
            .filter_map(|(id, barcode)| {
                let issue = issues.iter().find(|issue| issue.id == id)?;
                let number = issue_number(t, found.pattern.as_ref(), draft, issue);
                Some(t.get_texts(
                    "subscription-issues-done-taken",
                    &[("barcode", barcode.as_str()), ("issue", number.as_str())],
                ))
            })
            .collect()
    }
}

/// What the list shows besides the issues: what was done or refused, the question
/// before deleting, the boxes ticked and the fields of "generate next".
pub(super) struct Extras {
    pub(super) done: Option<String>,
    pub(super) refused: Vec<String>,
    pub(super) confirm: Option<DeleteConfirm>,
    pub(super) ticked: Vec<IssueId>,
    pub(super) generate: GenerateFields,
}

impl Default for Extras {
    fn default() -> Self {
        Self {
            done: None,
            refused: Vec::new(),
            confirm: None,
            ticked: Vec::new(),
            // Koha's "Generate next" marks the expected issue late.
            generate: GenerateFields {
                late: true,
                count: "1".to_owned(),
                skipped: "0".to_owned(),
                today: false,
            },
        }
    }
}

/// The tick value of `issue`: its id and the version read.
pub(super) fn tick_value(issue: &Issue) -> String {
    format!("{}:{}", issue.id.0, issue.row_version)
}

/// The list of issues of subscription `id` (item 28).
pub(super) fn list_page(
    state: &AppState,
    session: &ActiveSession,
    id: SubscriptionId,
    found: &Read,
    (issues, lists): (&[Issue], &HistoryLists),
    extras: Extras,
) -> Response {
    let t = &state.inner.i18n;
    let count = u64::try_from(issues.len()).unwrap_or(u64::MAX);
    let actions_url = receive_link(session, found, id).map(|_| issues_url(id));
    // What the page says the library has follows the issues' states, unless staff keep the
    // list by hand (receiving.md, item 9.6).
    let received = if found.line.subscription.draft.history.manual {
        lists.received.clone()
    } else {
        let states = issues
            .iter()
            .filter_map(|issue| Some((issue.number.as_deref()?, issue.state)));
        still_held(&lists.received, states)
    };
    let mut rows = rows(t, found, issues);
    if actions_url.is_some() {
        for (row, issue) in rows.iter_mut().zip(issues) {
            row.tick = Some(tick_value(issue));
            row.ticked = extras.ticked.contains(&issue.id);
        }
    }
    let code = if extras.refused.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    let body = render(&StaffSubscriptionIssues {
        t,
        csrf: &session.csrf,
        list_url: issues_url(id),
        actions_url,
        refused: extras.refused,
        confirm: extras.confirm,
        generate: extras.generate,
        title: found.line.title.clone(),
        subscription_url: format!("{LIST}/{}", id.0),
        count: t.get_numbers("subscription-issues-count", &[("count", count)]),
        closed: found.line.subscription.closed,
        expiry: super::renewal::warning(
            t,
            session,
            &found.line.subscription,
            found.frequency.as_ref().map(|frequency| frequency.rule),
            issues,
        ),
        received: list_text(t, &received),
        missing: list_text(t, &lists.missing),
        rows,
        receive_url: receive_link(session, found, id),
        done: extras.done,
    });
    (code, body).into_response()
}

/// `GET /equipe/periodicos/assinaturas/{id}/fasciculos` (item 28).
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(done): Query<Done>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(id) = id.parse().map(SubscriptionId) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let issues_port = Arc::clone(&ports.issues);
    let found = match read(&state, ports, id).await {
        Ok(Some(found)) => found,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(()) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Ok((issues, lists)) = read_issues(&issues_port, id).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let extras = Extras {
        done: done.text(&state.inner.i18n, &found, &issues),
        ..Extras::default()
    };
    list_page(&state, &session, id, &found, (&issues, &lists), extras)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_has_a_label_and_a_colour() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for state in IssueState::ALL {
                let label = state_label(&t, state);
                assert!(
                    !label.is_empty() && !label.starts_with("issue-state"),
                    "{label}"
                );
                assert!(state_class(state).starts_with("issue-"));
            }
        }
    }

    #[test]
    fn lists_show_translated_entries_without_leftover_separators() {
        let t = I18n::portuguese().unwrap();
        assert_eq!(list_text(&t, "8; ; not issued 11"), "8; Não publicado: 11");
        assert_eq!(
            list_text(&t, " ; "),
            t.get("subscription-issues-none-listed")
        );
    }
}
