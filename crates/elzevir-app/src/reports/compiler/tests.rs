// SPDX-License-Identifier: GPL-3.0-or-later
use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;
use crate::reports;
use crate::reports::definition::open;
use crate::reports::model::EntityId;

#[path = "any_report.rs"]
mod any_report;

const NOBODY: Access<'static> = Access {
    branches: &[],
    permissions: &BTreeSet::new(),
};

/// An account that may see every field of the catalog.
fn cataloger() -> BTreeSet<Permission> {
    BTreeSet::from([Permission::Cataloguing])
}

/// These answers on a Sunday in March.
fn filled<'a>(report: &'a Checked, answers: &'a [Vec<Given>]) -> Filled<'a> {
    Filled {
        report,
        answers,
        today: jiff::civil::date(2026, 3, 15),
    }
}

fn query(body: &Value, answers: &[Vec<Given>]) -> Query {
    compile(filled(&open(&body.to_string()).unwrap(), answers), NOBODY).unwrap()
}

fn compile_for_nobody(report: &Checked, answers: &[Vec<Given>]) -> Result<(), CompileError> {
    compile(filled(report, answers), NOBODY).map(|_| ())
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
    let query = query(&body, &[vec![Given::Day(day)]]);
    let page = query.lines(40, 20);
    assert_eq!(
        page.sql,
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
         ORDER BY t1.id\n\
         LIMIT ?3 OFFSET ?4"
    );
    let asked = [Bound::Text("It's".into()), Bound::Text("2026-02-22".into())];
    assert_eq!(page.values[..2], asked);
    assert_eq!(page.values[2..], [Bound::Integer(20), Bound::Integer(40)]);
    // The total does not look for the main entry, which no condition needs.
    assert_eq!(
        query.total().sql,
        "SELECT count(*)\n\
         FROM items t1\n\
         JOIN instances t2 ON t2.id = t1.instance_id\n\
         JOIN works t3 ON t3.id = t2.work_id\n\
         WHERE ((NOT (t1.withdrawn <> 0)) AND (t3.title = ?1 AND t3.title <> '') \
         AND (t1.last_seen < ?2 AND date(t1.last_seen) = t1.last_seen))"
    );
    assert_eq!(query.total().values, asked);
}

#[test]
fn the_limit_is_the_end_of_the_last_page() {
    let body = json!({
        "version": 2, "entity": "branch", "limit": 25,
        "show": {"rows": {"columns": [{"field": "name"}],
                          "order": [{"by": "name", "descending": true}, {"by": "id"}]}}
    });
    let query = query(&body, &[]);
    let page = |skip, most| {
        let page = query.lines(skip, most);
        let tail = "\nORDER BY CASE WHEN t1.name <> '' THEN filed(t1.name) END DESC, t1.id, t1.id\
                    \nLIMIT ?1 OFFSET ?2";
        assert!(page.sql.ends_with(tail), "{}", page.sql);
        page.values
    };
    let window = |most, skip| [Bound::Integer(most), Bound::Integer(skip)];
    assert_eq!(page(0, 20), window(20, 0));
    assert_eq!(page(20, 20), window(5, 20));
    assert_eq!(page(40, 20), window(0, 40));
    assert_eq!(page(0, u64::MAX), window(25, 0));
    let total = query.total();
    assert_eq!(total.sql, "SELECT min(count(*), ?1)\nFROM branches t1");
    assert_eq!(total.values, [Bound::Integer(25)]);
}

#[test]
fn a_field_with_a_permission_is_refused_without_it_even_in_a_filter() {
    let rules = Rules {
        exposure: |field| match field.name {
            "heading" => Exposure::Personal(Permission::OperateDesk),
            _ => field.exposure,
        },
        ..DECLARED
    };
    let body = json!({
        "version": 2, "entity": "work", "show": {"rows": {"columns": [{"field": "title"}]}},
        "filter": {"some": {"of": "contributions", "where":
            {"where": {"field": "agent.heading", "is": {"equal": {"text": "Ada"}}}}}}
    });
    let report = open(&body.to_string()).unwrap();
    let permissions = BTreeSet::from([Permission::OperateDesk]);
    let desk = Access {
        permissions: &permissions,
        ..NOBODY
    };
    assert_eq!(
        compile_under(filled(&report, &[]), NOBODY, rules, &[]).unwrap_err(),
        CompileError::Forbidden {
            field: "heading",
            permission: Permission::OperateDesk
        }
    );
    assert!(compile_under(filled(&report, &[]), desk, rules, &[]).is_ok());
}

/// Entities read here as if each row belonged to a branch, as a loan will.
const SCOPED: [EntityId; 6] = [
    EntityId::Item,
    EntityId::Instance,
    EntityId::Work,
    EntityId::Hub,
    EntityId::Agent,
    EntityId::Branch,
];

fn scoped(entity: &'static Entity) -> Scope {
    if SCOPED.iter().any(|id| id.entity() == entity) {
        Scope::GrantedBranch("of_branch")
    } else {
        entity.scope
    }
}

