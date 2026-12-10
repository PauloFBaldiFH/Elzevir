// SPDX-License-Identifier: GPL-3.0-or-later
//! The receiving form of a subscription's issues (docs/specs/serials/receiving.md, items
//! 29 and 30).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::serial_issues::{
    Issue, IssueAction, IssueChange, IssueCommand, IssueId, IssueOutput, IssueRefusal, IssuesError,
};
use elzevir_app::serial_items::ReceivedItems;
use elzevir_app::staff::Permission;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::serial::receiving::{IssueEdit, IssueState, MAX_SKIPPED};
use elzevir_web_templates::{ContentChoice, I18n, ReceiveBlock, StaffIssueReceiving};
use jiff::civil::Date;

use super::issues::{issue_number, issues_url, read_issues, state_class, state_label};
use super::patterns::today;
use super::subscription_page::{Read, read};
use super::subscriptions::{LIST, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The receiving form's address under a subscription's.
const RECEIVE: &str = "receber";
/// What the field names of the line for an unexpected issue end with.
const NEW: &str = "new";
/// The query of the list of issues after a change (item 30): how many issues changed.
const CHANGED: &str = "alterados";
/// The query of the list of issues after a change that added an issue.
const ADDED: &str = "acrescentado";

/// The address of subscription `id`'s receiving form.
pub(super) fn receive_url(id: SubscriptionId) -> String {
    format!("{LIST}/{}/{RECEIVE}", id.0)
}

/// What staff typed for one issue, or for the line of an unexpected issue.
#[derive(Debug, Default, Clone)]
struct Typed {
    version: i64,
    number: String,
    planned: String,
    published: String,
    published_on: String,
    note: String,
    state: String,
}

/// The posted form: the issues in the order listed, what was typed for each, and the
/// skip issues field.
#[derive(Debug, Default)]
struct Posted {
    csrf: String,
    order: Vec<IssueId>,
    typed: BTreeMap<String, Typed>,
    skipped: String,
}

impl Posted {
    fn read(pairs: Vec<(String, String)>) -> Self {
        let mut posted = Self::default();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => posted.csrf = value,
                "skipped" => posted.skipped = value,
                "issue" => {
                    if let Ok(id) = value.trim().parse() {
                        posted.order.push(IssueId(id));
                    }
                }
                _ => {
                    let Some((field, key)) = name.split_once('-') else {
                        continue;
                    };
                    let typed = posted.typed.entry(key.to_owned()).or_default();
                    match field {
                        // A version that is not a number never matches the stored one.
                        "version" => typed.version = value.trim().parse().unwrap_or(-1),
                        "number" => typed.number = value,
                        "planned" => typed.planned = value,
                        "published" => typed.published = value,
                        "published_on" => typed.published_on = value,
                        "note" => typed.note = value,
                        "state" => typed.state = value,
                        _ => {}
                    }
                }
            }
        }
        posted
    }

    fn typed(&self, key: &str) -> Typed {
        self.typed.get(key).cloned().unwrap_or_default()
    }
}

/// A date field: empty is none; `Err` when it is not a date.
fn date_field(text: &str) -> Result<Option<Date>, ()> {
    let text = text.trim();
    if text.is_empty() {
        Ok(None)
    } else {
        text.parse().map(Some).map_err(drop)
    }
}

/// An optional text field: trimmed, none when empty.
fn text_field(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The edit `typed` asks for, or the Fluent keys of what the form itself refuses: a date
/// that is not one, or a state that is not one.
fn edit_of(typed: &Typed) -> Result<IssueEdit, Vec<&'static str>> {
    let planned = date_field(&typed.planned);
    let published = date_field(&typed.published);
    let state = IssueState::from_name(typed.state.trim());
    match (planned, published, state) {
        (Ok(planned), Ok(published), Some(state)) => Ok(IssueEdit {
            number: typed.number.trim().to_owned(),
            planned,
            published,
            published_on: text_field(&typed.published_on),
            note: text_field(&typed.note),
            state,
        }),
        (planned, published, state) => {
            let mut problems = Vec::new();
            if planned.is_err() || published.is_err() {
                problems.push("receive-bad-date");
            }
            if state.is_none() {
                problems.push("issue-state-not-offered");
            }
            Err(problems)
        }
    }
}

/// The skip issues field: empty is none; `None` when it is not 0 to 99.
fn skipped_of(text: &str) -> Option<u8> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0);
    }
    text.parse().ok().filter(|count| *count <= MAX_SKIPPED)
}

