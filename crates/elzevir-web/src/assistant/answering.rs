// SPDX-License-Identifier: GPL-3.0-or-later
//! One turn on the server: it runs apart from the request that asked, so leaving the page
//! neither loses the answer nor leaves the audit without its end.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use elzevir_app::ai_control::{AiCause, Waiting};
use elzevir_app::assistant::tools::{Tool, Toolbox};
use elzevir_app::assistant::{
    Call, NoAnswer, Ran, RecordLine, References, RunTools, SearchShown, Shown, TURNS_SENT,
    ToolsFailure, Turn, answer, cited,
};
use elzevir_app::catalog::CodeLists;
use elzevir_app::staff::{Permission, StaffIdentity};
use elzevir_web_templates::{AssistantRecord, AssistantSearch, AssistantTurn, I18n};
use tokio::task::spawn_blocking;

use super::talk::{Model, Talk};
use crate::{AppState, facets};

/// The ceiling of time of a turn (item 3).
const LIMIT: Duration = Duration::from_mins(2);

/// The person who asked, and the session that must still be theirs at each tool.
#[derive(Clone)]
pub(super) struct Asker {
    pub(super) session: String,
    pub(super) identity: StaffIdentity,
}

/// A question that was authorized.
pub(super) struct Question {
    pub(super) number: u64,
    pub(super) text: String,
    pub(super) authorization: i64,
}

struct Tools {
    state: AppState,
    asker: Asker,
    references: Arc<Mutex<References>>,
}

impl RunTools for Tools {
    fn run(&self, calls: Vec<Call>) -> Waiting<'_, Result<Vec<Ran>, ToolsFailure>> {
        Box::pin(async move {
            // A tool searches in turn with the search screens.
            let slot = self.state.search_slot().await;
            let state = self.state.clone();
            let asker = self.asker.clone();
            let references = Arc::clone(&self.references);
            spawn_blocking(move || {
                let _slot = slot;
                if !allowed(&state, &asker, &calls)? {
                    return Err(ToolsFailure::NotPermitted);
                }
                let mut references = references.lock().unwrap_or_else(PoisonError::into_inner);
                Toolbox {
                    index: &*state.inner.opac.index,
                    catalog: &*state.inner.opac.catalog,
                    listing: &*state.inner.staff_ports.listing,
                }
                .run(&mut references, calls)
            })
            .await
            .unwrap_or(Err(ToolsFailure::Unavailable))
        })
    }
}

/// Whether the session is still open and the stored account still may run these tools.
fn allowed(state: &AppState, asker: &Asker, calls: &[Call]) -> Result<bool, ToolsFailure> {
    let needed: Vec<Permission> = Tool::ALL
        .into_iter()
        .filter(|tool| calls.iter().any(|call| call.name == tool.name()))
        .map(Tool::permission)
        .chain([Permission::Assistant])
        .collect();
    let Some(identity) = state.inner.sessions.peek(&asker.session) else {
        return Ok(false);
    };
    if identity.id != asker.identity.id || needed.iter().any(|one| !identity.can(*one)) {
        return Ok(false);
    }
    let account = state
        .inner
        .staff
        .by_login(&identity.login)
        .map_err(|_| ToolsFailure::Unavailable)?;
    Ok(account.is_some_and(|account| {
        account.active
            && account.id == identity.id
            && needed.iter().all(|one| account.permissions.contains(one))
    }))
}

/// Puts something in the place of the question if the turn breaks.
struct Broken<'a> {
    talk: &'a Talk,
    turn: Option<AssistantTurn>,
}

impl Drop for Broken<'_> {
    fn drop(&mut self) {
        if let Some(turn) = self.turn.take() {
            self.talk.end(turn, None);
        }
    }
}

/// Answers `question` and leaves the answer in `talk`.
pub(super) async fn run(
    state: AppState,
    asker: Asker,
    talk: Arc<Talk>,
    mut model: Model,
    question: Question,
) {
    let blank = AssistantTurn {
        number: question.number,
        question: question.text.clone(),
        ..AssistantTurn::default()
    };
    let mut broken = Broken {
        talk: &talk,
        turn: Some(AssistantTurn {
            problem: Some(state.inner.i18n.get("assistant-failed-server")),
            ..blank.clone()
        }),
    };
    let tools = Tools {
        state: state.clone(),
        asker: asker.clone(),
        references: Arc::clone(&model.references),
    };
    let mut turn = Turn::default();
    let answering = answer(&mut *model.dialogue, &tools, &question.text, &mut turn);
    // At the ceiling `turn` keeps what was found, and says that it was cut.
    tokio::time::timeout(LIMIT, answering).await.ok();
    model.dialogue.close_turn(TURNS_SENT);
    let references = {
        let references = model.references.lock();
        references.unwrap_or_else(PoisonError::into_inner).clone()
    };
    let shared = Arc::clone(&talk);
    let drawn = spawn_blocking(move || {
        // The answer is there with or without this entry. Without it the use shows as
        // unfinished, which is what is known of it.
        shared
            .host()
            .finish(asker.identity.id, question.authorization, (&turn).into())
            .ok();
        draw(&state, &shared, &references, &turn, blank)
    })
    .await;
    if let Ok(drawn) = drawn {
        broken.turn = None;
        talk.end(drawn, Some(model));
    }
}

