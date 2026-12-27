// SPDX-License-Identifier: GPL-3.0-or-later
//! What the list of issues does with its tick boxes and "generate next": receive or
//! change the ticked issues, delete them after a question, and generate the next issue
//! (docs/specs/serials/receiving.md, items 13 to 16, 28 and 30).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::item_deletion::{DeletedOutcome, DeletedResult};
use elzevir_app::serial_issues::{
    Generate, Issue, IssueCommand, IssueId, IssueOutput, IssueRead, IssueRefusal, IssuesError,
    SerialIssues,
};
use elzevir_app::serials::Pattern;
use elzevir_app::staff::Permission;
use elzevir_app::subscriptions::{SubscriptionId, SubscriptionLanguage};
use elzevir_domain::serial::names::{NameTable, Numbering};
use elzevir_domain::serial::receiving::{HistoryLists, MAX_SKIPPED};
use elzevir_web_templates::{DeleteConfirm, GenerateFields, I18n};

use super::issues::{
    Extras, ITEMS_DELETED, KEPT, issue_number, issues_url, list_page, read_issues,
};
use super::patterns::{FluentCalendar, factory_formula, today};
use super::receive::receive_url;
use super::subscription_page::{Read, read};
use super::subscriptions::{open, texts_of};
use crate::AppState;
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// How the writer reads numbers staff did not type, exactly as the list does (item 16).
pub(super) fn numbering(
    t: &I18n,
    pattern: &Pattern,
    language: Option<SubscriptionLanguage>,
) -> Numbering {
    let names = texts_of(t, language);
    Numbering {
        names: NameTable::from_names(&FluentCalendar(names)),
        factory_formula: factory_formula(names, pattern),
    }
}

/// The posted form of the list.
#[derive(Debug, Default)]
struct Posted {
    csrf: String,
    intent: String,
    ticked: Vec<IssueRead>,
    confirmed: Vec<IssueRead>,
    /// Whether the issues' Items go too (item 14).
    with_items: bool,
    generate: GenerateFields,
}

/// A tick value, `id:version`.
fn read_of(value: &str) -> Option<IssueRead> {
    let (id, version) = value.trim().split_once(':')?;
    Some(IssueRead {
        issue: IssueId(id.parse().ok()?),
        row_version: version.parse().ok()?,
    })
}

impl Posted {
    fn read(pairs: Vec<(String, String)>) -> Self {
        let mut posted = Self {
            generate: Extras::default().generate,
            ..Self::default()
        };
        // A box left unticked is not sent: the posted form says when it is.
        let mut today = false;
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => posted.csrf = value,
                "intent" => posted.intent = value,
                "fasciculo" => posted.ticked.extend(read_of(&value)),
                "confirmado" => posted.confirmed.extend(read_of(&value)),
                "exemplares" => posted.with_items = value == "apagar",
                "gerar" => posted.generate.late = value == "atrasado",
                "quantos" => posted.generate.count = value,
                "skipped" => posted.generate.skipped = value,
                "hoje" => today = true,
                _ => {}
            }
        }
        posted.generate.today = today;
        posted
    }
}

/// The subscription, its issues and lists, for staff who may receive, or the answer that
/// ends the request.
struct Opened {
    session: ActiveSession,
    id: SubscriptionId,
    found: Read,
    issues: Vec<Issue>,
    lists: HistoryLists,
    port: Arc<dyn SerialIssues>,
}

async fn opened(
    state: &AppState,
    headers: &HeaderMap,
    id: &str,
    csrf: &str,
) -> Result<Opened, Box<Response>> {
    let (session, ports) = open(state, headers)?;
    if !session.identity.can(Permission::ReceiveIssues) || !tokens_match(&session.csrf, csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    let Ok(id) = id.parse().map(SubscriptionId) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let port = Arc::clone(&ports.issues);
    let found = match read(state, ports, id).await {
        Ok(Some(found)) => found,
        Ok(None) => return Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(()) => return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    };
    let Ok((issues, lists)) = read_issues(&port, id).await else {
        return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()));
    };
    Ok(Opened {
        session,
        id,
        found,
        issues,
        lists,
        port,
    })
}

impl Opened {
    /// The list again, with `extras`.
    fn page(&self, state: &AppState, extras: Extras) -> Response {
        list_page(
            state,
            &self.session,
            self.id,
            &self.found,
            (&self.issues, &self.lists),
            extras,
        )
    }

