// SPDX-License-Identifier: GPL-3.0-or-later
//! One turn on the server: it runs apart from the request that asked, so leaving the page
//! neither loses the answer nor leaves the audit without its end.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use elzevir_app::ai_control::{AiCause, Waiting};
use elzevir_app::assistant::guide::{DeskCounts, Place};
use elzevir_app::assistant::tools::{Tool, Toolbox};
use elzevir_app::assistant::{
    Call, ItemSide, NoAnswer, OnScreen, PatronSide, Progress, Ran, RecordLine, RecordShown,
    References, ReportPrepared, ReportShown, ReportSide, RunTools, SearchShown, Shown, TURNS_SENT,
    ToolsFailure, Turn, about, answer, cited,
};
use elzevir_app::catalog::CodeLists;
use elzevir_app::staff::{Permission, StaffIdentity};
use elzevir_app::staff_preferences::{ListViews, Preferences};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    AssistantHolding, AssistantPlace, AssistantRead, AssistantRecord, AssistantSearch,
    AssistantTurn, I18n,
};
use tokio::task::spawn_blocking;

use super::guide::Guide;
use super::proposal::{Card, Content, lacks};
use super::talk::{Begun, Talk, paragraphs};
use super::{deposit, edit, name, patron, renewal};
use crate::catalog::count_key;
use crate::circulation::{desk_at, now};
use crate::hub_pages::desk_counts;
use crate::patrons::shown as shown_day;
use crate::report_studio::{Shelf, assistant_card, assistant_new_card};
use crate::session::ActiveSession;
use crate::staff_bar::waits_holds;
use crate::{AppState, facets};

/// The ceiling of time of a turn (item 3).
const LIMIT: Duration = Duration::from_mins(2);
/// Groups of Items a card shows.
const HOLDINGS: usize = 6;

/// The person who asked, and the session that must still be theirs at each tool.
#[derive(Clone)]
pub(super) struct Asker {
    pub(super) session: String,
    /// The branch chosen in the session.
    pub(super) branch: Option<i64>,
    pub(super) identity: StaffIdentity,
}

/// A question that was authorized.
pub(super) struct Question {
    pub(super) text: String,
    pub(super) open: Option<Open>,
    pub(super) patron: Option<PatronId>,
    pub(super) authorization: i64,
}

/// What was open on the screen and goes with the question.
#[derive(Clone)]
pub(super) enum Open {
    /// A record, which was there a moment ago, and its title.
    Record(InstanceId, String),
    /// A screen, by its name.
    Screen(String),
}

impl Open {
    /// What the person calls it.
    pub(super) fn name(&self) -> String {
        match self {
            Self::Record(_, name) | Self::Screen(name) => name.clone(),
        }
    }
}

impl Asker {
    /// The session as the checks of a permission and the texts read it.
    pub(super) fn session_of(&self, identity: StaffIdentity) -> ActiveSession {
        ActiveSession {
            identity,
            // No access test reads this.
            csrf: String::new(),
            branch: self.branch,
            // The assistant sets nothing aside.
            desk: None,
            preferences: Preferences::default(),
            lists: ListViews::new(),
            // The patron being served is never known here (assistant.md, section 6).
            serving: None,
            kept_due: None,
        }
    }
}

fn lock(references: &Mutex<References>) -> MutexGuard<'_, References> {
    // A reference is given whole, or not at all.
    references.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Tools {
    state: AppState,
    asker: Asker,
    references: Arc<Mutex<References>>,
    /// Whether the library accepts questions about patrons.
    patrons: bool,
}

