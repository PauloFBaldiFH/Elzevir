// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff assistant (docs/specs/interface/assistant.md, sections 4 and 5).
//!
//! A model understands the question and asks for tools from a closed list. Elzevir runs
//! them, decides what goes back to the model and what goes to the screen, and keeps the
//! two apart. Nothing here writes, and nothing here reaches the network: the model is a
//! port that the binary implements.

use std::collections::BTreeSet;

use elzevir_domain::catalog::InstanceId;
use serde_json::{Map, Value};

use crate::ai_control::{AiCause, AiFailure, Waiting};
use crate::capture_usage::ReportedUsage;

pub mod audit;
pub mod host;
mod record;
mod search;
pub mod tools;

#[cfg(test)]
mod tests;

pub use record::{Holding, RecordShown};
pub use search::{RecordLine, SearchShown};

use audit::TurnOutcome;
use tools::Tool;

/// Rounds of tool calls in one turn.
pub const MAX_ROUNDS: usize = 4;
/// Turns the model receives again.
pub const TURNS_SENT: usize = 6;
/// Longest question, in characters.
pub const MAX_QUESTION: usize = 2_000;
/// Output limit of each step, which also counts the reasoning of the model.
pub const STEP_TOKENS: u32 = 4_096;
/// Tokens after which a turn makes no further step.
const TURN_TOKENS: u64 = 100_000;

/// The trusted instructions of every conversation.
pub const INSTRUCTIONS: &str = include_str!("instructions.txt");

/// The model's request to run a tool. No Debug, since the arguments carry what was asked.
pub struct Call {
    /// The provider's identifier, returned with the outcome.
    pub id: String,
    /// The tool's name.
    pub name: String,
    /// What the model wrote. It proves nothing until a tool decodes it.
    pub arguments: Map<String, Value>,
}

/// What goes back to the model for one call. No Debug on purpose.
pub struct Output {
    /// The call it answers.
    pub call: String,
    /// The outcome, or why there is none, as JSON.
    pub content: String,
    /// Whether the call was refused.
    pub refused: bool,
}

/// The next step of the model. No Debug, since it carries what was said.
pub enum Step {
    /// The turn ended with this text, which is never trusted as anything but text.
    Answer(String),
    /// The model waits for these tools.
    Calls(Vec<Call>),
}

/// A step and what it cost.
pub struct Stepped {
    /// The step.
    pub step: Step,
    /// As the provider reported it.
    pub usage: Option<ReportedUsage>,
}

/// What a turn is doing, for whoever waits for it. No Debug, since it carries what the
/// model wrote.
#[derive(Clone, Copy)]
pub enum Progress<'a> {
    /// Other questions of the institution come first.
    Queued,
    /// The model has the question, or what the tools found.
    Thinking,
    /// The next piece of the text, which is provisional until the turn ends.
    Text(&'a str),
    /// The tools run. The text before them was a note of the model to itself.
    Tools,
}

/// A step that did not happen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StepFailure {
    /// Why, for the person and for whoever looks after the server.
    pub failure: AiFailure,
    /// Whether the request never left this server.
    pub nothing_sent: bool,
}

/// One conversation with one model, kept in memory by whoever implements it.
pub trait ModelDialogue: Send {
    /// Opens a turn. An open one is dropped first.
    ///
    /// # Errors
    /// Refuses a question the model cannot receive.
    fn ask(&mut self, question: &str) -> Result<(), StepFailure>;

    /// Sends what is due and waits for the model, telling `hear` how it goes.
    ///
    /// # Errors
    /// Says why there is no step. The dialogue is as it was.
    fn step<'a>(
        &'a mut self,
        hear: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Stepped, StepFailure>>;

    /// Hands over the outcome of every call of the last step.
    ///
    /// # Errors
    /// Refuses outcomes that do not match the calls.
    fn give(&mut self, outputs: Vec<Output>) -> Result<(), StepFailure>;

    /// Ends the turn: drops it when it has no answer, and forgets all but the last
    /// `keep` turns.
    fn close_turn(&mut self, keep: usize);
}

/// The records a conversation has named, as the model knows them: `r1`, `r2`.
#[derive(Clone, Debug, Default)]
pub struct References(Vec<InstanceId>);

