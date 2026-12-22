// SPDX-License-Identifier: GPL-3.0-or-later
//! The turn against a scripted model and scripted tools.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

use super::*;
use crate::ai_control::AiCause;

/// Every future here is ready at once.
fn done<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("a scripted future waited"),
    }
}

fn usage(input: u64, output: u64) -> Option<ReportedUsage> {
    Some(ReportedUsage {
        input_tokens: input,
        output_tokens: output,
        cache_creation_input_tokens: None,
        cache_read_input_tokens: None,
    })
}

fn call(id: &str) -> Call {
    Call {
        id: id.to_owned(),
        name: Tool::SearchCatalog.name().to_owned(),
        arguments: Map::new(),
    }
}

fn fails(nothing_sent: bool) -> StepFailure {
    StepFailure {
        failure: AiFailure {
            cause: AiCause::Network,
            detail: "no route".to_owned(),
        },
        nothing_sent,
    }
}

#[derive(Default)]
struct Script {
    steps: VecDeque<Result<Stepped, StepFailure>>,
    asked: Vec<String>,
    given: Vec<Vec<String>>,
}

impl Script {
    fn new(steps: impl IntoIterator<Item = Result<Stepped, StepFailure>>) -> Self {
        Self {
            steps: steps.into_iter().collect(),
            ..Self::default()
        }
    }
}

fn says(text: &str) -> Result<Stepped, StepFailure> {
    Ok(Stepped {
        step: Step::Answer(text.to_owned()),
        usage: usage(100, 10),
    })
}

fn wants(ids: &[&str], used: Option<ReportedUsage>) -> Result<Stepped, StepFailure> {
    Ok(Stepped {
        step: Step::Calls(ids.iter().map(|id| call(id)).collect()),
        usage: used,
    })
}

impl ModelDialogue for Script {
    fn ask(&mut self, question: &str) -> Result<(), StepFailure> {
        self.asked.push(question.to_owned());
        Ok(())
    }

    fn step(&mut self) -> Waiting<'_, Result<Stepped, StepFailure>> {
        let next = self.steps.pop_front().expect("a step nobody wrote");
        Box::pin(async move { next })
    }

    fn give(&mut self, outputs: Vec<Output>) -> Result<(), StepFailure> {
        self.given
            .push(outputs.into_iter().map(|output| output.call).collect());
        Ok(())
    }

    fn close_turn(&mut self, _keep: usize) {}
}

#[derive(Default)]
struct Tools {
    fails: Option<ToolsFailure>,
    ran: Mutex<usize>,
}

impl RunTools for Tools {
    fn run(&self, calls: Vec<Call>) -> Waiting<'_, Result<Vec<Ran>, ToolsFailure>> {
        *self.ran.lock().unwrap() += 1;
        let outcome = self.fails.map_or_else(
            || {
                Ok(calls
                    .into_iter()
                    .map(|call| Ran {
                        tool: Tool::SearchCatalog,
                        output: Output {
                            call: call.id,
                            content: "{}".to_owned(),
                            refused: false,
                        },
                        shown: None,
                    })
                    .collect())
            },
            Err,
        );
        Box::pin(async move { outcome })
    }
}

fn asked(model: &mut Script, tools: &Tools, question: &str) -> Turn {
    let mut turn = Turn::default();
    done(answer(model, tools, question, &mut turn));
    turn
}

#[test]
fn the_tools_of_a_step_run_together_and_the_costs_add_up() {
    let mut model = Script::new([
        wants(&["a", "b"], usage(1_000, 50)),
        wants(&["c"], None),
        says("Temos dois [r1]."),
    ]);
    let tools = Tools::default();
    let turn = asked(&mut model, &tools, "tem Dom Casmurro?");
    assert_eq!(turn.answer.as_deref(), Ok("Temos dois [r1]."));
    assert_eq!(turn.outcome, TurnOutcome::Answered);
    assert_eq!(turn.tools.len(), 3);
    assert_eq!(turn.usage, usage(1_100, 60));
    assert_eq!(model.asked, ["tem Dom Casmurro?"]);
    assert_eq!(model.given, [vec!["a", "b"], vec!["c"]]);
}