/// The states offered for an issue now in `current` (item 3), `chosen` selected; every
/// state for the new line.
fn states(t: &I18n, current: Option<IssueState>, chosen: &str) -> Vec<ContentChoice> {
    IssueState::ALL
        .into_iter()
        .filter(|state| current.is_none_or(|current| state.offered_from(current)))
        .map(|state| ContentChoice {
            value: state.as_str().to_owned(),
            label: state_label(t, state),
            selected: state.as_str() == chosen,
        })
        .collect()
}

fn shown_day(date: Option<Date>) -> String {
    date.map(|date| date.to_string()).unwrap_or_default()
}

/// The block of a stored issue as the form first shows it.
fn stored_block(t: &I18n, found: &Read, issue: &Issue) -> ReceiveBlock {
    let number = issue_number(
        t,
        found.pattern.as_ref(),
        &found.line.subscription.draft,
        issue,
    );
    ReceiveBlock {
        key: issue.id.0.to_string(),
        version: issue.row_version,
        heading: number.clone(),
        current: Some((state_label(t, issue.state), state_class(issue.state))),
        number,
        planned: shown_day(issue.planned),
        planned_was: shown_day(issue.planned),
        published: shown_day(issue.published),
        published_on: issue.published_on.clone().unwrap_or_default(),
        note: issue.note.clone().unwrap_or_default(),
        states: states(t, Some(issue.state), issue.state.as_str()),
        errors: Vec::new(),
    }
}

/// The block of a stored issue with what staff typed; `fresh` takes the stored version,
/// after someone changed the issue meanwhile (item 5.4).
fn typed_block(t: &I18n, found: &Read, issue: &Issue, typed: &Typed, fresh: bool) -> ReceiveBlock {
    let stored = stored_block(t, found, issue);
    ReceiveBlock {
        version: if fresh { stored.version } else { typed.version },
        number: typed.number.clone(),
        planned: typed.planned.clone(),
        published: typed.published.clone(),
        published_on: typed.published_on.clone(),
        note: typed.note.clone(),
        states: states(t, Some(issue.state), typed.state.trim()),
        ..stored
    }
}

/// The line for an issue the subscription did not expect: arrived today by default, as
/// Koha's form dates a receipt.
fn new_block(t: &I18n, typed: Option<&Typed>, today: Option<Date>) -> ReceiveBlock {
    let typed = typed.cloned().unwrap_or_else(|| Typed {
        state: IssueState::Arrived.as_str().to_owned(),
        planned: today.map(|day| day.to_string()).unwrap_or_default(),
        ..Typed::default()
    });
    ReceiveBlock {
        key: NEW.to_owned(),
        version: 0,
        heading: String::new(),
        current: None,
        number: typed.number,
        planned: typed.planned.clone(),
        planned_was: typed.planned,
        published: typed.published,
        published_on: typed.published_on,
        note: typed.note,
        states: states(t, None, typed.state.trim()),
        errors: Vec::new(),
    }
}

/// What the page shows besides the blocks.
struct Shown {
    blocks: Vec<ReceiveBlock>,
    added: ReceiveBlock,
    skipped: String,
    skipped_error: Option<String>,
    refused: Vec<String>,
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    id: SubscriptionId,
    found: &Read,
    shown: Shown,
) -> Response {
    let t = &state.inner.i18n;
    render(&StaffIssueReceiving {
        t,
        csrf: &session.csrf,
        title: found.line.title.clone(),
        subscription_url: format!("{LIST}/{}", id.0),
        action: receive_url(id),
        today: today(state).to_string(),
        closed: found.line.subscription.closed,
        refused: shown.refused,
        blocks: shown.blocks,
        added: shown.added,
        skipped: shown.skipped,
        skipped_error: shown.skipped_error,
    })
    .into_response()
}

/// The subscription and its issues for staff who may receive, or the answer that ends the
/// request.
async fn opened(
    state: &AppState,
    headers: &HeaderMap,
    id: &str,
    csrf: Option<&str>,
) -> Result<(ActiveSession, SubscriptionId, Read, Vec<Issue>), Box<Response>> {
    let (session, ports) = open(state, headers)?;
    let forbidden = !session.identity.can(Permission::ReceiveIssues)
        || csrf.is_some_and(|csrf| !tokens_match(&session.csrf, csrf));
    if forbidden {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    let Ok(id) = id.parse().map(SubscriptionId) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let issues_port = Arc::clone(&ports.issues);
    let found = match read(state, ports, id).await {
        Ok(Some(found)) => found,
        Ok(None) => return Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(()) => return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    };
    let Ok((issues, _)) = read_issues(&issues_port, id).await else {
        return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()));
    };
    Ok((session, id, found, issues))
}