/// The turn as the panel shows it.
fn draw(
    state: &AppState,
    talk: &Talk,
    references: &References,
    turn: &Turn,
    blank: AssistantTurn,
) -> AssistantTurn {
    let t = &state.inner.i18n;
    let (text, named, problem) = match &turn.answer {
        Ok(text) => {
            let (text, named) = cited(text, references);
            (text, named, None)
        }
        Err(why) => (String::new(), Vec::new(), Some(t.get(problem(why)))),
    };
    let lines = turn.shown.iter().flat_map(|shown| match shown {
        Shown::Search(search) => search.records.clone(),
        Shown::Record(record) => {
            let mut lines = record.editions.clone();
            lines.push(record.line.clone());
            lines
        }
    });
    let mut records = talk.remember(lines, &named);
    if records.is_empty() {
        records = turn.shown.iter().rev().find_map(found).unwrap_or_default();
    }
    // Without the names a filter shows its number, so better no list of filters at all.
    let codes = state.inner.opac.catalog.codes().ok();
    let searches = turn.shown.iter().filter_map(|shown| match shown {
        Shown::Search(search) => Some(searched(search, t, codes.as_ref()?)),
        Shown::Record(_) => None,
    });
    AssistantTurn {
        paragraphs: text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect(),
        problem,
        records: records.iter().map(|line| record(line, t)).collect(),
        searches: searches.collect(),
        ..blank
    }
}

/// What one tool found, when it found something.
fn found(shown: &Shown) -> Option<Vec<RecordLine>> {
    match shown {
        Shown::Search(search) => (!search.records.is_empty()).then(|| search.records.clone()),
        Shown::Record(record) => Some(vec![record.line.clone()]),
    }
}

const fn problem(why: &NoAnswer) -> &'static str {
    match why {
        NoAnswer::Ceiling => "assistant-failed-ceiling",
        NoAnswer::Tools(ToolsFailure::NotPermitted) => "assistant-failed-permission",
        NoAnswer::Tools(ToolsFailure::Unavailable) => "assistant-failed-catalog",
        NoAnswer::Model(failure) => match failure.cause {
            AiCause::Network => "assistant-failed-network",
            AiCause::Limit => "assistant-failed-credit",
            AiCause::Key | AiCause::NotFound => "assistant-failed-settings",
            AiCause::Provider => "assistant-failed-provider",
            AiCause::Server => "assistant-failed-server",
        },
    }
}

fn record(line: &RecordLine, t: &I18n) -> AssistantRecord {
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    AssistantRecord {
        // The search by the record's own number, which opens its family in the catalog.
        href: format!("{}?q={}&in=record", facets::STAFF_LISTING, line.instance.0),
        title: line.title.clone(),
        contributor: line.contributor.clone(),
        date: line.date.clone(),
        items: if line.items == 0 {
            t.get("assistant-no-items")
        } else {
            t.get_numbers(
                "assistant-items",
                &[
                    ("items", number(line.items)),
                    ("available", number(line.available)),
                ],
            )
        },
    }
}

fn searched(search: &SearchShown, t: &I18n, codes: &CodeLists) -> AssistantSearch {
    let asked = facets::Asked {
        path: facets::STAFF_LISTING,
        query: &search.rows.first.text,
        rows: &search.rows,
        filters: &search.filters,
        years: search.years,
        acquired: None,
        sort: search.sort,
    };
    let mut understood = Vec::new();
    if search.rows.is_box() && search.rows.first.has_text() {
        understood.push((t.get("search-field-any"), search.rows.first.text.clone()));
    }
    understood.extend(
        facets::chips(asked, &search.filters, t, codes)
            .into_iter()
            .map(|chip| (t.get(chip.facet_key), chip.label)),
    );
    AssistantSearch {
        understood,
        total: search.total,
        approximate: search.approximate,
        href: asked.url(),
    }
}
