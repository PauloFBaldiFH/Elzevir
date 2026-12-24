// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::{Value, json};

use super::*;
use crate::reports::model::{BRANCHES, FixedList, Kind};
use crate::reports::studio;

/// Corpus entries C-07 and C-14 in one report: withdrawn Items, or Items not seen since a
/// day that is asked, with fields of the Work and of both branches.
fn example() -> Value {
    json!({
        "version": 2,
        "entity": "item",
        "questions": [
            {"name": "since", "title": "Not seen since"},
            {"name": "codes"}
        ],
        "show": {"rows": {
        "columns": [
            {"field": "barcode"},
            {"field": "instance.work.title", "title": "Title"},
            {"field": "instance.work.primary_agent.heading"},
            {"field": "home_branch.name"},
            {"field": "holding_branch.name"}
        ],
        "order": [{"by": "acquired_on", "descending": true}, {"by": "call_number"}]
        }},
        "filter": {"all": [
            {"any": [
                {"where": {"field": "withdrawn", "is": "yes"}},
                {"where": {"field": "last_seen", "is": "missing"}},
                {"where": {"field": "last_seen", "is": {"less": {"question": "since"}}}}
            ]},
            {"not": {"where": {"field": "barcode", "is": {"one_of_answers": "codes"}}}},
            {"where": {"field": "price", "is": {"at_least": {"amount": 1050}}}},
            {"where": {"field": "acquired_on", "is": {"at_most": {"day": "2026-12-31"}}}},
            {"where": {"field": "policy", "is": {"one_of": [{"number": 1}, {"number": 3}]}}}
        ]},
        "limit": 200
    })
}

/// The field of a column, by its place from 0.
fn shown(checked: &Checked, at: usize) -> &Reach {
    match &rows(checked).columns[at] {
        Shown::Field(column) => &column.field,
        Shown::List(_) => panic!("a list"),
    }
}

fn rows(checked: &Checked) -> &Rows<Reach, ReachMany> {
    match &checked.definition().show {
        Show::Rows(rows) => rows,
        Show::Summary(_) => panic!("a summary"),
    }
}

fn flaw(change: impl FnOnce(&mut Value)) -> Flaw {
    let mut body = example();
    change(&mut body);
    match Definition::read(&body.to_string()) {
        Err(ReadError::Flawed(flaw)) => flaw,
        other => panic!("expected a flaw, got {other:?}"),
    }
}

/// The mistake in a filter over Items with one question, `asked`.
fn filter_flaw(filter: &Value) -> Flaw {
    flaw(|body| {
        body["questions"] = json!([{"name": "asked"}]);
        body["filter"] = filter.clone();
    })
}

#[test]
fn a_report_is_read_checked_and_written_back_the_same() {
    let body = example();
    let definition: Definition = serde_json::from_value(body.clone()).unwrap();
    assert_eq!(serde_json::to_value(&definition).unwrap(), body);

    let checked = Definition::read(&body.to_string()).unwrap();
    let questions: Vec<_> = checked
        .questions()
        .map(|(question, asked)| (question.name.as_str(), asked.answer, asked.several))
        .collect();
    assert_eq!(
        questions,
        [("since", Answer::Day, false), ("codes", Answer::Text, true)]
    );
    let agent = shown(&checked, 2);
    let steps: Vec<_> = agent.steps.iter().map(|step| step.name).collect();
    assert_eq!(steps, ["instance", "work", "primary_agent"]);
    assert_eq!(agent.field.name, "heading");
    // A heading is never empty, and a Work without a main entry has none to show.
    assert!(!agent.field.optional && agent.optional());
}

#[test]
fn a_definition_needs_only_an_entity_and_a_column() {
    let checked = Definition::read(
        r#"{"version":2,"entity":"branch","show":{"rows":{"columns":[{"field":"name"}]}}}"#,
    )
    .unwrap();
    assert!(checked.definition().filter.is_none());
    assert_eq!(checked.questions().count(), 0);
}

#[test]
fn every_field_of_the_model_can_be_a_column_and_a_level_of_sorting() {
    for id in EntityId::ALL {
        for field in id.entity().fields {
            let body = json!({
                "version": 2, "entity": id,
                "show": {"rows": {"columns": [{"field": field.name}], "order": [{"by": field.name}]}}
            });
            let checked = Definition::read(&body.to_string()).unwrap();
            assert_eq!(shown(&checked, 0).field, field);
        }
    }
}

#[test]
fn neither_format_is_taken_for_the_other() {
    // In version 1 the number was the source: 2 meant Items with their Work and Hub.
    let old = r#"{"version":2,"columns":["item_id"],"filter":null}"#;
    assert!(serde_json::from_str::<studio::Definition>(old).is_ok());
    assert!(matches!(
        Definition::read(old),
        Err(ReadError::Unreadable(_))
    ));
    let new = example().to_string();
    assert!(serde_json::from_str::<studio::Definition>(&new).is_err());
    for version in [0, 1, 3] {
        let mut body = example();
        body["version"] = version.into();
        assert!(matches!(
            Definition::read(&body.to_string()),
            Err(ReadError::Unreadable(_))
        ));
    }
}

