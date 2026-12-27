// SPDX-License-Identifier: GPL-3.0-or-later
use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;
use crate::reports;
use crate::reports::definition::open;
use crate::reports::model::{EntityId, Stored};

#[path = "any_report.rs"]
mod any_report;

const NOBODY: Access<'static> = Access {
    branches: &[],
    permissions: &BTreeSet::new(),
    funds: &[],
};

/// An account that may see every field, and the loans.
fn everything() -> BTreeSet<Permission> {
    BTreeSet::from(Permission::ALL)
}

/// These answers on a Sunday in March.
fn filled<'a>(report: &'a Checked, answers: &'a [Vec<Given>]) -> Filled<'a> {
    Filled {
        report,
        answers,
        today: jiff::civil::date(2026, 3, 15),
        funds: FundValues::default(),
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
         WHERE t1.id NOT IN (SELECT item_id FROM interlibrary_arrivals \
         WHERE item_id IS NOT NULL) \
         AND ((NOT (t1.withdrawn <> 0)) AND (t3.title = ?1 AND t3.title <> '') \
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
         WHERE t1.id NOT IN (SELECT item_id FROM interlibrary_arrivals \
         WHERE item_id IS NOT NULL) \
         AND ((NOT (t1.withdrawn <> 0)) AND (t3.title = ?1 AND t3.title <> '') \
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
        compile_under(filled(&report, &[]), NOBODY, rules, &[], false).unwrap_err(),
        CompileError::Forbidden {
            field: "edit-column-heading",
            permission: Permission::OperateDesk
        }
    );
    assert!(compile_under(filled(&report, &[]), desk, rules, &[], false).is_ok());
}

/// Entities read here as if each row belonged to a branch, as a loan does.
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
        Scope::GrantedBranch(&["of_branch"])
    } else {
        entity.scope
    }
}

