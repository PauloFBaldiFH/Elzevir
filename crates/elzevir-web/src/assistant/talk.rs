// SPDX-License-Identifier: GPL-3.0-or-later
//! One conversation, kept in memory with the staff session (docs/specs/interface/
//! assistant.md, section 4).

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use elzevir_app::assistant::host::{AssistantHost, TurnRefusal};
use elzevir_app::assistant::{ModelDialogue, RecordLine, References};
use elzevir_web_templates::AssistantTurn;
use tokio::sync::watch;

/// Turns the panel keeps (item 9).
const TURNS_SHOWN: usize = 20;
/// Without a question for this long, the conversation ends (item 6).
const IDLE: Duration = Duration::from_mins(30);

/// The dialogue and what its references mean. A turn takes it and puts it back.
pub(super) struct Model {
    pub(super) dialogue: Box<dyn ModelDialogue>,
    pub(super) references: Arc<Mutex<References>>,
}

#[derive(Default)]
struct Inner {
    turns: VecDeque<AssistantTurn>,
    // Absent while a turn runs, and after one that broke.
    model: Option<Model>,
    running: Option<u64>,
    asked: u64,
    /// Every record shown, for the answers that name one again.
    known: BTreeMap<i64, RecordLine>,
}

/// A conversation. The turn that runs holds it too, so it can end after the person has
/// started another one or left.
pub(crate) struct Talk {
    host: Arc<dyn AssistantHost>,
    inner: Mutex<Inner>,
    used: Mutex<Instant>,
    /// The number of the last turn that ended.
    ended: watch::Sender<u64>,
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
            ended: watch::Sender::new(0),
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

    pub(super) fn turns(&self) -> Vec<AssistantTurn> {
        self.lock().turns.iter().cloned().collect()
    }

    /// Takes the dialogue for a question, which shows at once as waiting.
    pub(super) fn begin(&self, question: &str) -> Result<(u64, Model), NotStarted> {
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
        inner.running = Some(number);
        inner.turns.push_back(AssistantTurn {
            number,
            question: question.to_owned(),
            waiting: true,
            ..AssistantTurn::default()
        });
        if inner.turns.len() > TURNS_SHOWN {
            inner.turns.pop_front();
        }
        *self.last_used() = Instant::now();
        Ok((number, model))
    }

    /// Takes back a question that was refused before anything was sent.
    pub(super) fn withdraw(&self, number: u64, model: Model) {
        let mut inner = self.lock();
        if inner.running == Some(number) {
            inner.running = None;
            inner.model = Some(model);
            inner.turns.retain(|turn| turn.number != number);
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

    /// Puts an answer in the place of its question. Without a model the next question
    /// starts another dialogue.
    pub(super) fn end(&self, turn: AssistantTurn, model: Option<Model>) {
        let number = turn.number;
        {
            let mut inner = self.lock();
            if inner.running != Some(number) {
                return;
            }
            inner.running = None;
            inner.model = model;
            if let Some(waiting) = inner.turns.iter_mut().find(|one| one.number == number) {
                *waiting = turn;
            }
        }
        *self.last_used() = Instant::now();
        self.ended.send_replace(number);
    }

    /// Waits until no question is being answered, for at most `limit`.
    pub(super) async fn answered(&self, limit: Duration) -> bool {
        let mut ended = self.ended.subscribe();
        tokio::time::timeout(limit, async {
            while self.is_running() {
                // The sender lives in `self`.
                if ended.changed().await.is_err() {
                    break;
                }
            }
        })
        .await
        .is_ok()
    }
}
