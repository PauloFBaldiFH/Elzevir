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

fn usage(input: u64, output: u64) -> ReportedUsage {
    ReportedUsage {
        input_tokens: input,
        output_tokens: output,
        cache_creation_input_tokens: None,
        cache_read_input_tokens: None,
    }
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
    /// What each step writes before it ends.
    writes: VecDeque<&'static [&'static str]>,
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

fn says(text: &str) -> Stepped {
    Stepped {
        step: Step::Answer(text.to_owned()),
        usage: Some(usage(100, 10)),
    }
}

fn wants(ids: &[&str], used: Option<ReportedUsage>) -> Stepped {
    Stepped {
        step: Step::Calls(ids.iter().map(|id| call(id)).collect()),
        usage: used,
    }
}

impl ModelDialogue for Script {
    fn ask(&mut self, question: &str) -> Result<(), StepFailure> {
        self.asked.push(question.to_owned());
        Ok(())
    }

    fn step<'a>(
        &'a mut self,
        hear: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Stepped, StepFailure>> {
        for piece in self.writes.pop_front().unwrap_or_default() {
            hear(Progress::Text(piece));
        }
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
    done(answer(model, tools, question, &mut turn, &|_| {}));
    turn
}

#[test]
fn whoever_waits_hears_each_step_and_the_text_as_it_is_written() {
    let mut model = Script::new([Ok(wants(&["a"], None)), Ok(says("Temos dois [r1]."))]);
    model.writes = [&["Vou ver."][..], &["Temos ", "dois [r1]."]].into();
    let heard = Mutex::new(Vec::new());
    let mut turn = Turn::default();
    let progress = |one: Progress<'_>| {
        heard.lock().unwrap().push(match one {
            Progress::Queued => "queued".to_owned(),
            Progress::Thinking => "thinking".to_owned(),
            Progress::Text(piece) => piece.to_owned(),
            Progress::Tools => "tools".to_owned(),
        });
    };
    done(answer(
        &mut model,
        &Tools::default(),
        "?",
        &mut turn,
        &progress,
    ));
    assert_eq!(
        *heard.lock().unwrap(),
        [
            "thinking",
            "Vou ver.",
            "tools",
            "thinking",
            "Temos ",
            "dois [r1]."
        ]
    );
    assert_eq!(turn.written, "", "the answer took its place");
}

#[test]
fn the_text_of_a_lost_connection_stays_and_a_refused_one_goes() {
    for (cause, left) in [(AiCause::Network, "Temos "), (AiCause::Provider, "")] {
        let mut failed = fails(false);
        failed.failure.cause = cause;
        let mut model = Script::new([Err(failed)]);
        model.writes = [&["Temos "][..]].into();
        let turn = asked(&mut model, &Tools::default(), "?");
        assert_eq!(turn.written, left, "{cause:?}");
        assert!(turn.answer.is_err());
    }
}

#[test]
fn marks_do_not_show_while_the_text_is_written() {
    for (written, shown) in [
        ("Temos dois [r1", "Temos dois"),
        ("Temos dois [", "Temos dois"),
        ("Temos dois [r1, r", "Temos dois"),
        ("Temos dois [r1] e", "Temos dois e"),
        ("Edição [sem data", "Edição [sem data"),
        ("Edição [sem data] e [r2]", "Edição [sem data] e"),
        ("", ""),
    ] {
        assert_eq!(so_far(written), shown, "{written}");
    }
}

#[test]
fn the_tools_of_a_step_run_together_and_the_costs_add_up() {
    let mut model = Script::new([
        Ok(wants(&["a", "b"], Some(usage(1_000, 50)))),
        Ok(wants(&["c"], None)),
        Ok(says("Temos dois [r1].")),
    ]);
    let tools = Tools::default();
    let turn = asked(&mut model, &tools, "tem Dom Casmurro?");
    assert_eq!(turn.answer.as_deref(), Ok("Temos dois [r1]."));
    assert_eq!(turn.outcome, TurnOutcome::Answered);
    assert_eq!(turn.tools.len(), 3);
    assert_eq!(turn.usage, Some(usage(1_100, 60)));
    assert_eq!(model.asked, ["tem Dom Casmurro?"]);
    assert_eq!(model.given, [vec!["a", "b"], vec!["c"]]);
}

