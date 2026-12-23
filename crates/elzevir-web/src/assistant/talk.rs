// SPDX-License-Identifier: GPL-3.0-or-later
//! One conversation, kept in memory with the staff session (docs/specs/interface/
//! assistant.md, section 4).

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use elzevir_app::assistant::host::{AssistantHost, TurnRefusal};
use elzevir_app::assistant::proposal::{Proposal, Standing};
use elzevir_app::assistant::{ModelDialogue, Progress, RecordLine, References, so_far};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{AssistantLive, AssistantTurn, I18n};
use jiff::Timestamp;
use tokio::sync::{oneshot, watch};

use super::proposal::{Card, Content, Outcome};

/// Turns the panel keeps (item 9).
const TURNS_SHOWN: usize = 20;
/// Without a question for this long, the conversation ends (item 6).
const IDLE: Duration = Duration::from_mins(30);

/// The dialogue and what its references mean. A turn takes it and puts it back.
pub(super) struct Model {
    pub(super) dialogue: Box<dyn ModelDialogue>,
    pub(super) references: Arc<Mutex<References>>,
}

/// The turn that runs.
struct Running {
    number: u64,
    /// The message that says what it waits for.
    doing: &'static str,
    /// The text so far, still with its marks.
    written: String,
    stop: Option<oneshot::Sender<()>>,
}

/// A question that took the dialogue.
pub(super) struct Begun {
    pub(super) number: u64,
    pub(super) model: Model,
    /// Resolves when the person asks to stop.
    pub(super) stop: oneshot::Receiver<()>,
}

/// The text of an answer as paragraphs.
pub(super) fn paragraphs(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// An operation prepared for the person, and what came of it.
struct Proposed {
    card: Card,
    held: Proposal<Content>,
    outcome: Outcome,
}

#[derive(Default)]
struct Inner {
    turns: VecDeque<AssistantTurn>,
    // Absent while a turn runs, and after one that broke.
    model: Option<Model>,
    running: Option<Running>,
    asked: u64,
    /// Every record shown, for the answers that name one again.
    known: BTreeMap<i64, RecordLine>,
    /// The cards of the patrons, by the numbers the turns name. The conversation itself
    /// has only the numbers (section 5.6, item 7).
    cards: BTreeMap<u64, String>,
    /// The proposals, numbered with the cards.
    proposals: BTreeMap<u64, Proposed>,
    drawn: u64,
}

impl Inner {
    fn runs(&self, number: u64) -> bool {
        self.running
            .as_ref()
            .is_some_and(|one| one.number == number)
    }
}

/// A conversation. The turn that runs holds it too, so it can end after the person has
/// started another one or left.
pub(crate) struct Talk {
    host: Arc<dyn AssistantHost>,
    inner: Mutex<Inner>,
    used: Mutex<Instant>,
    /// Goes up with everything new to show in the turn that runs, and when it ends.
    /// Changes only under the lock of `inner`.
    news: watch::Sender<u64>,
}

/// Why a question did not start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NotStarted {
    /// Another one is being answered.
    Busy,
    /// The model in service cannot make a dialogue.
    Refused(TurnRefusal),
}