impl References {
    /// The reference of a record, new or not.
    pub fn of(&mut self, instance: InstanceId) -> String {
        let place = self.0.iter().position(|known| *known == instance);
        let place = place.unwrap_or_else(|| {
            self.0.push(instance);
            self.0.len() - 1
        });
        format!("r{}", place + 1)
    }

    /// The record of a reference this conversation gave.
    #[must_use]
    pub fn record(&self, reference: &str) -> Option<InstanceId> {
        let digits = reference.strip_prefix('r')?;
        if digits.starts_with('0') || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let place = digits.parse::<usize>().ok()?.checked_sub(1)?;
        self.0.get(place).copied()
    }
}

/// What a tool leaves for the screen. The model never receives it, and the screen never
/// receives what the model did.
#[derive(Clone, Debug)]
pub enum Shown {
    /// A search and one page of what it found.
    Search(SearchShown),
    /// One record.
    Record(Box<RecordShown>),
}

/// A tool that ran, or that was refused.
pub struct Ran {
    /// The tool.
    pub tool: Tool,
    /// For the model.
    pub output: Output,
    /// For the screen.
    pub shown: Option<Shown>,
}

/// Why the tools could not run at all.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToolsFailure {
    /// The account may not use the assistant or the tool any more.
    NotPermitted,
    /// The catalog or the index could not be read.
    Unavailable,
}

/// Runs the calls of one step, with the operator's permissions checked again.
pub trait RunTools: Send + Sync {
    /// The outcomes, in the order of the calls.
    ///
    /// # Errors
    /// Says why none of them ran.
    fn run(&self, calls: Vec<Call>) -> Waiting<'_, Result<Vec<Ran>, ToolsFailure>>;
}

/// Why a turn has no answer of the model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NoAnswer {
    /// The provider or the connection failed.
    Model(AiFailure),
    /// The tools could not run.
    Tools(ToolsFailure),
    /// The turn reached its ceiling of steps, of tokens or of time.
    Ceiling,
    /// The person stopped it.
    Stopped,
}

/// A finished turn.
pub struct Turn {
    /// The model's text, still with its marks, or why there is none.
    pub answer: Result<String, NoAnswer>,
    /// Without an answer, the text written until then that may still be shown.
    pub written: String,
    /// What the tools left for the screen, in order, also when there is no answer.
    pub shown: Vec<Shown>,
    /// The tools that ran, in order.
    pub tools: Vec<Tool>,
    /// The sum of what the steps cost.
    pub usage: Option<ReportedUsage>,
    /// How it ended, for the audit.
    pub outcome: TurnOutcome,
}

impl Default for Turn {
    /// A turn nothing has answered: what is left when its ceiling of time comes.
    fn default() -> Self {
        Self {
            answer: Err(NoAnswer::Ceiling),
            written: String::new(),
            shown: Vec::new(),
            tools: Vec::new(),
            usage: None,
            outcome: TurnOutcome::Cut,
        }
    }
}

impl Turn {
    fn fail(&mut self, failed: StepFailure, sent: bool) {
        self.outcome = if failed.nothing_sent && !sent {
            TurnOutcome::NotSent
        } else {
            TurnOutcome::Failed
        };
        // Only a lost connection leaves the text as good as it was. Any other failure
        // means that the provider took it back.
        if failed.failure.cause != AiCause::Network {
            self.written.clear();
        }
        self.answer = Err(NoAnswer::Model(failed.failure));
    }

    /// Ends the turn as the person asked. What was written and found stays.
    pub fn stop(&mut self) {
        self.answer = Err(NoAnswer::Stopped);
        self.outcome = TurnOutcome::Stopped;
    }

    fn spend(&mut self, usage: Option<ReportedUsage>) {
        let Some(one) = usage else { return };
        let total = self.usage.get_or_insert(ReportedUsage {
            input_tokens: 0,
            output_tokens: 0,
            cache_creation_input_tokens: None,
            cache_read_input_tokens: None,
        });
        let more = |a: Option<u64>, b: Option<u64>| match (a, b) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
        };
        total.input_tokens = total.input_tokens.saturating_add(one.input_tokens);
        total.output_tokens = total.output_tokens.saturating_add(one.output_tokens);
        total.cache_creation_input_tokens = more(
            total.cache_creation_input_tokens,
            one.cache_creation_input_tokens,
        );
        total.cache_read_input_tokens =
            more(total.cache_read_input_tokens, one.cache_read_input_tokens);
    }

    fn spent(&self) -> u64 {
        self.usage.map_or(0, |usage| {
            usage.input_tokens.saturating_add(usage.output_tokens)
        })
    }
}