#[test]
fn a_name_outside_the_model_is_refused_wherever_it_is_written() {
    // Among them a column of the table that is not a field, a relation with no field after
    // it, and a statement.
    for path in [
        "",
        ".",
        "title",
        "home_branch",
        "instance.items",
        "instance.",
        "instance.item.barcode",
        "Barcode",
        "price_cents",
        "barcode; DROP TABLE items",
    ] {
        let expected = Flaw::UnknownField(path.to_owned());
        assert_eq!(
            flaw(|b| b["show"]["rows"]["columns"][0]["field"] = path.into()),
            expected
        );
        assert_eq!(
            flaw(|b| b["show"]["rows"]["order"][0]["by"] = path.into()),
            expected
        );
        assert_eq!(
            filter_flaw(&json!({"where": {"field": path, "is": "missing"}})),
            expected
        );
    }
}

#[test]
fn a_list_is_tested_by_one_of_its_rows() {
    // Items of Works that credit Agent 7 as translator (role 3) on one contribution.
    let credited = json!({"all": [
        {"where": {"field": "agent.id", "is": {"equal": {"number": 7}}}},
        {"where": {"field": "role", "is": {"equal": {"question": "role"}}}}
    ]});
    let mut body = json!({
        "version": 2, "entity": "item", "questions": [{"name": "role"}],
        "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"some": {"of": "instance.work.contributions", "where": credited}}
    });
    let checked = Definition::read(&body.to_string()).unwrap();
    let Some(Filter::Some(related)) = &checked.definition().filter else {
        panic!("not a list");
    };
    assert_eq!(related.of.steps.len(), 2);
    assert_eq!(related.of.many.target, EntityId::Contribution);
    let written: Definition = serde_json::from_value(body.clone()).unwrap();
    assert_eq!(serde_json::to_value(written).unwrap(), body);

    // A list inside a list, and one with no condition.
    body["entity"] = "work".into();
    body["questions"] = json!([]);
    body["filter"] = json!({"not": {"some": {"of": "instances", "where": {
        "some": {"of": "identifiers"}
    }}}});
    assert!(Definition::read(&body.to_string()).is_ok());

    // What is inside is named from the list, not from the report.
    let mut wrong = |filter: Value| {
        body["filter"] = filter;
        match Definition::read(&body.to_string()) {
            Err(ReadError::Flawed(flaw)) => flaw,
            other => panic!("expected a flaw, got {other:?}"),
        }
    };
    assert_eq!(
        wrong(json!({"some": {"of": "instances", "where": {
            "where": {"field": "summary", "is": "missing"}
        }}})),
        Flaw::UnknownField("summary".into())
    );
    for path in ["hub", "title", "", "instances.items"] {
        assert_eq!(
            wrong(json!({"some": {"of": path}})),
            Flaw::UnknownList(path.into())
        );
    }
    let nested = (0..12).fold(
        json!({"some": {"of": "contributions"}}),
        |inner, _| json!({"not": inner}),
    );
    assert_eq!(
        wrong(nested),
        Flaw::TooMany {
            part: Part::Depth,
            limit: 12
        }
    );
}

#[test]
fn a_value_must_fit_the_field_it_is_compared_with() {
    let wrong = |field: &str, expected| Flaw::WrongValue {
        field: field.to_owned(),
        expected,
    };
    for (field, is, expected) in [
        (
            "barcode",
            json!({"equal": {"number": 1}}),
            wrong("barcode", Answer::Text),
        ),
        (
            "price",
            json!({"more": {"number": 10}}),
            wrong("price", Answer::Amount),
        ),
        (
            "lost_on",
            json!({"less": {"text": "2026-01-01"}}),
            wrong("lost_on", Answer::Day),
        ),
        (
            "location",
            json!({"one_of": [{"number": 1}, {"text": "Hall"}]}),
            wrong("location", Answer::Number),
        ),
        (
            "call_number",
            json!({"contains": {"text": " \u{301} "}}),
            Flaw::NothingToFind("call_number".into()),
        ),
        (
            "price",
            json!({"starts_with": {"amount": 100}}),
            Flaw::NotText("price".into()),
        ),
        (
            "policy",
            json!("missing"),
            Flaw::NeverMissing("policy".into()),
        ),
        ("lost_on", json!("yes"), Flaw::NotYesNo("lost_on".into())),
        ("policy", json!({"one_of": []}), Flaw::EmptyGroup),
    ] {
        let filter = json!({"where": {"field": field, "is": is}});
        assert_eq!(filter_flaw(&filter), expected, "{field}");
    }
    for group in ["all", "any"] {
        assert_eq!(filter_flaw(&json!({group: []})), Flaw::EmptyGroup);
    }
}