impl Talk {
    pub(super) fn new(host: Arc<dyn AssistantHost>) -> Self {
        Self {
            host,
            inner: Mutex::default(),
            used: Mutex::new(Instant::now()),
            news: watch::Sender::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // Each change below is whole before the lock is left.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn last_used(&self) -> MutexGuard<'_, Instant> {
        self.used.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn host(&self) -> &Arc<dyn AssistantHost> {
        &self.host
    }

    /// Whether this conversation may go on with the model in service.
    pub(super) fn goes_on(&self, host: &Arc<dyn AssistantHost>) -> bool {
        Arc::ptr_eq(&self.host, host) && (self.is_running() || self.last_used().elapsed() < IDLE)
    }

    pub(super) fn is_running(&self) -> bool {
        self.lock().running.is_some()
    }

    /// Whether anything was asked.
    pub(super) fn is_empty(&self) -> bool {
        self.lock().turns.is_empty()
    }

    pub(super) fn turns(&self, t: &I18n) -> Vec<AssistantTurn> {
        let inner = self.lock();
        let mut turns: Vec<AssistantTurn> = inner.turns.iter().cloned().collect();
        if let (Some(running), Some(last)) = (&inner.running, turns.last_mut()) {
            last.live = Some(self.live(running, t));
        }
        turns
    }

    fn live(&self, running: &Running, t: &I18n) -> AssistantLive {
        AssistantLive {
            seen: *self.news.borrow(),
            doing: t.get(running.doing),
            paragraphs: paragraphs(&so_far(&running.written)),
        }
    }

    /// Shows how the turn that runs goes.
    pub(super) fn hear(&self, progress: Progress<'_>) {
        let mut inner = self.lock();
        let Some(running) = &mut inner.running else {
            return;
        };
        if let Progress::Text(piece) = progress {
            running.written.push_str(piece);
        } else {
            running.written.clear();
        }
        running.doing = match progress {
            Progress::Queued => "assistant-queued",
            Progress::Tools => "assistant-searching",
            Progress::Thinking | Progress::Text(_) => "assistant-waiting",
        };
        self.news.send_modify(|news| *news += 1);
    }

    /// Asks the turn that runs to stop. Without one there is nothing to do.
    pub(super) fn stop(&self) {
        let stop = self.lock().running.as_mut().and_then(|one| one.stop.take());
        if let Some(stop) = stop {
            // A turn that has just ended no longer listens.
            stop.send(()).ok();
        }
    }

    /// Takes the dialogue for a question, which shows at once as waiting.
    pub(super) fn begin(
        &self,
        question: &str,
        about: Option<String>,
        patron: bool,
    ) -> Result<Begun, NotStarted> {
        let mut inner = self.lock();
        if inner.running.is_some() {
            return Err(NotStarted::Busy);
        }
        let model = match inner.model.take() {
            Some(model) => model,
            None => Model {
                dialogue: self.host.dialogue().map_err(NotStarted::Refused)?,
                references: Arc::default(),
            },
        };
        inner.asked += 1;
        let number = inner.asked;
        let (stop, stopped) = oneshot::channel();
        inner.running = Some(Running {
            number,
            doing: "assistant-waiting",
            written: String::new(),
            stop: Some(stop),
        });
        inner.turns.push_back(AssistantTurn {
            number,
            question: question.to_owned(),
            about,
            patron,
            ..AssistantTurn::default()
        });
        if inner.turns.len() > TURNS_SHOWN
            && let Some(old) = inner.turns.pop_front()
        {
            for card in old.patrons {
                inner.cards.remove(&card);
            }
            for proposal in old.proposals {
                inner.proposals.remove(&proposal);
            }
        }
        *self.last_used() = Instant::now();
        Ok(Begun {
            number,
            model,
            stop: stopped,
        })
    }

    /// Takes back a question that was refused before anything was sent.
    pub(super) fn withdraw(&self, begun: Begun) {
        let mut inner = self.lock();
        if inner.runs(begun.number) {
            inner.running = None;
            inner.model = Some(begun.model);
            inner.turns.retain(|turn| turn.number != begun.number);
            self.news.send_modify(|news| *news += 1);
        }
    }

    /// What was shown of these records, now or before in this conversation.
    pub(super) fn remember(
        &self,
        lines: impl IntoIterator<Item = RecordLine>,
        named: &[elzevir_domain::catalog::InstanceId],
    ) -> Vec<RecordLine> {
        let known = &mut self.lock().known;
        for line in lines {
            known.insert(line.instance.0, line);
        }
        named
            .iter()
            .filter_map(|id| known.get(&id.0).cloned())
            .collect()
    }

    /// Keeps the card of a patron, and gives its number.
    pub(super) fn keep_card(&self, html: String) -> u64 {
        let mut inner = self.lock();
        inner.drawn += 1;
        let number = inner.drawn;
        inner.cards.insert(number, html);
        number
    }

    /// The card with this number, while its turn is on the screen.
    pub(super) fn card(&self, number: u64) -> Option<String> {
        self.lock().cards.get(&number).cloned()
    }

    /// Keeps what was read at `made` for the person to confirm, and gives its number.
    pub(super) fn propose(&self, card: Card, content: Content, made: Timestamp) -> u64 {
        let mut inner = self.lock();
        inner.drawn += 1;
        let number = inner.drawn;
        let proposed = Proposed {
            card,
            held: Proposal::new(content, made),
            outcome: Outcome::default(),
        };
        inner.proposals.insert(number, proposed);
        number
    }

    /// The permission a proposal takes, while its turn is on the screen.
    pub(super) fn permission(&self, number: u64) -> Option<Permission> {
        let inner = self.lock();
        let one = inner.proposals.get(&number)?;
        Some(one.held.content().permission())
    }

    /// The card of a proposal, where it is at `now`, and what it did.
    pub(super) fn proposal(
        &self,
        number: u64,
        now: Timestamp,
    ) -> Option<(Card, Standing, Outcome)> {
        let inner = self.lock();
        let one = inner.proposals.get(&number)?;
        let standing = one.held.standing(now);
        Some((one.card.clone(), standing, one.outcome.clone()))
    }

    /// What to do, for the first confirmation of a proposal still valid.
    pub(super) fn confirm(&self, number: u64, now: Timestamp) -> Option<Content> {
        let mut inner = self.lock();
        let taken = inner.proposals.get_mut(&number)?.held.confirm(now);
        let taken = taken.cloned();
        drop(inner);
        *self.last_used() = Instant::now();
        taken
    }

    /// Gives up a proposal that waits.
    pub(super) fn discard(&self, number: u64, now: Timestamp) {
        if let Some(one) = self.lock().proposals.get_mut(&number) {
            one.held.discard(now);
        }
    }

    /// Ends what [`Self::confirm`] began with what it did.
    pub(super) fn finish(&self, number: u64, outcome: Outcome) {
        if let Some(one) = self.lock().proposals.get_mut(&number) {
            one.held.finish();
            one.outcome = outcome;
        }
    }

    /// Puts an answer in the place of its question. Without a model the next question
    /// starts another dialogue.
    pub(super) fn end(&self, turn: AssistantTurn, model: Option<Model>) {
        let number = turn.number;
        {
            let mut inner = self.lock();
            if !inner.runs(number) {
                return;
            }
            inner.running = None;
            inner.model = model;
            if let Some(waiting) = inner.turns.iter_mut().find(|one| one.number == number) {
                *waiting = turn;
            }
            self.news.send_modify(|news| *news += 1);
        }
        *self.last_used() = Instant::now();
    }

    /// Waits until no question is being answered, or there is something newer to show than
    /// the piece `seen`, for at most `limit`. `Err` has that piece, if there is one.
    pub(super) async fn answered(
        &self,
        seen: u64,
        limit: Duration,
        t: &I18n,
    ) -> Result<(), Option<AssistantLive>> {
        let mut news = self.news.subscribe();
        let waiting = async {
            loop {
                news.mark_unchanged();
                {
                    let inner = self.lock();
                    let Some(running) = &inner.running else {
                        return Ok(());
                    };
                    if *self.news.borrow() > seen {
                        return Err(Some(self.live(running, t)));
                    }
                }
                // The sender lives in `self`.
                if news.changed().await.is_err() {
                    return Ok(());
                }
            }
        };
        tokio::time::timeout(limit, waiting)
            .await
            .unwrap_or(Err(None))
    }
}