/// Answers one question in `turn`: up to [`MAX_ROUNDS`] rounds of tools, and then the
/// text. The caller sets the ceiling of time, or stops it, which leaves in `turn` what was
/// written and found until then, and closes the turn of the dialogue afterwards.
pub async fn answer(
    dialogue: &mut dyn ModelDialogue,
    tools: &dyn RunTools,
    question: &str,
    turn: &mut Turn,
    progress: &(dyn Fn(Progress<'_>) + Send + Sync),
) {
    if let Err(failed) = dialogue.ask(question) {
        return turn.fail(failed, false);
    }
    for round in 0..=MAX_ROUNDS {
        progress(Progress::Thinking);
        let written = &mut turn.written;
        let mut hear = |heard: Progress<'_>| {
            if let Progress::Text(piece) = heard {
                written.push_str(piece);
            }
            progress(heard);
        };
        let stepped = match dialogue.step(&mut hear).await {
            Ok(stepped) => stepped,
            Err(failed) => return turn.fail(failed, round > 0),
        };
        turn.written.clear();
        turn.spend(stepped.usage);
        let calls = match stepped.step {
            Step::Answer(text) => {
                turn.answer = Ok(text);
                turn.outcome = TurnOutcome::Answered;
                return;
            }
            Step::Calls(calls) => calls,
        };
        if round == MAX_ROUNDS || turn.spent() >= TURN_TOKENS {
            return;
        }
        progress(Progress::Tools);
        let ran = match tools.run(calls).await {
            Ok(ran) => ran,
            Err(failed) => {
                turn.answer = Err(NoAnswer::Tools(failed));
                turn.outcome = TurnOutcome::Failed;
                return;
            }
        };
        let mut outputs = Vec::with_capacity(ran.len());
        for one in ran {
            turn.tools.push(one.tool);
            turn.shown.extend(one.shown);
            outputs.push(one.output);
        }
        if let Err(failed) = dialogue.give(outputs) {
            return turn.fail(failed, true);
        }
    }
}

/// The text of an answer without its marks, and the records they name, once each and in
/// order. A mark this conversation did not give names nothing (section 4, item 10), and one
/// that the text stops in the middle of does not show.
#[must_use]
pub fn cited(text: &str, references: &References) -> (String, Vec<InstanceId>) {
    let mut plain = String::with_capacity(text.len());
    let mut named = Vec::new();
    let mut seen = BTreeSet::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let (before, from) = rest.split_at(open);
        plain.push_str(before);
        let Some((mark, after)) = from.get(1..).and_then(|inside| inside.split_once(']')) else {
            let unfinished = from
                .bytes()
                .all(|byte| b"[r, ".contains(&byte) || byte.is_ascii_digit());
            rest = if unfinished { "" } else { from };
            break;
        };
        let marks: Option<Vec<&str>> = mark
            .split(',')
            .map(|one| Some(one.trim()).filter(|one| is_mark(one)))
            .collect();
        let Some(marks) = marks else {
            // An ordinary bracket stays, and what is inside is read again.
            plain.push('[');
            rest = from.get(1..).unwrap_or_default();
            continue;
        };
        if plain.ends_with(' ') {
            plain.pop();
        }
        for id in marks.into_iter().filter_map(|one| references.record(one)) {
            if seen.insert(id.0) {
                named.push(id);
            }
        }
        rest = after;
    }
    plain.push_str(rest);
    (plain.trim().to_owned(), named)
}

/// The text written so far, without its marks.
#[must_use]
pub fn so_far(written: &str) -> String {
    cited(written, &References::default()).0
}

/// The question with the record open on the person's screen, by its reference only
/// (section 4, item 15).
#[must_use]
pub fn about(question: &str, reference: &str) -> String {
    format!("{question}\n\n(Elzevir: the record open on the screen is {reference}.)")
}

fn is_mark(text: &str) -> bool {
    text.strip_prefix('r').is_some_and(|digits| {
        (1..=6).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}