/// The issues `query` names with `fasciculo`, in the order of the list; without any, the
/// expected and late ones (item 27; Koha: `serials-edit.pl?serstatus=1,3`).
fn chosen<'a>(issues: &'a [Issue], query: Option<&str>) -> Vec<&'a Issue> {
    let named: Vec<i64> = query
        .and_then(|query| serde_urlencoded::from_str::<Vec<(String, String)>>(query).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|(name, _)| name == "fasciculo")
        .filter_map(|(_, value)| value.trim().parse().ok())
        .collect();
    issues
        .iter()
        .filter(|issue| {
            if named.is_empty() {
                matches!(issue.state, IssueState::Expected | IssueState::Late)
            } else {
                named.contains(&issue.id.0)
            }
        })
        .collect()
}

/// `GET /equipe/periodicos/assinaturas/{id}/receber` (item 29).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
) -> Response {
    let (session, id, found, issues) = match opened(&state, &headers, &id, None).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let shown = Shown {
        blocks: chosen(&issues, query.as_deref())
            .into_iter()
            .map(|issue| stored_block(t, &found, issue))
            .collect(),
        added: new_block(t, None, Some(today(&state))),
        skipped: "0".to_owned(),
        skipped_error: None,
        refused: Vec::new(),
    };
    page(&state, &session, id, &found, shown)
}

/// What the form sent, read: the changes, the added issue and the skipped issues, or the
/// blocks with the form's own refusals.
struct Command {
    changes: Vec<IssueChange>,
    added: Option<IssueEdit>,
    skipped: u8,
}

/// Reads `posted` into a command; `Err` keeps every block with its problems.
fn command_of(
    t: &I18n,
    found: &Read,
    issues: &[Issue],
    posted: &Posted,
) -> Result<Command, Box<Shown>> {
    let mut shown = shown_typed(t, found, issues, posted, false);
    let mut changes = Vec::new();
    let mut wrong = false;
    for (issue, entry) in posted.order.iter().zip(shown.blocks.iter_mut()) {
        let typed = posted.typed(&issue.0.to_string());
        match edit_of(&typed) {
            Ok(edit) => changes.push(IssueChange {
                issue: *issue,
                row_version: typed.version,
                action: IssueAction::Edit(edit),
            }),
            Err(problems) => {
                wrong = true;
                entry.errors = problems.into_iter().map(|key| t.get(key)).collect();
            }
        }
    }
    let new = posted.typed(NEW);
    let added = if new.number.trim().is_empty() {
        None
    } else {
        match edit_of(&new) {
            Ok(edit) => Some(edit),
            Err(problems) => {
                wrong = true;
                shown.added.errors = problems.into_iter().map(|key| t.get(key)).collect();
                None
            }
        }
    };
    let skipped = skipped_of(&posted.skipped);
    if skipped.is_none() {
        wrong = true;
        shown.skipped_error = Some(t.get("issue-too-many-skipped"));
    }
    match skipped {
        Some(skipped) if !wrong => Ok(Command {
            changes,
            added,
            skipped,
        }),
        _ => {
            shown.refused.push(t.get("issue-invalid"));
            Err(Box::new(shown))
        }
    }
}

/// The blocks of the issues posted, in their order, with what staff typed; an issue no
/// longer stored is left out, as the refusal says.
fn shown_typed(t: &I18n, found: &Read, issues: &[Issue], posted: &Posted, fresh: bool) -> Shown {
    let blocks = posted
        .order
        .iter()
        .filter_map(|id| {
            let issue = issues.iter().find(|issue| issue.id == *id)?;
            let typed = posted.typed(&id.0.to_string());
            Some(typed_block(t, found, issue, &typed, fresh))
        })
        .collect();
    Shown {
        blocks,
        added: new_block(t, posted.typed.get(NEW), None),
        skipped: posted.skipped.clone(),
        skipped_error: None,
        refused: Vec::new(),
    }
}

/// The block of `issue`, or the new line for none.
fn block_of(shown: &mut Shown, issue: Option<IssueId>) -> Option<&mut ReceiveBlock> {
    match issue {
        Some(issue) => {
            let key = issue.0.to_string();
            shown.blocks.iter_mut().find(|entry| entry.key == key)
        }
        None => Some(&mut shown.added),
    }
}

/// Puts `refusal` beside what it is about, or above the form.
fn place_refusal(t: &I18n, shown: &mut Shown, refusal: &IssueRefusal) {
    match refusal {
        IssueRefusal::Invalid(found) => {
            for reasons in found {
                if let Some(entry) = block_of(shown, reasons.issue) {
                    entry.errors = reasons
                        .reasons
                        .iter()
                        .map(|reason| t.get(reason.message_key()))
                        .collect();
                }
            }
        }
        IssueRefusal::AnotherExpected(issue) => {
            if let Some(entry) = block_of(shown, *issue) {
                entry.errors = vec![t.get(refusal.message_key())];
            }
        }
        IssueRefusal::TooManySkipped => {
            shown.skipped_error = Some(t.get(refusal.message_key()));
        }
        _ => {}
    }
    shown.refused.push(t.get(refusal.message_key()));
}