impl RunTools for Tools {
    fn run(&self, calls: Vec<Call>) -> Waiting<'_, Result<Vec<Ran>, ToolsFailure>> {
        Box::pin(async move {
            // A tool searches in turn with the search screens.
            let slot = self.state.search_slot().await;
            let state = self.state.clone();
            let asker = self.asker.clone();
            let references = Arc::clone(&self.references);
            let session = asker.session_of(asker.identity.clone());
            let desk = if self.patrons {
                desk_at(&state, &session, None).await
            } else {
                None
            };
            let counts = if calls
                .iter()
                .any(|call| call.name == Tool::DeskCounts.name())
            {
                // The permission was checked when the question came, and again below.
                desk_counts(&state, &session).await
            } else {
                DeskCounts::default()
            };
            let patrons = self.patrons;
            spawn_blocking(move || {
                let _slot = slot;
                let identity = allowed(&state, &asker, &calls)?;
                let actor = identity.id;
                let session = asker.session_of(identity);
                let now = now(&state);
                let side = match (state.patrons.as_deref(), state.loans.as_deref()) {
                    (Some(desk_of_patrons), Some(loans)) if patrons => Some(PatronSide {
                        patrons: desk_of_patrons,
                        loans,
                        actor,
                        branch: desk,
                        now: &now,
                    }),
                    _ => None,
                };
                let studio = state.reports.as_deref().map(|reader| Shelf {
                    t: &state.inner.i18n,
                    reader,
                    identity: &session.identity,
                    modules: state.module_switches(),
                });
                let mut references = lock(&references);
                Toolbox {
                    today: now.date(),
                    index: &*state.inner.opac.index,
                    catalog: &*state.inner.opac.catalog,
                    listing: &*state.inner.staff_ports.listing,
                    guide: &Guide {
                        state: &state,
                        session: &session,
                        desk: counts,
                    },
                    patrons: side,
                    items: state.loans.as_deref().map(|loans| ItemSide {
                        loans,
                        sees_holds: waits_holds(&state, &session),
                    }),
                    editing: edit::side(&state.inner.staff_ports),
                    deposits: deposit::side(&state, &session.identity),
                    reports: studio.as_ref().map(|shelf| ReportSide {
                        shelf,
                        today: now.date(),
                        permissions: &session.identity.permissions,
                    }),
                }
                .run(&mut references, calls)
            })
            .await
            .unwrap_or(Err(ToolsFailure::Unavailable))
        })
    }
}

/// Who asks, when they still may run these tools.
fn allowed(state: &AppState, asker: &Asker, calls: &[Call]) -> Result<StaffIdentity, ToolsFailure> {
    let needed = Tool::ALL
        .into_iter()
        .filter(|tool| calls.iter().any(|call| call.name == tool.name()))
        .map(Tool::permission);
    // The use of the assistant first: without it, no other permission matters.
    let needed: Vec<Permission> = [Permission::Assistant].into_iter().chain(needed).collect();
    still_may(state, asker, &needed)
}

