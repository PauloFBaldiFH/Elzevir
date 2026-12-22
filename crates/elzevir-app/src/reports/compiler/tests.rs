// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::{Value, json};

use super::*;
use crate::reports::definition::open;

fn statement(body: &Value, answers: &[Vec<Given>]) -> Statement {
    compile(&open(&body.to_string()).unwrap(), answers).unwrap()
}

#[test]
fn a_report_is_one_statement_with_each_relation_joined_once() {
    let body = json!({
        "version": 2, "entity": "item", "questions": [{"name": "since"}],
        "show": {"rows": {"columns": [
            {"field": "barcode", "title": "Any text; -- of the author"},
            {"field": "instance.title"}, {"field": "instance.work.title"},
            {"field": "instance.work.primary_agent.heading"}
        ]}},
        "filter": {"all": [
            {"where": {"field": "withdrawn", "is": "no"}},
            {"where": {"field": "instance.work.title", "is": {"equal": {"text": "It's"}}}},
            {"where": {"field": "last_seen", "is": {"less": {"question": "since"}}}}
        ]}
    });
    let day = "2026-02-22".parse().unwrap();
    let statement = statement(&body, &[vec![Given::Day(day)]]);
    assert_eq!(
        statement.sql,
        "SELECT CASE WHEN t1.barcode <> '' THEN t1.barcode END, \
         CASE WHEN t2.title <> '' THEN t2.title END, \
         CASE WHEN t3.title <> '' THEN t3.title END, \
         CASE WHEN t4.heading <> '' THEN t4.heading END\n\
         FROM items t1\n\
         JOIN instances t2 ON t2.id = t1.instance_id\n\
         JOIN works t3 ON t3.id = t2.work_id\n\
         LEFT JOIN agents t4 ON t4.id = (SELECT t5.agent_id FROM contributions t5 \
         WHERE t5.work_id = t3.id AND t5.is_primary <> 0 ORDER BY t5.position LIMIT 1)\n\
         WHERE ((NOT (t1.withdrawn <> 0)) AND (t3.title = ?1 AND t3.title <> '') \
         AND (t1.last_seen < ?2 AND date(t1.last_seen) = t1.last_seen))\n\
         ORDER BY t1.id"
    );
    assert_eq!(
        statement.values,
        [Bound::Text("It's".into()), Bound::Text("2026-02-22".into())]
    );
}

#[test]
fn an_answer_must_fit_its_question() {
    let body = json!({
        "version": 2, "entity": "item", "questions": [{"name": "code"}, {"name": "days"}],
        "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"all": [
            {"where": {"field": "policy", "is": {"equal": {"question": "code"}}}},
            {"where": {"field": "acquired_on", "is": {"one_of_answers": "days"}}}
        ]}
    });
    let report = open(&body.to_string()).unwrap();
    let code = || vec![Given::Number(1)];
    let wrong = |name: &str| Err(CompileError::WrongAnswer(name.to_owned()));
    assert!(compile(&report, &[code(), vec![]]).is_ok());
    assert_eq!(
        compile(&report, &[code()]),
        Err(CompileError::Answers { asked: 2, given: 1 })
    );
    assert_eq!(compile(&report, &[vec![], vec![]]), wrong("code"));
    assert_eq!(
        compile(&report, &[vec![Given::Number(1), Given::Number(2)], vec![]]),
        wrong("code")
    );
    assert_eq!(
        compile(&report, &[vec![Given::Text("1".into())], vec![]]),
        wrong("code")
    );
    assert_eq!(compile(&report, &[code(), code()]), wrong("days"));
}