#[test]
fn a_row_out_of_reach_leaves_the_row_that_points_to_it() {
    let rules = Rules {
        scope: |entity| match entity.name {
            "instance" => Scope::GrantedBranch(&["of_branch"]),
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
    let query = compile_under(filled(&report, &[]), access, rules, &[], false).unwrap();
    assert_eq!(
        query.lines.sql,
        "SELECT CASE WHEN t2.title <> '' THEN t2.title END, t3.id\n\
         FROM items t1\n\
         LEFT JOIN instances t2 ON t2.id = t1.instance_id \
         AND t2.of_branch IN (SELECT value FROM json_each(?1))\n\
         LEFT JOIN works t3 ON t3.id = t2.work_id\n\
         WHERE t1.id NOT IN (SELECT item_id FROM interlibrary_arrivals \
         WHERE item_id IS NOT NULL)\n\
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
            let access = Access { permissions: &everything(), ..NOBODY };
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
        let access = Access { permissions: &everything(), ..NOBODY };
        let filled = filled(&report, &drawn.answers);
        let query = compile_under(filled, access, rules, &[], false).unwrap();
        let heads = [None, Some(Bound::Integer(1))];
        let wide = compile_under(filled, access, rules, &heads, false).unwrap();
        let across = query.across().map(|across| &across.heads);
        let every = [&query.lines, &query.total, &wide.lines, &wide.total];
        for Statement { sql, values } in every.into_iter().chain(across) {
            let granted = "of_branch IN (SELECT value FROM json_each(";
            for (table, alias) in tables(sql) {
                // The compiler names every table it reads `t` and a number. Under another alias
                // it is what the model declares of a row, as how many Items a title of a
                // reading list has, which whoever reads the row may know.
                let number = alias.strip_prefix('t').unwrap_or_default();
                if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                if SCOPED.iter().any(|id| matches!(id.entity().stored, Stored::Table(of) if of == table)) {
                    let within = format!("{alias}.{granted}");
                    prop_assert!(sql.contains(&within), "{table} {alias}: {sql}");
                }
            }
            // The last table of the loans and of the movements, before the alias they have.
            let loans = ("FROM returned_loans", &["branch_id", "return_branch_id"][..]);
            let movements = ("FROM local_uses", &["of_branch"][..]);
            for (last, columns) in [loans, movements] {
                for rows in sql.split(last).skip(1) {
                    // Counted under an alias of its own, it says how often an Item was lent,
                    // or whose loan a renewal is of.
                    if rows.starts_with(" t") || rows.starts_with(" r ") {
                        continue;
                    }
                    let (table, after) = rows.split_once(") t").unwrap_or((rows, ""));
                    if after.is_empty() || table.contains(" UNION ALL ") {
                        continue;
                    }
                    let alias: String = after.chars().take_while(char::is_ascii_digit).collect();
                    for column in columns {
                        let within = format!(
                            "t{alias}.{column} IN (SELECT value FROM json_each("
                        );
                        prop_assert!(sql.contains(&within), "{within}: {sql}");
                    }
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

#[test]
fn a_loan_is_read_from_both_tables_and_only_at_the_desk() {
    let body = json!({
        "version": 2, "entity": "loan",
        "show": {"rows": {"columns": [{"field": "item.barcode"}, {"field": "branch.name"}],
                          "order": [{"by": "issued_at", "descending": true}]}},
        "filter": {"where": {"field": "issued_on", "is": {"at_least": {"month": 0}}}}
    });
    let report = open(&body.to_string()).unwrap();
    let access = Access {
        branches: &[BranchId(4)],
        permissions: &everything(),
        funds: &[],
    };
    let query = compile(filled(&report, &[]), access).unwrap();
    let sql = &query.lines.sql;
    let (columns, rest) = sql
        .split_once("\nFROM (SELECT id AS id, 1 AS open, ")
        .unwrap();
    assert_eq!(
        columns,
        "SELECT CASE WHEN t2.barcode <> '' THEN t2.barcode END, \
         CASE WHEN t3.name <> '' THEN t3.name END"
    );
    assert!(
        rest.contains(" FROM loans UNION ALL SELECT coalesce(loan_id, -id) AS id, 0 AS open, ")
    );
    let (_, rest) = rest.split_once(" FROM returned_loans").unwrap();
    assert_eq!(
        rest,
        ") t1\n\
         LEFT JOIN items t2 ON t2.id = t1.item_id\n\
         CROSS JOIN branches t3 ON t3.id = t1.branch_id\n\
         WHERE (t1.branch_id IN (SELECT value FROM json_each(?1)) \
         OR t1.return_branch_id IN (SELECT value FROM json_each(?1))) \
         AND (substr(t1.issued_at, 1, 10) >= ?2)\n\
         ORDER BY substr(t1.issued_at, 1, 19) DESC, t1.id"
    );
    assert!(query.of_branches());
    assert_eq!(
        compile_for_nobody(&report, &[]),
        Err(CompileError::Closed {
            entity: "studio-entity-loan",
            permission: Permission::OperateDesk
        })
    );
}

#[test]
fn a_statement_has_no_value_it_does_not_read() {
    let body = json!({
        "version": 2, "entity": "fund",
        "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"where": {"field": "branch.granted", "is": "missing"}}
    });
    let report = open(&body.to_string()).unwrap();
    let access = Access {
        branches: &[BranchId(4)],
        permissions: &everything(),
        funds: &[],
    };
    let query = compile(filled(&report, &[]), access).unwrap();
    assert!(
        query
            .lines
            .sql
            .contains("((t2.id IS NOT NULL) IS NOT TRUE)")
    );
    assert!(!query.lines.sql.contains("?2"), "{}", query.lines.sql);
    assert_eq!(query.lines.values.len(), 1);

    // The same when what is not read comes before what is.
    let body = json!({
        "version": 2, "entity": "vendor",
        "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"some": {"of": "baskets", "where": {"all": [
            {"where": {"field": "billing_branch.granted", "is": "missing"}},
            {"where": {"field": "id", "is": {"equal": {"number": 7}}}}
        ]}}}
    });
    let report = open(&body.to_string()).unwrap();
    let query = compile(filled(&report, &[]), access).unwrap();
    assert_eq!(query.lines.values, [Bound::Integer(7)]);
    assert!(query.lines.sql.contains(" = ?1"), "{}", query.lines.sql);
}

#[test]
fn an_item_says_whether_it_is_on_loan_to_whoever_sees_it() {
    let body = json!({
        "version": 2, "entity": "item",
        "show": {"rows": {"columns": [{"field": "on_loan"}, {"field": "loan_count"}]}}
    });
    let counts = query(&body, &[]);
    assert_eq!(
        counts.lines.sql,
        "SELECT ((EXISTS (SELECT 1 FROM loans t2 WHERE t2.item_id = t1.id))), \
         ((SELECT count(*) FROM loans t3 WHERE t3.item_id = t1.id) \
         + (SELECT count(*) FROM returned_loans t4 WHERE t4.item_id = t1.id))\n\
         FROM items t1\n\
         WHERE t1.id NOT IN (SELECT item_id FROM interlibrary_arrivals \
         WHERE item_id IS NOT NULL)\n\
         ORDER BY t1.id"
    );
    assert!(!counts.of_branches());
    // The loans themselves are not for whoever only sees the catalog, in a filter neither.
    let lent = json!({
        "version": 2, "entity": "item", "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"not": {"some": {"of": "loans", "where":
            {"where": {"field": "issued_on", "is": {"at_least": {"day": "2026-01-01"}}}}}}}
    });
    let lent = open(&lent.to_string()).unwrap();
    assert!(matches!(
        compile_for_nobody(&lent, &[]),
        Err(CompileError::Closed { .. })
    ));
    let access = Access {
        permissions: &everything(),
        ..NOBODY
    };
    let lent = compile(filled(&lent, &[]), access).unwrap().lines.sql;
    // Each table finds the loans of the Item in its own index.
    assert_eq!(lent.matches(" WHERE item_id = t1.id").count(), 2);
}