/// Who asks, as the session has them now, when it is still open and the stored account
/// still has every permission of `needed`.
pub(super) fn still_may(
    state: &AppState,
    asker: &Asker,
    needed: &[Permission],
) -> Result<StaffIdentity, ToolsFailure> {
    let lacking = |has: &dyn Fn(Permission) -> bool| {
        let first = needed.iter().copied().find(|one| !has(*one));
        first.map_or(Ok(()), |one| Err(ToolsFailure::NotPermitted(one)))
    };
    let out = ToolsFailure::NotPermitted(Permission::Assistant);
    let identity = state.inner.sessions.peek(&asker.session);
    let identity = identity
        .filter(|identity| identity.id == asker.identity.id)
        .ok_or(out)?;
    lacking(&|one| identity.can(one))?;
    let account = state
        .inner
        .staff
        .by_login(&identity.login)
        .map_err(|_| ToolsFailure::Unavailable)?;
    let account = account
        .filter(|account| account.active && account.id == identity.id)
        .ok_or(out)?;
    lacking(&|one| account.permissions.contains(&one))?;
    Ok(identity)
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
    begun: Begun,
    question: Question,
) {
    let Begun {
        number,
        mut model,
        mut stop,
    } = begun;
    let blank = AssistantTurn {
        number,
        question: question.text.clone(),
        about: question.open.as_ref().map(Open::name),
        patron: question.patron.is_some(),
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
        patrons: talk.host().patrons(),
    };
    let text = match &question.open {
        Some(Open::Record(record, _)) => {
            let reference = lock(&model.references).of(*record);
            about(&question.text, OnScreen::Record(&reference))
        }
        Some(Open::Screen(name)) => about(&question.text, OnScreen::Screen(name)),
        None => question.text,
    };
    let text = match question.patron {
        Some(patron) => {
            let reference = lock(&model.references).of_patron(patron);
            about(&text, OnScreen::Patron(&reference))
        }
        None => text,
    };
    let mut turn = Turn::default();
    let hear = |progress: Progress<'_>| talk.hear(progress);
    // At the ceiling `turn` keeps what was found, and says that it was cut.
    let stopped = tokio::select! {
        biased;
        Ok(()) = &mut stop => true,
        _ = tokio::time::timeout(
            LIMIT,
            answer(&mut *model.dialogue, &tools, &text, &mut turn, &hear),
        ) => false,
    };
    if stopped {
        turn.stop();
    }
    model.dialogue.close_turn(TURNS_SENT);
    let session = asker.session_of(asker.identity.clone());
    let mut cards = Vec::new();
    for one in patron::read(&turn.shown) {
        if let Some(card) = patron::draw(&state, &session, one).await {
            cards.push(talk.keep_card(card));
        }
    }
    let proposals = propose(&state, &session, &talk, &turn.shown).await;
    let blank = AssistantTurn {
        patrons: cards,
        proposals,
        ..blank
    };
    let references = lock(&model.references).clone();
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

/// Leaves in `talk` what the turn prepared for the person to confirm, and gives their
/// numbers.
async fn propose(
    state: &AppState,
    session: &ActiveSession,
    talk: &Talk,
    shown: &[Shown],
) -> Vec<u64> {
    let t = &state.inner.i18n;
    let mut proposals = Vec::new();
    for one in renewal::prepared(shown) {
        let card = renewal::draw(state, session, &one).await;
        let made = one.read_at.timestamp();
        proposals.push(talk.propose(Card::Renewal(card), Content::Renewal(Box::new(one)), made));
    }
    let made = now(state);
    let edits = edit::prepared(shown).into_iter().map(|one| {
        let card = Card::Edit(edit::draw(t, &one, &made));
        (card, Content::Edit(Box::new(one)))
    });
    let names = name::prepared(shown).into_iter().map(|one| {
        let card = Card::Name(name::draw(t, &one, &made));
        (card, Content::Name(Box::new(one)))
    });
    let deposits = deposit::prepared(shown).into_iter().map(|one| {
        let card = Card::Deposit(deposit::draw(t, &one, &made));
        (card, Content::Deposit(Box::new(one)))
    });
    for (card, content) in edits.chain(names).chain(deposits) {
        proposals.push(talk.propose(card, content, made.timestamp()));
    }
    proposals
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
    let (cited, problem) = match &turn.answer {
        Ok(text) => (cited(text, references), None),
        Err(why) => (
            cited(&turn.written, references),
            problem(why, talk.host().destination().own_key).map(|key| t.get(key)),
        ),
    };
    let lines = turn.shown.iter().flat_map(|shown| match shown {
        Shown::Search(search) => search.records.clone(),
        Shown::Record(record) => {
            let mut lines = record.editions.clone();
            lines.push(record.line.clone());
            lines
        }
        Shown::Patron(_)
        | Shown::Renewal(_)
        | Shown::Edit(_)
        | Shown::Name(_)
        | Shown::Deposit(_)
        | Shown::Report(_)
        | Shown::NewReport(_) => Vec::new(),
    });
    let mut records = talk.remember(lines, &cited.records);
    // An answer about the system is not about what a search found on the way.
    let reports = opened(&turn.shown);
    let new = prepared(&turn.shown);
    if records.is_empty() && cited.places.is_empty() && reports.is_empty() && new.is_none() {
        records = turn.shown.iter().rev().find_map(found).unwrap_or_default();
    }
    // Without the names a filter shows its number, so better no list of filters at all.
    let codes = state.inner.opac.catalog.codes().ok();
    let searches = turn.shown.iter().filter_map(|shown| match shown {
        Shown::Search(search) => Some(searched(search, t, codes.as_ref()?)),
        _ => None,
    });
    AssistantTurn {
        paragraphs: paragraphs(&cited.text),
        problem,
        stopped: turn.answer == Err(NoAnswer::Stopped),
        records: records
            .iter()
            .map(|line| record(line, read(turn, line).as_ref(), t))
            .collect(),
        // The card of a report already leads to it.
        places: (cited.places.into_iter())
            .filter(|place| !reports.iter().any(|one| one.place == *place))
            .map(place)
            .collect(),
        reports: reports.iter().map(|one| assistant_card(t, one)).collect(),
        new_report: new.map(|one| assistant_new_card(t, one)),
        searches: searches.collect(),
        ..blank
    }
}

/// The reports a turn left to open, each as it was last asked for.
fn opened(shown: &[Shown]) -> Vec<ReportShown> {
    let mut reports: Vec<ReportShown> = Vec::new();
    for one in shown {
        if let Shown::Report(report) = one {
            reports.retain(|other| other.id != report.id);
            reports.push((**report).clone());
        }
    }
    reports
}

/// The new report of a turn, as it was last written.
fn prepared(shown: &[Shown]) -> Option<&ReportPrepared> {
    shown.iter().rev().find_map(|one| match one {
        Shown::NewReport(report) => Some(&**report),
        _ => None,
    })
}

fn place(place: Place) -> AssistantPlace {
    AssistantPlace {
        href: place.href,
        name: place.name,
        area: place.area,
    }
}

/// What one tool found, when it found something.
fn found(shown: &Shown) -> Option<Vec<RecordLine>> {
    match shown {
        Shown::Search(search) => (!search.records.is_empty()).then(|| search.records.clone()),
        Shown::Record(record) => Some(vec![record.line.clone()]),
        Shown::Patron(_)
        | Shown::Renewal(_)
        | Shown::Edit(_)
        | Shown::Name(_)
        | Shown::Deposit(_)
        | Shown::Report(_)
        | Shown::NewReport(_) => None,
    }
}

/// Why there is no answer. A person who stopped it knows why.
const fn problem(why: &NoAnswer, own_key: bool) -> Option<&'static str> {
    Some(match why {
        NoAnswer::Stopped => return None,
        NoAnswer::Ceiling => "assistant-failed-ceiling",
        NoAnswer::Tools(ToolsFailure::NotPermitted(permission)) => lacks(*permission),
        NoAnswer::Tools(ToolsFailure::Unavailable) => "assistant-failed-reading",
        NoAnswer::Model(failure) => match failure.cause {
            AiCause::Network => "assistant-failed-network",
            AiCause::Limit if own_key => "assistant-failed-credit-own",
            AiCause::Limit => "assistant-failed-credit",
            AiCause::Key | AiCause::NotFound if own_key => "assistant-failed-settings-own",
            AiCause::Key | AiCause::NotFound => "assistant-failed-settings",
            AiCause::Provider => "assistant-failed-provider",
            AiCause::Server => "assistant-failed-server",
        },
    })
}