#[test]
fn a_field_stands_in_for_one_of_its_type_that_can_be_missing() {
    let column =
        |field: &str| flaw(|body| body["show"]["rows"]["columns"][0] = json!({ "field": field }));
    let path = "call_number|instance.work.classification";
    let mut body = example();
    body["show"]["rows"]["columns"][0] = json!({ "field": path });
    let checked = Definition::read(&body.to_string()).unwrap();
    let read: Vec<_> = shown(&checked, 0)
        .each()
        .map(|field| field.field.name)
        .collect();
    assert_eq!(read, ["call_number", "classification"]);
    let unalike = "call_number|instance.work.title";
    assert_eq!(column(unalike), Flaw::Unalike(unalike.into()));
    // An identifier of one entity says nothing about another.
    let ids = "home_branch.id|instance.id";
    assert_eq!(column(ids), Flaw::Unalike(ids.into()));
    let whole = "instance.work.title|barcode";
    assert_eq!(column(whole), Flaw::NeverMissing(whole.into()));
    assert_eq!(column("barcode|barcode"), Flaw::Repeated("barcode".into()));
    assert_eq!(column("barcode|"), Flaw::UnknownField(String::new()));
    assert_eq!(column("barcode|title"), Flaw::UnknownField("title".into()));
    let five = Flaw::TooMany {
        part: Part::Fields,
        limit: 4,
    };
    let many = "barcode|inventory_number|instance.edition|instance.place|instance.publisher";
    assert_eq!(column(many), five);
}

#[test]
fn a_day_can_be_counted_from_the_run_up_to_a_hundred_years() {
    let is = |field: &str, operand: Value| {
        filter_flaw(&json!({"where": {"field": field, "is": {"less": operand}}}))
    };
    for operand in [
        json!({"today": -37_000}),
        json!({"month": 1212}),
        json!({"year": i32::MIN}),
    ] {
        assert_eq!(is("last_seen", operand), Flaw::TooFar("last_seen".into()));
    }
    let not_a_day = Flaw::WrongValue {
        field: "price".into(),
        expected: Answer::Amount,
    };
    assert_eq!(is("price", json!({"today": 0})), not_a_day);
}

#[test]
fn sorting_by_a_column_keeps_the_order_of_the_author_for_ties() {
    let mut body = example();
    let read = |body: &Value| Definition::read(&body.to_string()).unwrap();
    assert!(!read(&body).sorts() && read(&body).sorted(0, false).is_none());

    body.as_object_mut().unwrap().remove("limit");
    body["show"]["rows"]["order"] = json!([{"by": "call_number"}, {"by": "barcode"}]);
    let report = read(&body);
    let order = |report: &Checked| -> Vec<_> {
        let levels = rows(report).order.iter();
        levels
            .map(|level| match &level.by {
                By::Field(by) => (by.field.name, level.descending),
                By::Column { .. } => panic!("a list"),
            })
            .collect()
    };
    let by_title = report.sorted(1, true).unwrap();
    assert_eq!(
        order(&by_title),
        [("title", true), ("call_number", false), ("barcode", false)]
    );
    // The column takes the place it had.
    let by_barcode = report.sorted(0, false).unwrap();
    assert_eq!(
        order(&by_barcode),
        [("barcode", false), ("call_number", false)]
    );
    assert_eq!(rows(&by_barcode).columns, rows(&report).columns);
    assert!(report.sorted(5, false).is_none());

    body["show"] = json!({"summary": {"measures": [{"of": {"count": "id"}}]}});
    assert!(!read(&body).sorts());
}

#[test]
fn a_summary_is_sorted_by_what_it_shows() {
    let mut body = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "home_branch.name"}, {"field": "lost"}],
            "measures": [{"of": {"count": "id"}}, {"of": {"sum": "price"}}],
            "order": [
                {"by": {"measure": {"count": "id"}}, "descending": true},
                {"by": {"group": "lost"}}
            ]
        }}
    });
    let read = |body: &Value| Definition::read(&body.to_string());
    let flaw = |body: &Value| match read(body) {
        Err(ReadError::Flawed(flaw)) => flaw,
        other => panic!("{other:?}"),
    };
    let report = read(&body).unwrap();
    let order = |report: &Checked| -> Vec<_> {
        let Show::Summary(summary) = &report.definition().show else {
            panic!("rows");
        };
        let named = |by: &Ranked<Reach>| match by {
            Ranked::Group(field) => field.field.name,
            Ranked::Measure(of) => of.field().field.name,
        };
        (summary.order.iter())
            .map(|level| (named(&level.by), level.descending))
            .collect()
    };
    assert_eq!(order(&report), [("id", true), ("lost", false)]);
    // The columns are the groups and then the measures.
    let by_price = report.sorted(3, true).unwrap();
    assert_eq!(
        order(&by_price),
        [("price", true), ("id", true), ("lost", false)]
    );
    let by_loss = report.sorted(1, true).unwrap();
    assert_eq!(order(&by_loss), [("lost", true), ("id", true)]);
    assert!(report.sorted(4, false).is_none());

    // A ranking keeps its first lines, and in another order they would be others.
    body["limit"] = json!(10);
    assert!(!read(&body).unwrap().sorts());

    for (level, refused) in [
        (
            json!({"group": "barcode"}),
            Flaw::NotShown("barcode".into()),
        ),
        (
            json!({"measure": {"distinct": "id"}}),
            Flaw::NotShown("id".into()),
        ),
        (json!({"group": "lost"}), Flaw::Repeated("lost".into())),
    ] {
        body["show"]["summary"]["order"][0] = json!({ "by": level });
        assert_eq!(flaw(&body), refused);
    }
    body["show"]["summary"]["order"] = json!(vec![json!({"by": {"group": "lost"}}); 9]);
    let limit = Flaw::TooMany {
        part: Part::Order,
        limit: 8,
    };
    assert_eq!(flaw(&body), limit);
}