#[test]
fn the_patron_of_a_loan_is_read_whatever_their_branch_and_shows_nothing_once_anonymized() {
    let body = json!({
        "version": 2, "entity": "loan",
        "show": {"rows": {"columns": [{"field": "patron.name"}, {"field": "patron.category"}]}}
    });
    let report = open(&body.to_string()).unwrap();
    let query = compile(
        filled(&report, &[]),
        Access {
            permissions: &everything(),
            ..NOBODY
        },
    );
    let query = query.unwrap();
    assert_eq!(query.personal(), ["name"]);
    let sql = &query.lines.sql;
    let name = "CASE WHEN t2.anonymized_at IS NULL \
                THEN t2.surname || coalesce(', ' || \
                nullif(coalesce(t2.preferred_name, t2.first_name), ''), '') END";
    assert!(
        sql.starts_with(&format!("SELECT CASE WHEN {name} <> '' THEN {name} END, ")),
        "{sql}"
    );
    assert!(
        sql.contains("\nLEFT JOIN patrons t2 ON t2.id = t1.patron_id\n"),
        "{sql}"
    );

    // The patrons themselves are those registered at the branches of the account.
    let body = json!({
        "version": 2, "entity": "patron",
        "show": {"summary": {"groups": [{"field": "category"}],
                             "measures": [{"of": {"count": "id"}}]}}
    });
    let report = open(&body.to_string()).unwrap();
    let query = compile(
        filled(&report, &[]),
        Access {
            permissions: &everything(),
            ..NOBODY
        },
    );
    let query = query.unwrap();
    assert!(query.personal().is_empty() && query.of_branches());
    let within = "\nWHERE t1.branch_id IN (SELECT value FROM json_each(?1))";
    assert!(query.lines.sql.contains(within), "{}", query.lines.sql);
}

