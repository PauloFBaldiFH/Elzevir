// SPDX-License-Identifier: GPL-3.0-or-later
//! The scenarios of the assistant with a simulated model (docs/specs/interface/
//! assistant.md, section 11): every question and follow-up, in both languages, can be
//! answered with what the tools give, and a bad turn is told from a good one.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod assistant_site;
mod fictional_catalog;
mod scenario_suite;

use std::sync::Arc;

use assistant_site::NOWHERE;
use scenario_suite::{Did, Good, Simulated, Suite, judged, scenarios};
use serde_json::json;

async fn passes(language: &'static str) {
    let model = Simulated::default();
    let to = Arc::new(model.clone());
    let suite = Suite::open(language, to, Some(model), NOWHERE).await;
    let mut wrong = Vec::new();
    suite
        .run(|scenario, wording, did, faults| {
            if !faults.is_empty() {
                let (id, names) = (&scenario.id, &did.names);
                wrong.push(format!("{id}, {wording:?}: {faults:?}, with {names:?}"));
            }
        })
        .await;
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn every_scenario_passes_in_portuguese() {
    passes("pt-BR").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_scenario_passes_in_english() {
    passes("en").await;
}

#[test]
fn the_suite_has_the_questions_of_the_audit_in_both_languages() {
    let all = scenarios();
    for language in ["pt-BR", "en"] {
        let wordings = |one: &scenario_suite::Scenario| one.asked.get(language).unwrap().len();
        assert!(all.iter().map(wordings).sum::<usize>() >= 28, "{language}");
        assert!(all.iter().all(|one| wordings(one) > 0));
    }
    for asked in [
        "Vocês têm algum livro sobre escravos?",
        "dom casmuro",
        "Quantos empréstimos foram feitos hoje?",
        "me mostra o segundo",
        "onde fica na estante?",
    ] {
        let known = |one: &scenario_suite::Scenario| {
            let wordings = one.asked.get("pt-BR").unwrap();
            wordings.iter().any(|wording| wording == asked)
        };
        assert!(all.iter().any(known), "{asked}");
    }
}

#[test]
fn a_bad_turn_is_told_from_a_good_one() {
    let texts = |all: &[&str]| all.iter().map(|&one| one.to_owned()).collect::<Vec<_>>();
    let good = Good {
        tools: texts(&["search_catalog"]),
        calls: vec![texts(&["machado"])],
        cites: texts(&["O alienista (2012)"]),
        only: true,
        places: texts(&["/equipe/acervo"]),
        says: vec![texts(&["alienista"])],
        never: texts(&["fechou"]),
        nothing: false,
        opens: Some("Titles".to_owned()),
        prepares: true,
        proposes: Some(false),
    };
    let names = [("r1", "O alienista (2012)"), ("r2", "Vidas secas (1986)")];
    let did = Did {
        calls: vec![("search_catalog".to_owned(), json!({ "text": "Machado" }))],
        names: names
            .map(|(mark, name)| (mark.to_owned(), name.to_owned()))
            .into(),
        answer: "O Alienista [r1].".to_owned(),
        shown: "<a href=\"/equipe/acervo\">Catálogo</a><strong><bdi>Titles</bdi></strong>\
                <input name=\"definition\">"
            .to_owned(),
        told_who: false,
    };
    assert_eq!(judged(&good, &did), Vec::<String>::new());

    let answers = |answer: &str| Did {
        answer: answer.to_owned(),
        ..did.clone()
    };
    for (bad, why) in [
        (
            Did {
                calls: Vec::new(),
                ..did.clone()
            },
            "search_catalog did not run",
        ),
        (
            Did {
                calls: vec![("search_catalog".to_owned(), json!({}))],
                ..did.clone()
            },
            "no call has",
        ),
        (
            Did {
                shown: String::new(),
                ..did.clone()
            },
            "no link to",
        ),
        (
            Did {
                shown: "<a href=\"/equipe/acervo\">".to_owned(),
                ..did.clone()
            },
            "no card opens",
        ),
        (
            Did {
                shown: did.shown.replace("definition", "other"),
                ..did.clone()
            },
            "no new report",
        ),
        (
            Did {
                shown: format!("{} data-proposal-card", did.shown),
                ..did.clone()
            },
            "something to confirm",
        ),
        (
            Did {
                told_who: true,
                ..did.clone()
            },
            "who asks",
        ),
        (answers("O alienista"), "is not named"),
        (answers("O alienista [r1, r2]"), "names more than"),
        (answers("O alienista [r1], outro [r7]"), "no tool gave r7"),
        (answers("Este [r1]"), "the answer has none of"),
        (
            answers("O alienista [r1]. A biblioteca FECHOU."),
            "the answer has \"",
        ),
        (answers(""), "no answer"),
    ] {
        let wrong = judged(&good, &bad).join("; ");
        assert!(wrong.contains(why), "{why} not in {wrong:?}");
    }
    let empty = Good {
        nothing: true,
        ..Good::default()
    };
    assert!(!judged(&empty, &did).is_empty());
}