/// Branches with at least so many Items, as asked, that also pass this.
fn keeping(keep: &Value) -> Value {
    json!({
            "version": 2, "entity": "item",
            "questions": [{"name": "least"}],
            "show": {"summary": {
                "groups": [{"field": "home_branch.name"}],
                "measures": [{"of": {"count": "id"}}],
                "keep": {"all": [
                    {"where": {"field": {"count": "id"}, "is": {"at_least": {"question": "least"}}}},
                    keep
                ]}
            }}
    })
}

#[test]
fn a_summary_has_a_column_for_each_value_of_a_field_it_does_not_group_by() {
    let summary = |across: &str| {
        json!({
            "version": 2, "entity": "item",
            "show": {"summary": {
                "groups": [{"field": "main_class"}], "across": across,
                "measures": [{"of": {"count": "id"}}]
            }}
        })
    };
    let report = open(&summary("instance.content").to_string()).unwrap();
    let Show::Summary(shown) = &report.definition().show else {
        panic!("rows");
    };
    assert_eq!(shown.across.as_ref().unwrap().field.name, "content");
    // Sorting is by what is over the whole line.
    assert!(report.sorted(1, true).is_some());
    assert!(report.sorted(2, true).is_none());
    assert_eq!(
        flaw(|body| *body = summary("main_class")),
        Flaw::Repeated("main_class".into())
    );
    assert_eq!(
        flaw(|body| *body = summary("content")),
        Flaw::UnknownField("content".into())
    );
}

#[test]
fn a_summary_keeps_the_lines_whose_measures_pass() {
    let read = |keep: Value| Definition::read(&keeping(&keep).to_string());
    let test = |measure: &str, field: &str, is: Value| {
        read(json!({"where": {"field": {measure: field}, "is": is}}))
    };
    // A measure the summary does not show can decide, and is compared as what it measures.
    let report = test("sum", "price", json!({"more": {"amount": 1000}})).unwrap();
    let asked: Vec<_> = report.questions().map(|(_, asked)| asked).collect();
    assert_eq!(asked[0].answer, Answer::Number);
    assert_eq!(asked[0].measure, Some(Measurement::Count(())));
    assert_eq!(asked[0].choice, None);
    for (measure, field, is) in [
        (
            "count",
            "home_branch.id",
            json!({"one_of": [{"number": 1}]}),
        ),
        ("distinct", "barcode", json!({"less": {"number": 3}})),
        ("average", "price", json!({"at_most": {"amount": 1000}})),
        ("greatest", "acquired_on", json!({"less": {"year": -1}})),
        ("least", "price", json!("missing")),
    ] {
        assert!(test(measure, field, is).is_ok(), "{measure} {field}");
    }
    assert!(
        read(json!({"not": {"any": [
            {"where": {"field": {"count": "price"}, "is": {"equal": {"number": 0}}}}
        ]}}))
        .is_ok()
    );
}

#[test]
fn a_line_is_kept_by_a_test_its_measure_can_take() {
    let read = |keep: Value| Definition::read(&keeping(&keep).to_string());
    let test = |measure: &str, field: &str, is: Value| {
        read(json!({"where": {"field": {measure: field}, "is": is}}))
    };
    let flaw = |read: Result<Checked, ReadError>| match read {
        Err(ReadError::Flawed(flaw)) => flaw,
        other => panic!("{other:?}"),
    };
    for (measure, field, is, refused) in [
        // How many barcodes is a number, whatever a barcode is.
        (
            "count",
            "barcode",
            json!({"equal": {"text": "A1"}}),
            Flaw::WrongValue {
                field: "barcode".into(),
                expected: Answer::Number,
            },
        ),
        (
            "count",
            "barcode",
            json!({"contains": {"text": "A1"}}),
            Flaw::NotText("barcode".into()),
        ),
        (
            "count",
            "price",
            json!("missing"),
            Flaw::NeverMissing("price".into()),
        ),
        (
            "distinct",
            "restricted",
            json!("yes"),
            Flaw::NotYesNo("restricted".into()),
        ),
        (
            "sum",
            "barcode",
            json!("present"),
            Flaw::NotMeasured("barcode".into()),
        ),
        (
            "count",
            "nothing",
            json!("present"),
            Flaw::UnknownField("nothing".into()),
        ),
    ] {
        assert_eq!(flaw(test(measure, field, is)), refused);
    }
    assert_eq!(flaw(read(json!({"any": []}))), Flaw::EmptyGroup);
    // A line of a summary has no list of its own.
    assert!(matches!(
        read(json!({"some": {"of": "holds"}})),
        Err(ReadError::Unreadable(_))
    ));
    // Its parts count with those of the filter.
    let one = json!({"where": {"field": {"count": "id"}, "is": {"more": {"number": 0}}}});
    let mut many = keeping(&json!({"all": vec![one; 60]}));
    many["filter"] =
        json!({"all": vec![json!({"where": {"field": "id", "is": {"more": {"number": 0}}}}); 60]});
    assert_eq!(
        flaw(Definition::read(&many.to_string())),
        Flaw::TooMany {
            part: Part::Conditions,
            limit: 96
        }
    );
}