#[test]
fn a_row_out_of_reach_leaves_the_row_that_points_to_it() {
    let rules = Rules {
        scope: |entity| match entity.name {
            "instance" => Scope::GrantedBranch("of_branch"),
            _ => entity.scope,
        },
        ..DECLARED
    };
    let body = json!({
        "version": 2, "entity": "item",
        "show": {"rows": {"columns": [{"field": "instance.title"}, {"field": "instance.work.id"}]}}
    });
    let access = Access {
        branches: &[BranchId(4), BranchId(6)],
        ..NOBODY
    };
    let report = open(&body.to_string()).unwrap();
    let query = compile_under(filled(&report, &[]), access, rules, &[]).unwrap();
    assert_eq!(
        query.lines.sql,
        "SELECT CASE WHEN t2.title <> '' THEN t2.title END, t3.id\n\
         FROM items t1\n\
         LEFT JOIN instances t2 ON t2.id = t1.instance_id \
         AND t2.of_branch IN (SELECT value FROM json_each(?1))\n\
         LEFT JOIN works t3 ON t3.id = t2.work_id\n\
         ORDER BY t1.id"
    );
    assert_eq!(query.lines.values, [Bound::Text("[4,6]".into())]);
}

/// Each table a statement reads, with its alias.
fn tables(sql: &str) -> Vec<(&str, &str)> {
    let words: Vec<_> = sql.split([' ', '\n']).collect();
    words
        .windows(3)
        .filter(|words| ["FROM", "JOIN"].contains(&words[0]))
        .map(|words| (words[1], words[2].trim_end_matches(')')))
        .collect()
}

proptest! {
    #[test]
    fn the_text_of_a_statement_depends_only_on_the_shape_of_the_report(
        choices in prop::collection::vec(any::<u16>(), 0..80)
    ) {
        let [one, other] = [false, true].map(|other| {
            let drawn = any_report::draw(&choices, other);
            let report = open(&drawn.body.to_string())
                .unwrap_or_else(|error| panic!("{error}: {}", drawn.body));
            let access = Access { permissions: &cataloger(), ..NOBODY };
            let query = compile(filled(&report, &drawn.answers), access).unwrap();
            let across = query.across().map(|across| across.heads.clone());
            let wide = across.is_some().then(|| {
                let heads = if other { ["a", "b"] } else { ["x'", "--"] };
                let heads = heads.map(|head| Some(Bound::Text(head.into())));
                let heads = [&heads[..], &[None]].concat();
                compile_across(filled(&report, &drawn.answers), access, &heads).unwrap()
            });
            (query, across, wide)
        });
        let mut statements = vec![
            (one.0.lines(0, 1), other.0.lines(9, 9)),
            (one.0.total, other.0.total),
        ];
        statements.extend(one.1.zip(other.1));
        if let Some((one, other)) = one.2.zip(other.2) {
            statements.push((one.lines(0, 1), other.lines(9, 9)));
            statements.push((one.total, other.total));
        }
        for (one, other) in statements {
            prop_assert_eq!(&one.sql, &other.sql);
            // Every value has its parameter, and there is no parameter without one.
            for at in 1..=one.values.len() {
                prop_assert!(one.sql.contains(&format!("?{at}")), "{}", one.sql);
            }
            let next = format!("?{}", one.values.len() + 1);
            prop_assert!(!one.sql.contains(&next), "{}", one.sql);
        }
    }

    #[test]
    fn no_report_reads_a_row_without_its_branch(
        choices in prop::collection::vec(any::<u16>(), 0..80)
    ) {
        let drawn = any_report::draw(&choices, false);
        let report = open(&drawn.body.to_string()).unwrap();
        let rules = Rules { scope: scoped, ..DECLARED };
        let access = Access { permissions: &cataloger(), ..NOBODY };
        let filled = filled(&report, &drawn.answers);
        let query = compile_under(filled, access, rules, &[]).unwrap();
        let heads = [None, Some(Bound::Integer(1))];
        let wide = compile_under(filled, access, rules, &heads).unwrap();
        let across = query.across().map(|across| &across.heads);
        let every = [&query.lines, &query.total, &wide.lines, &wide.total];
        for Statement { sql, values } in every.into_iter().chain(across) {
            let granted = "of_branch IN (SELECT value FROM json_each(";
            for (table, alias) in tables(sql) {
                if SCOPED.iter().any(|id| id.entity().table == table) {
                    let within = format!("{alias}.{granted}");
                    prop_assert!(sql.contains(&within), "{table} {alias}: {sql}");
                }
            }
            if SCOPED.contains(&report.definition().entity) {
                let first = format!("\nWHERE t1.{granted}");
                prop_assert!(sql.contains(&first), "{sql}");
                prop_assert!(values.contains(&Bound::Text("[]".into())));
            }
        }
    }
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
    assert!(compile_for_nobody(&report, &[code(), vec![]]).is_ok());
    assert_eq!(
        compile_for_nobody(&report, &[code()]),
        Err(CompileError::Answers { asked: 2, given: 1 })
    );
    assert_eq!(
        compile_for_nobody(&report, &[vec![], vec![]]),
        wrong("code")
    );
    assert_eq!(
        compile_for_nobody(&report, &[vec![Given::Number(1), Given::Number(2)], vec![]]),
        wrong("code")
    );
    assert_eq!(
        compile_for_nobody(&report, &[vec![Given::Text("1".into())], vec![]]),
        wrong("code")
    );
    assert_eq!(
        compile_for_nobody(&report, &[code(), code()]),
        wrong("days")
    );
}