/// The record as this turn read it, if it did: whole when it was read whole, or else with
/// each of the Items that were asked for one by one.
fn read(turn: &Turn, line: &RecordLine) -> Option<RecordShown> {
    let mut readings = turn.shown.iter().rev().filter_map(|shown| match shown {
        Shown::Record(record) if record.line.instance == line.instance => Some(&**record),
        _ => None,
    });
    let mut read = readings.next()?.clone();
    for other in readings {
        if whole(&read) {
            break;
        }
        if whole(other) {
            return Some(other.clone());
        }
        for holding in &other.holdings {
            if !read.holdings.contains(holding) {
                read.holdings.push(holding.clone());
            }
        }
    }
    Some(read)
}

fn whole(read: &RecordShown) -> bool {
    read.holdings.iter().map(|one| one.items).sum::<usize>() >= read.line.items
}

fn holdings(record: &RecordShown, t: &I18n) -> AssistantRead {
    let shown = record.holdings.iter().take(HOLDINGS).map(|one| {
        let count = u64::try_from(one.items).unwrap_or(u64::MAX);
        AssistantHolding {
            place: match &one.location {
                Some(location) => format!("{} · {location}", one.branch),
                None => one.branch.clone(),
            },
            call_number: one.call_number.clone(),
            state: t.get_numbers(count_key(one.signal), &[("count", count)]),
            due: one
                .due
                .map(|day| t.get_with("assistant-due", "date", &shown_day(t, day))),
        }
    });
    AssistantRead {
        publisher: record.publisher.clone(),
        holdings: shown.collect(),
        more: record.holdings.len().saturating_sub(HOLDINGS),
    }
}

fn record(line: &RecordLine, read: Option<&RecordShown>, t: &I18n) -> AssistantRecord {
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
        read: read.map(|read| holdings(read, t)),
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
        incomplete: None,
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