#[test]
fn a_chart_is_of_a_measure_with_a_size_for_each_group() {
    let read = |groups: Value, chart: Value| {
        let body = json!({
            "version": 2, "entity": "item",
            "show": {"summary": {"groups": groups, "chart": chart, "measures": [
                {"of": {"count": "id"}}, {"of": {"count": "id"}, "share": true},
                {"of": {"least": "acquired_on"}}, {"of": {"greatest": "price"}}
            ]}}
        });
        match Definition::read(&body.to_string()) {
            Ok(checked) => Ok(checked.definition().clone()),
            Err(ReadError::Flawed(flaw)) => Err(flaw),
            other => panic!("{other:?}"),
        }
    };
    let groups = json!([{"field": "lost"}]);
    for (draw, refused) in [("bars", &[3][..]), ("lines", &[3]), ("shares", &[1, 3, 4])] {
        for measure in 0..6 {
            let read = read(groups.clone(), json!({"draw": draw, "measure": measure}));
            if refused.contains(&measure) || measure == 0 || measure == 5 {
                assert_eq!(read, Err(Flaw::NoChart(measure)), "{draw}");
            } else {
                assert!(read.is_ok(), "{draw} {measure}");
            }
        }
    }
    let series = |groups: &Value, series: &str| {
        read(
            groups.clone(),
            json!({"draw": "bars", "measure": 1, "series": series}),
        )
    };
    let two = json!([{"field": "lost"}, {"field": "home_branch.name"}]);
    assert!(series(&two, "group").is_ok());
    assert_eq!(series(&groups, "group"), Err(Flaw::NoSeries));
    assert_eq!(series(&two, "across"), Err(Flaw::NoSeries));
    let whole = read(json!([]), json!({"draw": "bars", "measure": 1}));
    assert_eq!(whole, Err(Flaw::NoChart(1)));
}

#[test]
fn only_what_adds_up_has_a_percentage_or_a_total() {
    let summary = |measures: Value| {
        let body = json!({
            "version": 2, "entity": "item",
            "show": {"summary": {
                "groups": [{"field": "lost"}], "measures": measures, "totals": true
            }}
        });
        Definition::read(&body.to_string())
    };
    // A count and its percentage are two measures.
    let both = json!([{"of": {"count": "id"}}, {"of": {"count": "id"}, "share": true}]);
    assert!(summary(both).is_ok());
    let flaw = |read: Result<Checked, ReadError>| match read {
        Err(ReadError::Flawed(flaw)) => flaw,
        other => panic!("{other:?}"),
    };
    let share = |of: Value| json!({"of": of, "share": true});
    let twice = json!([
        share(json!({"sum": "price"})),
        share(json!({"sum": "price"}))
    ]);
    assert_eq!(flaw(summary(twice)), Flaw::Repeated("price".into()));
    for measure in ["distinct", "average", "least", "greatest"] {
        let refused = summary(json!([share(json!({measure: "price"}))]));
        assert_eq!(flaw(refused), Flaw::NotMeasured("price".into()));
    }

    let rows = |totals: Value| {
        let holds = |measure: Value| json!({"list": {"of": "items"}, "read": measure});
        let body = json!({
            "version": 2, "entity": "instance",
            "show": {"rows": {
                "columns": [
                    {"field": "id"}, {"field": "title"},
                    holds(json!({"measure": {"count": "id"}})),
                    holds(json!({"measure": {"sum": "price"}})),
                    holds(json!({"measure": {"distinct": "home_branch.id"}})),
                    holds(json!({"joined": "barcode"}))
                ],
                "totals": totals
            }}
        });
        Definition::read(&body.to_string())
    };
    assert!(rows(json!([4, 3])).is_ok());
    for place in [0, 1, 2, 5, 6, 7] {
        assert_eq!(flaw(rows(json!([place]))), Flaw::NoTotal(place));
    }
    assert_eq!(flaw(rows(json!([3, 3]))), Flaw::NoTotal(3));
}