    /// The list again, with `message` above it and what staff ticked or typed kept.
    fn refused(&self, state: &AppState, posted: Posted, message: String) -> Response {
        let extras = Extras {
            refused: vec![message],
            ticked: posted.ticked.iter().map(|read| read.issue).collect(),
            generate: posted.generate,
            ..Extras::default()
        };
        self.page(state, extras)
    }

    /// The question before deleting the ticked issues, naming them in the list's order.
    fn confirm(&self, state: &AppState, posted: &Posted) -> Response {
        let t = &state.inner.i18n;
        let draft = &self.found.line.subscription.draft;
        let ticked: Vec<&Issue> = self
            .issues
            .iter()
            .filter(|issue| posted.ticked.iter().any(|read| read.issue == issue.id))
            .collect();
        let numbers: Vec<String> = ticked
            .iter()
            .map(|issue| issue_number(t, self.found.pattern.as_ref(), draft, issue))
            .collect();
        let count = u64::try_from(ticked.len()).unwrap_or(u64::MAX);
        let text = t.get_count_and_texts(
            "issues-delete-question",
            ("count", count),
            &[("numbers", &numbers.join("; "))],
        );
        let items: u32 = ticked.iter().map(|issue| issue.items).sum();
        let (items_box, items_note) = match items {
            0 => (None, None),
            count if self.session.identity.can(Permission::DeleteItems) => (
                Some(t.get_numbers("issues-delete-items", &[("count", count.into())])),
                None,
            ),
            count => (
                None,
                Some(t.get_numbers("issues-delete-items-stay", &[("count", count.into())])),
            ),
        };
        let extras = Extras {
            confirm: Some(DeleteConfirm {
                text,
                items_box,
                items_note,
                // The versions read now, so that a change made since the boxes were
                // ticked is refused rather than deleted.
                ticks: posted
                    .ticked
                    .iter()
                    .map(|read| format!("{}:{}", read.issue.0, read.row_version))
                    .collect(),
            }),
            ticked: ticked.iter().map(|issue| issue.id).collect(),
            ..Extras::default()
        };
        self.page(state, extras)
    }
}

/// What "generate next" asks for, or the Fluent key of what the form refuses.
fn generate_of(fields: &GenerateFields) -> Result<(Generate, u8), &'static str> {
    let generate = if fields.late {
        Generate::Late
    } else {
        let count = fields.count.trim().parse::<u8>().ok();
        match count.filter(|count| (1..=MAX_SKIPPED).contains(count)) {
            Some(count) => Generate::Arrived(count),
            None => return Err("issues-generate-bad-count"),
        }
    };
    let skipped = fields.skipped.trim();
    let skipped = if skipped.is_empty() {
        Some(0)
    } else {
        skipped.parse::<u8>().ok()
    };
    match skipped.filter(|skipped| *skipped <= MAX_SKIPPED) {
        Some(skipped) => Ok((generate, skipped)),
        None => Err("issue-too-many-skipped"),
    }
}

/// The message of a refused deletion or "generate next".
fn refusal_text(t: &I18n, refusal: &IssueRefusal) -> String {
    match refusal {
        // On the list, an issue changed or gone since the boxes were ticked.
        IssueRefusal::Stale(_) | IssueRefusal::UnknownIssue(_) => t.get("issues-stale"),
        IssueRefusal::Empty => t.get("issues-none-ticked"),
        other => t.get(other.message_key()),
    }
}