/// `POST /equipe/periodicos/assinaturas/{id}/receber`: changes and adds issues (items 4
/// to 12, 29 and 30).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let posted = Posted::read(pairs);
    let (session, id, found, issues) = match opened(&state, &headers, &id, Some(&posted.csrf)).await
    {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let refused = |shown: Shown| {
        let mut response = page(&state, &session, id, &found, shown);
        if response.status() == StatusCode::OK {
            *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
        }
        response
    };
    let command = match command_of(t, &found, &issues, &posted) {
        Ok(command) => command,
        Err(shown) => return refused(*shown),
    };
    let changed = command.changes.len();
    let Some(port) = state.serial_issues.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let reread = Arc::clone(&port);
    let actor = session.identity.id;
    let change = IssueCommand::Change {
        subscription: id,
        changes: command.changes,
        skipped: command.skipped,
        carry_notes: state.inner.config.carry_notes,
        added: command.added,
        // The form's Item blocks come with task 10.3d3; the settings apply already.
        items: ReceivedItems {
            blocks: Vec::new(),
            auto_barcode: state.inner.config.auto_barcode,
            previous_loanable: state.inner.config.previous_issue_loanable,
        },
    };
    match tokio::task::spawn_blocking(move || port.change(actor, change)).await {
        Ok(Ok(IssueOutput::Changed { added, .. })) => {
            let added = if added.is_some() {
                format!("&{ADDED}=1")
            } else {
                String::new()
            };
            let done = format!("{}?{CHANGED}={changed}{added}", issues_url(id));
            Redirect::to(&done).into_response()
        }
        Ok(Err(IssuesError::Refused(IssueRefusal::UnknownSubscription))) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Ok(Err(IssuesError::Refused(refusal))) => {
            let fresh = matches!(refusal, IssueRefusal::Stale(_));
            // After a change made meanwhile, the blocks take the stored versions.
            let issues = if fresh {
                match read_issues(&reread, id).await {
                    Ok((issues, _)) => issues,
                    Err(()) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
                }
            } else {
                issues
            };
            let mut shown = shown_typed(t, &found, &issues, &posted, fresh);
            place_refusal(t, &mut shown, &refusal);
            refused(shown)
        }
        Ok(Err(IssuesError::Busy)) => (StatusCode::SERVICE_UNAVAILABLE, "busy").into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_posted_blocks_keep_their_order_and_fields() {
        let posted = Posted::read(pairs(&[
            ("csrf", "token"),
            ("issue", "12"),
            ("version-12", "3"),
            ("number-12", " No. 5 "),
            ("published_on-12", "May 2026"),
            ("state-12", "arrived"),
            ("issue", "9"),
            ("version-9", "x"),
            ("number-new", "Supplement"),
            ("skipped", "2"),
        ]));
        assert_eq!(posted.order, [IssueId(12), IssueId(9)]);
        assert_eq!(posted.typed("12").version, 3);
        assert_eq!(posted.typed("12").published_on, "May 2026");
        assert_eq!(
            posted.typed("9").version,
            -1,
            "never matches a stored version"
        );
        assert_eq!(posted.typed(NEW).number, "Supplement");
        let edit = edit_of(&posted.typed("12")).unwrap();
        assert_eq!(edit.number, "No. 5");
        assert_eq!(edit.state, IssueState::Arrived);
        assert_eq!(edit.planned, None);
        assert_eq!(skipped_of(&posted.skipped), Some(2));
    }

    #[test]
    fn the_form_refuses_what_is_not_a_date_a_state_or_a_count() {
        let typed = Typed {
            planned: "31/02/2026".to_owned(),
            state: "deleted".to_owned(),
            ..Typed::default()
        };
        assert_eq!(
            edit_of(&typed),
            Err(vec!["receive-bad-date", "issue-state-not-offered"])
        );
        assert_eq!(skipped_of(""), Some(0));
        assert_eq!(skipped_of("100"), None);
        assert_eq!(skipped_of("-1"), None);
    }

    #[test]
    fn the_expected_issue_is_not_offered_the_shelf_states() {
        let t = I18n::english().unwrap();
        let offered = states(&t, Some(IssueState::Expected), "expected");
        assert_eq!(offered.len(), IssueState::ALL.len() - 3);
        assert!(
            offered
                .iter()
                .any(|state| state.selected && state.value == "expected")
        );
        assert_eq!(states(&t, None, "arrived").len(), IssueState::ALL.len());
    }
}