#[test]
fn a_column_over_a_list_reads_what_can_be_joined_or_measured() {
    let mut body = json!({
        "version": 2, "entity": "work", "questions": [{"name": "role"}],
        "show": {"rows": {
            "columns": [
                {"field": "title"},
                {"list": {
                    "of": "contributions",
                    "where": {"where": {"field": "role", "is": {"equal": {"question": "role"}}}}
                }, "read": {"joined": "agent.heading"}, "title": "Translators"},
                {"list": {"of": "instances"}, "read": {"measure": {"count": "id"}}}
            ],
            "order": [{"by": {"column": 3}, "descending": true}, {"by": "title"}]
        }}
    });
    let read = |body: &Value| Definition::read(&body.to_string());
    let report = read(&body).unwrap();
    // The question is asked although no filter of the rows uses it.
    assert_eq!(report.questions().count(), 1);
    // Written as read, so a revision keeps what its author made.
    let written = serde_json::to_value(serde_json::from_value::<Definition>(body.clone()).unwrap());
    assert_eq!(written.unwrap(), body);
    let order = |report: &Checked| -> Vec<_> {
        (rows(report).order.iter())
            .map(|level| match &level.by {
                By::Field(by) => (by.field.name.to_owned(), level.descending),
                By::Column { column } => (column.to_string(), level.descending),
            })
            .collect()
    };
    let named = |name: &str, descending| (name.to_owned(), descending);
    let by_translators = report.sorted(1, false).unwrap();
    let levels = [named("2", false), named("3", true), named("title", false)];
    assert_eq!(order(&by_translators), levels);

    let mut refused = |at: &str, value: Value| {
        let before = body.clone();
        *body.pointer_mut(at).unwrap() = value;
        let flaw = match read(&body) {
            Err(ReadError::Flawed(flaw)) => flaw,
            other => panic!("{other:?}"),
        };
        body = before;
        flaw
    };
    let columns = "/show/rows/columns";
    let read_of = |at: usize| format!("{columns}/{at}/read");
    for (at, value, flaw) in [
        (
            format!("{columns}/2/list/of"),
            json!("items"),
            Flaw::UnknownList("items".into()),
        ),
        (
            read_of(2),
            json!({"joined": "nothing"}),
            Flaw::UnknownField("nothing".into()),
        ),
        (
            read_of(1),
            json!({"joined": "agent.kind"}),
            Flaw::NotJoined("agent.kind".into()),
        ),
        (
            read_of(1),
            json!({"measure": {"sum": "agent.heading"}}),
            Flaw::NotMeasured("agent.heading".into()),
        ),
        (
            format!("{columns}/1/title"),
            json!(" "),
            Flaw::BadTitle(" ".into()),
        ),
        // The first column is a field, which has a name to sort by, and there is no fourth.
        (
            "/show/rows/order/0/by/column".into(),
            json!(1),
            Flaw::NoListAt(1),
        ),
        (
            "/show/rows/order/0/by/column".into(),
            json!(4),
            Flaw::NoListAt(4),
        ),
        (
            "/show/rows/order/0/by/column".into(),
            json!(0),
            Flaw::NoListAt(0),
        ),
        (
            "/show/rows/order/1/by".into(),
            json!({"column": 3}),
            Flaw::NoListAt(3),
        ),
    ] {
        assert_eq!(refused(&at, value), flaw, "{at}");
    }
}

#[test]
fn a_day_has_parts_and_nothing_else_does() {
    let read = |field: &str, is: Value| {
        let body = json!({
            "version": 2, "entity": "item", "questions": [{"name": "when"}],
            "show": {"summary": {"groups": [{"field": field}], "measures": [{"of": {"count": "id"}}]}},
            "filter": {"where": {"field": field, "is": is}}
        });
        Definition::read(&body.to_string())
    };
    let asked = |part: &str, answer: Answer, choice: Option<Choice>| {
        let is = json!({"equal": {"question": "when"}});
        let report = read(&format!("acquired_on.{part}"), is).unwrap();
        let (_, asked) = report.questions().next().unwrap();
        assert_eq!((asked.answer, asked.choice), (answer, choice), "{part}");
        assert_eq!(asked.field.name, "acquired_on");
        assert_eq!(asked.part.unwrap().name(), part);
    };
    asked("year", Answer::Number, None);
    asked("month", Answer::Day, None);
    asked("week", Answer::Day, None);
    asked("day_of_month", Answer::Number, None);
    let fixed = |list| Some(Choice::Fixed(list));
    asked("weekday", Answer::Number, fixed(FixedList::Weekday));
    asked(
        "month_of_year",
        Answer::Number,
        fixed(FixedList::MonthOfYear),
    );

    let when = json!({"one_of_answers": "when"});
    for (field, refused) in [
        ("barcode.year", Flaw::UnknownField("barcode.year".into())),
        (
            "acquired_on.hour",
            Flaw::UnknownField("acquired_on.hour".into()),
        ),
        ("year", Flaw::UnknownField("year".into())),
        (
            "acquired_on.year.year",
            Flaw::UnknownField("acquired_on.year.year".into()),
        ),
        // The first day of a month would be taken for a day.
        (
            "acquired_on.month|last_seen",
            Flaw::Unalike("acquired_on.month|last_seen".into()),
        ),
    ] {
        match read(field, when.clone()) {
            Err(ReadError::Flawed(flaw)) => assert_eq!(flaw, refused),
            other => panic!("{field}: {other:?}"),
        }
    }
    for field in [
        "acquired_on.month|last_seen.month",
        "acquired_on.year|instance.publication_year",
    ] {
        assert!(read(field, when.clone()).is_ok(), "{field}");
    }
}