/// Sends `command`; the output, or the response to show.
async fn send(
    state: &AppState,
    opened: &Opened,
    posted: Posted,
    command: IssueCommand,
) -> Result<IssueOutput, Response> {
    let port = Arc::clone(&opened.port);
    let actor = opened.session.identity.id;
    match tokio::task::spawn_blocking(move || port.change(actor, command)).await {
        Ok(Ok(output)) => Ok(output),
        Ok(Err(IssuesError::Refused(IssueRefusal::UnknownSubscription))) => {
            Err(StatusCode::NOT_FOUND.into_response())
        }
        Ok(Err(IssuesError::Refused(refusal))) => {
            let message = refusal_text(&state.inner.i18n, &refusal);
            Err(opened.refused(state, posted, message))
        }
        Ok(Err(IssuesError::Busy)) => {
            Err((StatusCode::SERVICE_UNAVAILABLE, "busy").into_response())
        }
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The numbering the writer needs; `None` when the pattern is gone.
fn numbering_of(state: &AppState, opened: &Opened) -> Option<Box<Numbering>> {
    let draft = &opened.found.line.subscription.draft;
    let pattern = opened.found.pattern.as_ref()?;
    Some(Box::new(numbering(
        &state.inner.i18n,
        pattern,
        draft.language,
    )))
}

/// The answer when the subscription's numbering pattern is gone.
fn no_pattern() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

/// `POST /equipe/periodicos/assinaturas/{id}/fasciculos` (items 28 and 30).
pub(crate) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let posted = Posted::read(pairs);
    let opened = match opened(&state, &headers, &id, &posted.csrf).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    if opened.found.line.subscription.closed {
        return opened.refused(&state, posted, t.get("issue-subscription-closed"));
    }
    let outcome = match posted.intent.as_str() {
        "receber" => return receive(&state, &opened, posted),
        "apagar" if posted.ticked.is_empty() => {
            Err(opened.refused(&state, posted, t.get("issues-none-ticked")))
        }
        "apagar" => Err(opened.confirm(&state, &posted)),
        "apagar-confirmado" => delete(&state, &opened, posted).await,
        "gerar" => generate(&state, &opened, posted).await,
        _ => Err(StatusCode::BAD_REQUEST.into_response()),
    };
    match outcome {
        Ok(done) => Redirect::to(&format!("{}?{done}", issues_url(opened.id))).into_response(),
        Err(response) => response,
    }
}

/// "Receive or change the ticked issues": the receiving form on them (item 28).
fn receive(state: &AppState, opened: &Opened, posted: Posted) -> Response {
    if posted.ticked.is_empty() {
        let message = state.inner.i18n.get("issues-none-ticked");
        return opened.refused(state, posted, message);
    }
    let query: Vec<String> = posted
        .ticked
        .iter()
        .map(|read| format!("fasciculo={}", read.issue.0))
        .collect();
    Redirect::to(&format!("{}?{}", receive_url(opened.id), query.join("&"))).into_response()
}

/// Deletes the issues the question named, with their Items when asked (items 13 and
/// 14); the list's query on success.
async fn delete(state: &AppState, opened: &Opened, posted: Posted) -> Result<String, Response> {
    // The tick box is offered only to staff who may delete Items.
    if posted.with_items && !opened.session.identity.can(Permission::DeleteItems) {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    let count = posted.confirmed.len();
    let command = IssueCommand::Delete {
        subscription: opened.id,
        issues: posted.confirmed.clone(),
        numbering: numbering_of(state, opened).ok_or_else(no_pattern)?,
        with_items: posted.with_items,
    };
    let items = match send(state, opened, posted, command).await? {
        IssueOutput::Deleted { items, .. } => items,
        _ => Vec::new(),
    };
    Ok(deleted_query(count, &items))
}

/// The list's query after a deletion: how many issues and Items went, and each Item
/// kept with its reason (item 14), one per line as `reason<TAB>barcode`.
fn deleted_query(issues: usize, items: &[DeletedOutcome]) -> String {
    let mut query = vec![("apagados", issues.to_string())];
    let gone = items
        .iter()
        .filter(|outcome| outcome.result == DeletedResult::Deleted)
        .count();
    if gone > 0 {
        query.push((ITEMS_DELETED, gone.to_string()));
    }
    let kept: Vec<String> = items
        .iter()
        .filter_map(|outcome| match outcome.result {
            DeletedResult::Refused(reason) => Some(format!("{}\t{}", reason.name(), outcome.label)),
            DeletedResult::Deleted | DeletedResult::Gone => None,
        })
        .collect();
    if !kept.is_empty() {
        query.push((KEPT, kept.join("\n")));
    }
    // Encoding pairs of text never fails.
    serde_urlencoded::to_string(query).unwrap_or_default()
}

/// "Generate next" (items 15 and 16); the list's query on success, with how many issues
/// it made.
async fn generate(state: &AppState, opened: &Opened, posted: Posted) -> Result<String, Response> {
    let (generate, skipped) = match generate_of(&posted.generate) {
        Ok(asked) => asked,
        Err(key) => {
            let message = state.inner.i18n.get(key);
            return Err(opened.refused(state, posted, message));
        }
    };
    let command = IssueCommand::Generate {
        subscription: opened.id,
        generate,
        skipped,
        carry_notes: state.technical().carry_notes().value,
        today: today(state),
        planned_today: posted.generate.today,
        numbering: numbering_of(state, opened).ok_or_else(no_pattern)?,
        at: Some(crate::circulation::now(state)),
    };
    send(state, opened, posted, command).await?;
    let after = read_issues(&opened.port, opened.id)
        .await
        .map_or(opened.issues.len(), |(issues, _)| issues.len());
    Ok(format!(
        "gerados={}",
        after.saturating_sub(opened.issues.len())
    ))
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::serials::subscriptions::number_of;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_posted_list_reads_ticks_and_generate_fields() {
        let posted = Posted::read(pairs(&[
            ("csrf", "token"),
            ("intent", "gerar"),
            ("fasciculo", "12:3"),
            ("fasciculo", "nonsense"),
            ("confirmado", "9:0"),
            ("gerar", "recebidos"),
            ("quantos", "3"),
            ("skipped", ""),
        ]));
        assert_eq!(
            posted.ticked,
            [IssueRead {
                issue: IssueId(12),
                row_version: 3
            }]
        );
        assert_eq!(posted.confirmed.len(), 1);
        assert!(!posted.generate.today);
        assert_eq!(generate_of(&posted.generate), Ok((Generate::Arrived(3), 0)));
        let late = Posted::read(pairs(&[
            ("gerar", "atrasado"),
            ("quantos", "x"),
            ("hoje", "1"),
        ]));
        assert_eq!(generate_of(&late.generate), Ok((Generate::Late, 0)));
        assert!(late.generate.today);
        let mut wrong = late.generate.clone();
        wrong.late = false;
        assert_eq!(generate_of(&wrong), Err("issues-generate-bad-count"));
        wrong.count = "2".to_owned();
        wrong.skipped = "100".to_owned();
        assert_eq!(generate_of(&wrong), Err("issue-too-many-skipped"));
    }

    #[test]
    fn the_writer_reads_numbers_as_the_list_shows_them() {
        use elzevir_domain::serial::numbering::FactoryPattern;
        let t = I18n::portuguese().unwrap();
        let on = date(2026, 9, 1);
        for factory in FactoryPattern::ALL {
            let pattern = Pattern {
                id: elzevir_app::serials::PatternId(1),
                factory: Some(factory),
                name: None,
                description: None,
                pattern: factory.pattern(),
                own_formula: false,
                state: elzevir_domain::serial::RowState::InUse,
                row_version: 0,
            };
            for language in [
                None,
                Some(SubscriptionLanguage::English),
                Some(SubscriptionLanguage::Portuguese),
            ] {
                let numbering = numbering(&t, &pattern, language);
                let written =
                    numbering
                        .pattern(&pattern.pattern)
                        .render([2, 3, 1], on, &numbering.names);
                let listed = number_of(&t, Some(&pattern), language, [2, 3, 1], on);
                assert_eq!(written, listed, "{factory:?} {language:?}");
            }
        }
    }

    /// The late run reads numbers as staff's "generate next" does (late-issues.md, item 8).
    #[test]
    fn the_late_run_reads_numbers_as_staff_do() {
        use elzevir_domain::serial::numbering::FactoryPattern;
        let t = I18n::portuguese().unwrap();
        let late = crate::late_numbering(&t);
        let on = date(2026, 9, 1);
        for factory in FactoryPattern::ALL {
            let pattern = Pattern {
                id: elzevir_app::serials::PatternId(1),
                factory: Some(factory),
                name: None,
                description: None,
                pattern: factory.pattern(),
                own_formula: false,
                state: elzevir_domain::serial::RowState::InUse,
                row_version: 0,
            };
            for language in [
                None,
                Some(SubscriptionLanguage::English),
                Some(SubscriptionLanguage::Portuguese),
            ] {
                let staff = numbering(&t, &pattern, language);
                let run = late.numbering(language, Some(factory));
                assert_eq!(
                    run.pattern(&pattern.pattern)
                        .render([2, 3, 1], on, &run.names),
                    staff
                        .pattern(&pattern.pattern)
                        .render([2, 3, 1], on, &staff.names),
                    "{factory:?} {language:?}"
                );
            }
        }
    }
}