#[test]
fn a_patron_is_closed_to_the_desk_alone_wherever_the_report_uses_one() {
    let desk = BTreeSet::from([Permission::OperateDesk]);
    let of_loans = |show: Value, filter: Value| {
        let mut body = json!({"version": 2, "entity": "loan", "show": show});
        if !filter.is_null() {
            body["filter"] = filter;
        }
        let report = open(&body.to_string()).unwrap();
        compile(
            filled(&report, &[]),
            Access {
                permissions: &desk,
                ..NOBODY
            },
        )
        .map(|_| ())
    };
    let ids = || json!({"rows": {"columns": [{"field": "id"}]}});
    let none = Value::Null;
    assert_eq!(of_loans(ids(), none.clone()), Ok(()));
    let named = json!({"where": {"field": "patron.surname", "is": {"equal": {"text": "Ada"}}}});
    for (show, filter) in [
        (
            json!({"rows": {"columns": [{"field": "patron.category"}]}}),
            none.clone(),
        ),
        (
            json!({"rows": {"columns": [{"field": "id"}], "order": [{"by": "patron.name"}]}}),
            none,
        ),
        (
            json!({"summary": {"measures": [{"of": {"distinct": "patron.id"}}]}}),
            Value::Null,
        ),
        (ids(), named),
    ] {
        let refused = of_loans(show, filter).unwrap_err();
        let (CompileError::Closed { permission, .. } | CompileError::Forbidden { permission, .. }) =
            refused
        else {
            panic!("{refused}");
        };
        assert_eq!(permission, Permission::SeePatrons);
    }
}

/// Whose data a kept result has: the lines of a list name the patron, a summary all of them, and
/// a test on a list nobody.
#[test]
fn a_traced_report_says_whose_personal_fields_each_line_read() {
    let all = everything();
    let access = Access {
        permissions: &all,
        ..NOBODY
    };
    let of = |body: Value| {
        let report = open(&body.to_string()).unwrap();
        let answers = [];
        let plain = compile(filled(&report, &answers), access).unwrap();
        let traced = compile_traced(filled(&report, &answers), access, &[]).unwrap();
        assert_eq!(plain.patrons().columns, 0);
        assert_eq!(plain.patrons().anyone, traced.patrons().anyone);
        assert_eq!(plain.total(), traced.total());
        let line = |query: &Query| {
            let sql = query.lines(0, 1).sql;
            sql.split_once("\nFROM").unwrap().0.to_owned()
        };
        // The page also reads the groups as they are stored, for the rows behind a number.
        let mut own = line(&plain);
        for _ in plain.keys().iter().filter(|at| **at >= plain.width()) {
            own.truncate(own.rfind(", ").unwrap());
        }
        assert!(traced.keys().iter().all(|at| *at < traced.width()));
        let more = line(&traced).strip_prefix(&own).unwrap().to_owned();
        (more, traced.patrons())
    };
    let named = |columns| Patrons {
        columns,
        anyone: false,
    };
    // The surname and a test on the same patron are of one person, noted once.
    let (more, patrons) = of(json!({
        "version": 2, "entity": "loan",
        "show": {"rows": {"columns": [{"field": "item.barcode"}, {"field": "patron.surname"}]}},
        "filter": {"where": {"field": "patron.email", "is": "missing"}}
    }));
    assert_eq!((more.as_str(), patrons), (", t3.id", named(1)));
    // Found by the person, although the line does not name them.
    let (more, patrons) = of(json!({
        "version": 2, "entity": "loan",
        "show": {"summary": {"groups": [{"field": "branch.id"}], "measures": [{"of": {"count": "id"}}]}},
        "filter": {"where": {"field": "patron.surname", "is": {"equal": {"text": "Reis"}}}}
    }));
    assert!(more.starts_with(", json_group_array(DISTINCT t"), "{more}");
    assert_eq!(patrons, named(1));
    // Nothing personal, although it counts patrons.
    let (more, patrons) = of(json!({
        "version": 2, "entity": "patron",
        "show": {"summary": {"groups": [{"field": "category"}], "measures": [{"of": {"count": "id"}}]}}
    }));
    assert_eq!((more.as_str(), patrons), ("", Patrons::default()));
    // Of a list, the line does not say whom the test met.
    let (more, patrons) = of(json!({
        "version": 2, "entity": "item",
        "show": {"rows": {"columns": [{"field": "barcode"}]}},
        "filter": {"some": {"of": "loans", "where":
            {"where": {"field": "patron.surname", "is": {"equal": {"text": "Reis"}}}}}}
    }));
    assert_eq!(more, "");
    assert!(patrons.anyone);
}