#[test]
fn a_question_offers_the_list_of_its_fields() {
    let asks =
        |field: &str| json!({"where": {"field": field, "is": {"equal": {"question": "it"}}}});
    let asked = |parts: Vec<Value>| {
        let body = json!({
            "version": 2, "entity": "item", "questions": [{"name": "it"}],
            "show": {"rows": {"columns": [{"field": "id"}]}},
            "filter": {"any": parts}
        });
        let checked = Definition::read(&body.to_string()).unwrap();
        let (_, asked) = checked.questions().next().unwrap();
        (asked.field.name, asked.choice)
    };
    let list = |entity: EntityId, field: &str| match entity.entity().field(field).unwrap().kind {
        Kind::Coded(list) => Choice::Named(list),
        Kind::Fixed(list) => Choice::Fixed(list),
        other => panic!("{other:?} is no list"),
    };

    let location = list(EntityId::Item, "location");
    assert_eq!(asked(vec![asks("location")]), ("location", Some(location)));
    assert_eq!(asked(vec![asks("lost")]), ("lost", Some(Choice::YesNo)));
    assert_eq!(asked(vec![asks("barcode")]), ("barcode", None));
    assert_eq!(asked(vec![asks("instance.id")]), ("id", None));
    // Both branches of an Item are of one list; a location and a collection are not.
    assert_eq!(
        asked(vec![asks("home_branch.id"), asks("holding_branch.id")]),
        ("id", Some(Choice::Named(BRANCHES)))
    );
    assert_eq!(
        asked(vec![asks("location"), asks("collection"), asks("location")]),
        ("location", None)
    );
    // In a list, the fields are of the entity the list leads to.
    let role = json!({"some": {"of": "instance.work.contributions", "where": asks("role")}});
    let relator = list(EntityId::Contribution, "role");
    assert_eq!(asked(vec![role]), ("role", Some(relator)));
}

#[test]
fn a_question_is_declared_once_used_and_takes_one_kind_of_answer() {
    let asks =
        |field: &str| json!({"where": {"field": field, "is": {"equal": {"question": "asked"}}}});
    let name = || "asked".to_owned();
    // A yes or no, a code and an identifier are all numbers, so one answer can serve them.
    let shared = json!({
        "version": 2, "entity": "item", "questions": [{"name": "asked"}],
        "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"any": [asks("withdrawn"), asks("policy"), asks("home_branch.id")]}
    });
    assert!(Definition::read(&shared.to_string()).is_ok());

    assert_eq!(
        filter_flaw(&json!({"all": [asks("barcode"), asks("policy")]})),
        Flaw::AmbiguousQuestion(name())
    );
    assert_eq!(
        filter_flaw(&json!({"all": [
            asks("barcode"),
            {"where": {"field": "barcode", "is": {"one_of_answers": "asked"}}}
        ]})),
        Flaw::AmbiguousQuestion(name())
    );
    assert_eq!(
        filter_flaw(&json!({"where": {"field": "withdrawn", "is": "yes"}})),
        Flaw::UnusedQuestion(name())
    );
    assert_eq!(
        flaw(|b| b["questions"] = json!([{"name": "codes"}])),
        Flaw::UnknownQuestion("since".into())
    );
    assert_eq!(
        flaw(|b| b["questions"][1]["name"] = "since".into()),
        Flaw::RepeatedQuestion("since".into())
    );
    for bad in ["", "Since", "since when", "?", &"a".repeat(41)] {
        assert_eq!(
            flaw(|b| b["questions"][0]["name"] = bad.into()),
            Flaw::BadQuestionName(bad.to_owned())
        );
    }
}

#[test]
fn titles_and_repetitions_are_refused_where_they_mislead() {
    for bad in ["", "  ", "two\nlines", &"t".repeat(101)] {
        let expected = Flaw::BadTitle(bad.to_owned());
        assert_eq!(
            flaw(|b| b["show"]["rows"]["columns"][1]["title"] = bad.into()),
            expected
        );
        assert_eq!(flaw(|b| b["questions"][0]["title"] = bad.into()), expected);
    }
    assert_eq!(
        flaw(|b| b["show"]["rows"]["columns"][1]["field"] = "barcode".into()),
        Flaw::Repeated("barcode".into())
    );
    assert_eq!(
        flaw(|b| b["show"]["rows"]["order"][1]["by"] = "acquired_on".into()),
        Flaw::Repeated("acquired_on".into())
    );
}