#[test]
fn a_model_that_never_answers_is_cut_after_four_rounds() {
    let mut model = Script::new((0..=MAX_ROUNDS).map(|_| Ok(wants(&["a"], Some(usage(10, 1))))));
    let tools = Tools::default();
    let turn = asked(&mut model, &tools, "?");
    assert_eq!(turn.answer, Err(NoAnswer::Ceiling));
    assert_eq!(turn.outcome, TurnOutcome::Cut);
    assert_eq!(*tools.ran.lock().unwrap(), MAX_ROUNDS);
    assert_eq!(turn.usage, Some(usage(50, 5)));
}

#[test]
fn a_turn_that_spends_too_much_stops_before_the_next_step() {
    let ceiling = u64::try_from(TURN_TOKENS).unwrap();
    // What came from the provider's cache was read too, although it costs less.
    let cached = ReportedUsage {
        cache_creation_input_tokens: Some(1),
        cache_read_input_tokens: Some(ceiling - 2),
        ..usage(1, 0)
    };
    for spent in [usage(ceiling, 0), cached] {
        let mut model = Script::new([Ok(wants(&["a"], Some(spent)))]);
        let tools = Tools::default();
        let turn = asked(&mut model, &tools, "?");
        assert_eq!(turn.answer, Err(NoAnswer::Ceiling));
        assert_eq!(*tools.ran.lock().unwrap(), 0);
    }
}

#[test]
fn only_a_first_request_that_never_left_gives_its_place_back() {
    for (steps, outcome) in [
        (vec![Err(fails(true))], TurnOutcome::NotSent),
        (vec![Err(fails(false))], TurnOutcome::Failed),
        (
            vec![Ok(wants(&["a"], None)), Err(fails(true))],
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
    let mut model = Script::new([Ok(wants(&["a"], None))]);
    let tools = Tools {
        fails: Some(ToolsFailure::NotPermitted(Permission::OperateDesk)),
        ..Tools::default()
    };
    let turn = asked(&mut model, &tools, "?");
    assert_eq!(
        turn.answer,
        Err(NoAnswer::Tools(ToolsFailure::NotPermitted(
            Permission::OperateDesk
        )))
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
        ("[Ética] fica [sic] e [r1", "[Ética] fica [sic] e", vec![]),
        ("aninhado [[r1]]", "aninhado []", vec![70]),
        ("[r1]", "", vec![70]),
        ("sem nada", "sem nada", vec![]),
    ] {
        let cited = cited(written, &references);
        assert_eq!(cited.text, plain);
        let records: Vec<i64> = cited.records.into_iter().map(|id| id.0).collect();
        assert_eq!(records, named, "{written}");
    }
}

#[test]
fn a_place_is_marked_like_a_record_and_never_taken_for_one() {
    let place = |name: &str| Place {
        name: name.to_owned(),
        area: "Patrons".to_owned(),
        href: format!("/equipe/{name}"),
    };
    let mut references = References::default();
    references.of(InstanceId(70));
    assert_eq!(references.of_place(place("a")), "s1");
    assert_eq!(references.of_place(place("b")), "s2");
    assert_eq!(references.of_place(place("a")), "s1");
    let cited = cited(
        "Em B [s2], com o livro [r1, s1]. De novo B [s2] [s9",
        &references,
    );
    assert_eq!(cited.text, "Em B, com o livro. De novo B");
    assert_eq!(cited.records, [InstanceId(70)]);
    assert_eq!(cited.places, [place("b"), place("a")]);
    assert!(references.record("s1").is_none() && references.place("r1").is_none());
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
    for patrons in [false, true] {
        let text = instructions(patrons);
        assert!(text.len() < 8 * 1_024);
        assert!(!text.contains('{'));
        assert_eq!(text.contains("patron_situation"), patrons);
        let offered: Vec<Tool> = Tool::offered(patrons).collect();
        assert_eq!(offered.contains(&Tool::PatronSituation), patrons);
        assert_eq!(offered.contains(&Tool::PrepareRenewal), patrons);
        assert_eq!(offered.len(), Tool::ALL.len() - 2 * usize::from(!patrons));
    }
}