#[test]
fn a_model_that_never_answers_is_cut_after_four_rounds() {
    let mut model = Script::new((0..=MAX_ROUNDS).map(|_| wants(&["a"], usage(10, 1))));
    let tools = Tools::default();
    let turn = asked(&mut model, &tools, "?");
    assert_eq!(turn.answer, Err(NoAnswer::Ceiling));
    assert_eq!(turn.outcome, TurnOutcome::Cut);
    assert_eq!(*tools.ran.lock().unwrap(), MAX_ROUNDS);
    assert_eq!(turn.usage, usage(50, 5));
}

#[test]
fn a_turn_that_spends_too_much_stops_before_the_next_step() {
    let mut model = Script::new([wants(&["a"], usage(TURN_TOKENS, 0))]);
    let tools = Tools::default();
    let turn = asked(&mut model, &tools, "?");
    assert_eq!(turn.answer, Err(NoAnswer::Ceiling));
    assert_eq!(*tools.ran.lock().unwrap(), 0);
}

#[test]
fn only_a_first_request_that_never_left_gives_its_place_back() {
    for (steps, outcome) in [
        (vec![Err(fails(true))], TurnOutcome::NotSent),
        (vec![Err(fails(false))], TurnOutcome::Failed),
        (
            vec![wants(&["a"], None), Err(fails(true))],
            TurnOutcome::Failed,
        ),
    ] {
        let turn = asked(&mut Script::new(steps), &Tools::default(), "?");
        assert_eq!(turn.outcome, outcome);
        assert_eq!(turn.answer, Err(NoAnswer::Model(fails(true).failure)));
    }
}

#[test]
fn tools_that_may_not_run_end_the_turn() {
    let mut model = Script::new([wants(&["a"], None)]);
    let tools = Tools {
        fails: Some(ToolsFailure::NotPermitted),
        ..Tools::default()
    };
    let turn = asked(&mut model, &tools, "?");
    assert_eq!(
        turn.answer,
        Err(NoAnswer::Tools(ToolsFailure::NotPermitted))
    );
    assert_eq!(turn.outcome, TurnOutcome::Failed);
    assert!(model.given.is_empty());
}

#[test]
fn a_record_keeps_its_reference_and_only_given_ones_are_known() {
    let mut references = References::default();
    assert_eq!(references.of(InstanceId(70)), "r1");
    assert_eq!(references.of(InstanceId(8)), "r2");
    assert_eq!(references.of(InstanceId(70)), "r1");
    assert_eq!(references.record("r2"), Some(InstanceId(8)));
    for unknown in [
        "r0",
        "r3",
        "r01",
        "r+1",
        "r",
        "1",
        "70",
        "R1",
        "r99999999999999999999",
    ] {
        assert_eq!(references.record(unknown), None, "{unknown}");
    }
}

#[test]
fn the_marks_leave_the_text_and_name_the_records() {
    let mut references = References::default();
    references.of(InstanceId(70));
    references.of(InstanceId(8));
    for (written, plain, named) in [
        (
            "Temos Dom Casmurro [r2] e Quincas Borba [r1], e de novo [r2].",
            "Temos Dom Casmurro e Quincas Borba, e de novo.",
            vec![8, 70],
        ),
        ("Os dois [r1, r2]", "Os dois", vec![70, 8]),
        ("Um que não existe [r9].", "Um que não existe.", vec![]),
        (
            "[Ética] fica [sic] e [r1",
            "[Ética] fica [sic] e [r1",
            vec![],
        ),
        ("aninhado [[r1]]", "aninhado []", vec![70]),
        ("[r1]", "", vec![70]),
        ("sem nada", "sem nada", vec![]),
    ] {
        let (text, records) = cited(written, &references);
        assert_eq!(text, plain);
        let records: Vec<i64> = records.into_iter().map(|id| id.0).collect();
        assert_eq!(records, named, "{written}");
    }
}

#[test]
fn every_tool_is_offered_within_the_limits_of_the_providers() {
    let offers = Tool::ALL.map(Tool::offer);
    for offer in &offers {
        assert!(
            offer
                .name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_')
        );
        assert_eq!(offer.schema["type"], "object");
        assert_eq!(offer.schema["additionalProperties"], false);
        assert!(offer.description.len() < 1_024);
    }
    assert!(INSTRUCTIONS.len() < 8 * 1_024);
}