#[test]
fn a_summary_measures_only_what_has_a_measure() {
    let body = json!({
        "version": 2, "entity": "work",
        "show": {"summary": {
            "groups": [{"field": "classification_scheme"}],
            "measures": [
                {"of": {"count": "id"}, "title": "Works"},
                {"of": {"distinct": "hub.id"}},
                {"of": {"sum": "item_count"}},
                {"of": {"average": "item_count"}},
                {"of": {"greatest": "item_count"}}
            ]
        }}
    });
    let read = |body: &Value| match Definition::read(&body.to_string()) {
        Ok(_) => None,
        Err(ReadError::Flawed(flaw)) => Some(flaw),
        Err(other) => panic!("{other}"),
    };
    assert_eq!(read(&body), None);
    let written: Definition = serde_json::from_value(body.clone()).unwrap();
    assert_eq!(serde_json::to_value(written).unwrap(), body);

    let with = |measures: Value| {
        let mut body = body.clone();
        body["show"]["summary"]["measures"] = measures;
        read(&body)
    };
    assert_eq!(with(json!([])), Some(Flaw::NothingShown));
    for (measure, path) in [
        (json!({"sum": "id"}), "id"),
        (json!({"average": "title"}), "title"),
        (
            json!({"greatest": "classification_scheme"}),
            "classification_scheme",
        ),
    ] {
        let expected = Flaw::NotMeasured(path.to_owned());
        assert_eq!(with(json!([{"of": measure}])), Some(expected));
    }
    assert_eq!(
        with(json!([{"of": {"count": "id"}}, {"of": {"count": "id"}, "title": "Again"}])),
        Some(Flaw::Repeated("id".into()))
    );
    assert_eq!(
        with(json!([{"of": {"count": "instances"}}])),
        Some(Flaw::UnknownField("instances".into()))
    );

    // A day has a first and a last, and no sum.
    let mut items = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {"measures": [
            {"of": {"least": "acquired_on"}}, {"of": {"sum": "price"}}
        ]}}
    });
    assert_eq!(read(&items), None);
    items["show"]["summary"]["measures"][0]["of"] = json!({"sum": "acquired_on"});
    assert_eq!(read(&items), Some(Flaw::NotMeasured("acquired_on".into())));
}

#[test]
fn every_part_has_a_limit() {
    let many = |part, limit| Flaw::TooMany { part, limit };
    let yes = || json!({"where": {"field": "withdrawn", "is": "yes"}});
    assert_eq!(
        flaw(|b| b["show"]["rows"]["columns"] = json!([])),
        Flaw::NothingShown
    );
    assert_eq!(
        flaw(|b| b["show"]["rows"]["columns"] = vec![json!({"field": "id"}); 65].into()),
        many(Part::Columns, 64)
    );
    assert_eq!(
        flaw(|b| b["questions"] = vec![json!({"name": "q"}); 17].into()),
        many(Part::Questions, 16)
    );
    assert_eq!(
        flaw(|b| b["show"]["rows"]["order"] = vec![json!({"by": "id"}); 9].into()),
        many(Part::Order, 8)
    );
    // The group is a part as well.
    assert_eq!(
        filter_flaw(&json!({"all": vec![yes(); 96]})),
        many(Part::Conditions, 96)
    );
    let nested = |levels| (0..levels).fold(yes(), |inner, _| json!({"not": inner}));
    assert_eq!(filter_flaw(&nested(12)), many(Part::Depth, 12));

    let mut widest = example();
    widest["questions"] = json!([]);
    widest["filter"] = json!({"all": vec![yes(); 95]});
    assert!(Definition::read(&widest.to_string()).is_ok());
    widest["filter"] = nested(11);
    assert!(Definition::read(&widest.to_string()).is_ok());

    for limit in [json!(0), json!(-1), json!(4_294_967_296_u64)] {
        let mut body = example();
        body["limit"] = limit;
        assert!(Definition::read(&body.to_string()).is_err());
    }
}

#[test]
fn hostile_text_is_refused_before_it_costs_anything() {
    let padded = |spaces: usize| {
        let body = r#"{"version":2,"entity":"item","show":{"rows":{"columns":[{"field":"id"}]}}}"#;
        format!("{body}{}", " ".repeat(spaces - body.len()))
    };
    assert!(Definition::read(&padded(MAX_TEXT)).is_ok());
    assert!(matches!(
        Definition::read(&padded(MAX_TEXT + 1)),
        Err(ReadError::TooLong)
    ));
    let deep = format!(
        r#"{{"version":2,"entity":"item","show":{{"rows":{{"columns":[{{"field":"id"}}]}}}},"filter":{}"#,
        r#"{"not":"#.repeat(1000)
    );
    assert!(matches!(
        Definition::read(&deep),
        Err(ReadError::Unreadable(_))
    ));
}

/// The amounts of Acquisitions, kept in millionths, add up and are drawn as those in cents.
#[test]
fn a_price_has_a_total_and_a_chart() {
    let read = |show: Value| {
        let body = json!({"version": 2, "entity": "fund", "show": show});
        Definition::read(&body.to_string()).is_ok()
    };
    for (place, total) in [(1, false), (2, true)] {
        let columns = json!([{"field": "code"}, {"field": "ordered_amount"}]);
        assert_eq!(
            read(json!({"rows": {"columns": columns, "totals": [place]}})),
            total
        );
    }
    for measure in ["sum", "average", "least", "greatest"] {
        assert!(
            read(json!({"summary": {
                "groups": [{"field": "code"}],
                "measures": [{"of": {measure: "ordered_amount"}}],
                "chart": {"draw": "bars", "measure": 1}
            }})),
            "{measure}"
        );
    }
}
