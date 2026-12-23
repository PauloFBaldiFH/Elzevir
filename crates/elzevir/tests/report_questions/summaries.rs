// SPDX-License-Identifier: GPL-3.0-or-later
//! What a summary keeps and adds up, on the page that runs it
//! (docs/specs/operations/reports.md, "Report definition", item 3).

use serde_json::json;

use super::{STUDIO, keep, run, shelve, stacks};
use crate::report_favorites::sharing_accounts;
use crate::{assert_status, request, sign_in, start};

#[test]
fn a_summary_asks_what_a_line_must_measure_to_stay() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let by_branch = json!({
        "version": 2, "entity": "item", "questions": [{"name": "least"}],
        "show": {"summary": {
            "groups": [{"field": "home_branch.name"}],
            "measures": [{"of": {"sum": "price"}}],
            "keep": {"where": {
                "field": {"count": "barcode"}, "is": {"at_least": {"question": "least"}}
            }}
        }}
    });
    assert_status(&keep(addr, &sender, "Large branches", &by_branch), 303);
    let path = format!("{STUDIO}/1/rodar");
    let form = request(addr, "GET", &path, &sender, "");
    assert!(
        form.contains(r#"<label for="q-least">Barcode: how many</label>"#),
        "{form}"
    );
    assert!(form.contains(r#"inputmode="numeric""#));

    // 900 Items in one branch, 300 in the other, 10.50 each.
    let both = run(addr, &sender, &path, "q.least=300");
    assert!(both.contains("2 lines in the whole report."), "{both}");
    let large = run(addr, &sender, &path, "q.least=301");
    assert!(large.contains("1 line in the whole report."), "{large}");
    assert!(large.contains("<tr><td>East</td><td>9450.00</td></tr>"));
    let none = run(addr, &sender, &path, "q.least=901");
    assert!(none.contains("No line passes the filter"));
}

#[test]
fn percentages_add_up_and_the_total_is_of_the_whole_report() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let by_branch = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "home_branch.name"}],
            "measures": [
                {"of": {"count": "id"}, "title": "Copies"},
                {"of": {"count": "id"}, "share": true},
                {"of": {"sum": "price"}}
            ],
            "totals": true
        }}
    });
    assert_status(&keep(addr, &sender, "By branch", &by_branch), 303);
    let path = format!("{STUDIO}/1/rodar");
    let page = run(addr, &sender, &path, "");
    for part in [
        ">Item ID: how many (%)</button>",
        "<tr><td>East</td><td>900</td><td>75.00</td><td>9450.00</td></tr>",
        "<tr><td>West</td><td>300</td><td>25.00</td><td>3150.00</td></tr>",
        r#"<tfoot><tr><th scope="row">Total of the report</th><td>1200</td><td>100.00</td><td>12600.00</td></tr></tfoot>"#,
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    let csv = run(addr, &sender, &path, "size=50&format=csv");
    assert!(
        csv.contains("East,900,75.00,9450.00\r\nWest,300,25.00,3150.00\r\n")
            && csv.contains("Total of the report,1200,100.00,12600.00\r\n"),
        "{csv}"
    );
    let json = run(addr, &sender, &path, "size=50&format=json");
    assert!(
        json.contains(r#""total":2,"totals":[null,1200,100.00,12600.00]}"#),
        "{json}"
    );

    // The rows themselves: 50 on the page, all of them in the total.
    let prices = json!({
        "version": 2, "entity": "item",
        "show": {"rows": {
            "columns": [{"field": "price"}, {"field": "barcode"}], "totals": [1]
        }}
    });
    assert_status(&keep(addr, &sender, "Prices", &prices), 303);
    let page = run(addr, &sender, &format!("{STUDIO}/2/rodar"), "sort=-2");
    assert_eq!(page.matches("<td>10.50</td>").count(), 50);
    assert!(
        page.contains(
            r#"<tr><th scope="row">12600.00</th><td>Total of the report</td></tr></tfoot>"#
        ),
        "{page}"
    );
}

/// What is written between the start of `part` and the next tag, each time it is there.
fn between<'a>(page: &'a str, part: &str) -> Vec<&'a str> {
    (page.split(part).skip(1))
        .map(|rest| rest.split('<').next().unwrap())
        .collect()
}

#[test]
fn a_chart_has_the_names_and_the_values_of_the_table_and_of_the_files() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let chart = |draw: &str, measure: usize, limit: Option<u32>| {
        let mut body = json!({
            "version": 2, "entity": "item",
            "show": {"summary": {
                "groups": [{"field": "home_branch.name"}],
                "measures": [{"of": {"sum": "price"}}, {"of": {"count": "id"}, "share": true}],
                "totals": true, "chart": {"draw": draw, "measure": measure}
            }}
        });
        if let Some(limit) = limit {
            body["limit"] = json!(limit);
        }
        body
    };
    let lines = [("East", "9450.00", "75.00"), ("West", "3150.00", "25.00")];
    let reports = [
        ("bars", 1, None),
        ("lines", 1, None),
        ("shares", 2, None),
        ("shares", 2, Some(1)),
    ];
    for (at, (draw, measure, limit)) in reports.into_iter().enumerate() {
        let name = format!("Chart {at}");
        assert_status(
            &keep(addr, &sender, &name, &chart(draw, measure, limit)),
            303,
        );
        let path = format!("{STUDIO}/{}/rodar", at + 1);
        let page = run(addr, &sender, &path, "");
        assert!(!page.contains("style="), "{page}");
        let (_, figure) = page
            .split_once(r#"<figure class="report-chart">"#)
            .expect(&page);
        let (figure, _) = figure.split_once("</figure>").unwrap();
        let csv = run(addr, &sender, &path, "size=50&format=csv");
        let json = run(addr, &sender, &path, "size=50&format=json");
        let shown = &lines[..limit.map_or(2, |limit| limit as usize)];
        let mut drawn: Vec<_> = (shown.iter())
            .map(|(branch, sum, share)| {
                assert!(
                    page.contains(&format!(
                        "<tr><td>{branch}</td><td>{sum}</td><td>{share}</td></tr>"
                    )),
                    "{page}"
                );
                assert!(
                    csv.contains(&format!("{branch},{sum},{share}\r\n")),
                    "{csv}"
                );
                assert!(
                    json.contains(&format!("[\"{branch}\",{sum},{share}]")),
                    "{json}"
                );
                (*branch, if measure == 1 { *sum } else { *share })
            })
            .collect();
        if limit.is_some() {
            drawn.push(("The rest", "25.00"));
        }
        let texts: Vec<_> = if draw == "lines" {
            (between(figure, "<title>").into_iter())
                .map(|title| title.split_once(": ").unwrap())
                .collect()
        } else {
            let spans = between(figure, "<span>");
            spans.chunks(2).map(|pair| (pair[0], pair[1])).collect()
        };
        assert_eq!(texts, drawn, "{draw}: {figure}");
    }
}

#[test]
fn a_chart_has_a_series_for_each_value_of_a_group_or_of_a_column() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 9);
    db.execute_batch(
        "UPDATE items SET home_branch = (SELECT id FROM branches WHERE name = 'West'),
            call_number = '030 E1' WHERE barcode IN ('C0001', 'C0002');
         UPDATE items SET home_branch = (SELECT id FROM branches WHERE name = 'East'),
            call_number = '869.3 A1' WHERE barcode NOT IN ('C0001', 'C0002');
         UPDATE items SET call_number = '030 E1' WHERE barcode = 'C0003';",
    )
    .unwrap();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let measures =
        json!([{"of": {"count": "id"}, "title": "Copies"}, {"of": {"count": "id"}, "share": true}]);
    let report = |fields: &[&str], across: Option<&str>, chart: serde_json::Value| {
        let groups: Vec<_> = fields.iter().map(|field| json!({"field": field})).collect();
        let mut summary = json!({"groups": groups, "measures": measures, "chart": chart});
        if let Some(across) = across {
            summary["across"] = json!(across);
        }
        json!({"version": 2, "entity": "item", "show": {"summary": summary}})
    };
    let by_group = &["home_branch.name", "main_class"][..];
    let bars = json!({"draw": "bars", "measure": 1, "series": "group"});
    let lines = json!({"draw": "lines", "measure": 1, "series": "group"});
    let shares = json!({"draw": "shares", "measure": 2, "series": "across"});
    let reports = [
        report(by_group, None, bars),
        report(by_group, None, lines),
        report(&["home_branch.name"], Some("main_class"), shares),
    ];
    let mut figures = Vec::new();
    for (at, body) in reports.iter().enumerate() {
        assert_status(&keep(addr, &sender, &format!("Series {at}"), body), 303);
        let page = run(addr, &sender, &format!("{STUDIO}/{}/rodar", at + 1), "");
        let (_, figure) = page.split_once("<figure").expect(&page);
        assert!(
            figure.contains("with a series for each Main class (Dewey)</strong>"),
            "{figure}"
        );
        figures.push(figure.split_once("</figure>").unwrap().0.to_owned());
    }
    let (low, high) = ("000\u{2013}099", "800\u{2013}899");
    // West has no line for the second class, so it has no bar for it and no point.
    assert_eq!(between(&figures[0], "<p>"), ["East", "West"]);
    assert_eq!(
        between(&figures[0], "<span>"),
        [low, "1", high, "6", low, "2"]
    );
    let points = [low, high, low]
        .into_iter()
        .zip(["East", "East", "West"])
        .zip([1, 6, 2]);
    let mut points: Vec<_> = points
        .map(|((class, branch), count)| format!("{branch} \u{b7} {class}: {count}"))
        .collect();
    points.sort_by_key(|point| point.contains(high));
    assert_eq!(between(&figures[1], "<title>"), points);
    // Side by side it has a column, and nothing in it: a part of zero.
    assert_eq!(between(&figures[2], "<p>"), ["East", "West"]);
    let parts = [low, "11.11", high, "66.67", low, "22.22", high, "0.00"];
    assert_eq!(between(&figures[2], "<span>"), parts);
}

#[test]
fn a_chart_of_more_lines_than_it_draws_says_so_on_every_page() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 60);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let each = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "barcode"}], "measures": [{"of": {"count": "id"}}],
            "chart": {"draw": "bars", "measure": 1}
        }}
    });
    assert_status(&keep(addr, &sender, "Each", &each), 303);
    let path = format!("{STUDIO}/1/rodar");
    let chart = |answers: &str| {
        let page = run(addr, &sender, &path, answers);
        let (_, figure) = page.split_once("<figure").expect(&page);
        figure.split_once("</figure>").unwrap().0.to_owned()
    };
    let first = chart("");
    assert!(
        first.contains("The chart draws the first 40 lines of 60"),
        "{first}"
    );
    assert_eq!(between(&first, "<span>").len(), 80);
    // Whatever the page, and however few its lines, the chart is the same.
    assert_eq!(chart("size=20&page=3"), first);
    // It follows the order of the table.
    let turned = chart("sorted=-1&size=20");
    assert_eq!(between(&turned, "<span>")[0], "C0060", "{turned}");
}

#[test]
fn a_summary_by_parts_of_a_day_names_them_and_asks_for_one() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 3);
    db.execute_batch(
        "UPDATE items SET last_seen = '2026-03-02' WHERE barcode = 'C0001';
         UPDATE items SET last_seen = '2026-03-31' WHERE barcode = 'C0002';
         UPDATE items SET last_seen = '2026-04-05' WHERE barcode = 'C0003';",
    )
    .unwrap();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let seen = json!({
        "version": 2, "entity": "item", "questions": [{"name": "days"}, {"name": "since"}],
        "show": {"summary": {
            "groups": [
                {"field": "last_seen.month"}, {"field": "last_seen.week"},
                {"field": "last_seen.weekday"}
            ],
            "measures": [{"of": {"count": "id"}}]
        }},
        "filter": {"all": [
            {"where": {"field": "last_seen.weekday", "is": {"one_of_answers": "days"}}},
            {"where": {"field": "last_seen.month", "is": {"at_least": {"question": "since"}}}}
        ]}
    });
    assert_status(&keep(addr, &sender, "Seen", &seen), 303);
    let path = format!("{STUDIO}/1/rodar");
    let form = request(addr, "GET", &path, &sender, "");
    for part in [
        "<legend>Last seen on: day of the week</legend>",
        r#"name="q.days" value="0""#,
        r#"<label for="q-since">Last seen on: month</label>"#,
        r#"<input type="date" id="q-since""#,
    ] {
        assert!(form.contains(part), "{part}: {form}");
    }
    let every = "q.days=0&q.days=1&q.days=2&q.since=2026-03-20";
    let page = run(addr, &sender, &path, every);
    for part in [
        "<tr><td>March 2026</td><td>2026-03-01</td><td>Monday</td><td>1</td></tr>",
        "<tr><td>March 2026</td><td>2026-03-29</td><td>Tuesday</td><td>1</td></tr>",
        "<tr><td>April 2026</td><td>2026-04-05</td><td>Sunday</td><td>1</td></tr>",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    let csv = run(addr, &sender, &path, &format!("{every}&size=50&format=csv"));
    assert!(csv.contains("2026-04,2026-04-05,Sunday,1\r\n"), "{csv}");
    let mondays = run(addr, &sender, &path, "q.days=1&q.since=2026-03-20");
    assert!(mondays.contains("1 line in the whole report."));
}

#[test]
fn a_cross_has_a_column_for_each_value_on_the_page_and_in_the_files() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 5);
    db.execute_batch(
        "UPDATE items SET call_number = '869.3 A1' WHERE barcode IN ('C0001', 'C0002');
         UPDATE items SET call_number = '030 E1' WHERE barcode IN ('C0003');",
    )
    .unwrap();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let cross = |across: &str, measures| {
        json!({
            "version": 2, "entity": "item",
            "show": {"summary": {
                "groups": [{"field": "home_branch.name"}],
                "across": across, "measures": measures, "totals": true
            }}
        })
    };
    let one = json!([{"of": {"count": "id"}, "title": "Copies"}]);
    let by_class = cross("main_class", one);
    assert_status(&keep(addr, &sender, "By class", &by_class), 303);
    let path = format!("{STUDIO}/1/rodar");
    let page = run(addr, &sender, &path, "");
    let heads: Vec<_> = ["No value", "000\u{2013}099", "800\u{2013}899"].to_vec();
    let mut last = page.find(">Copies</button>").expect(&page);
    for head in &heads {
        // These columns do not sort: only what is over the whole line does.
        assert!(!page.contains(&format!(">{head}</button>")), "{page}");
        let at = page.find(&format!(">{head}</th>")).expect(&page);
        assert!(at > last, "{head}");
        last = at;
    }
    assert!(
        page.contains("Total of the report</th><td>5</td><td>2</td><td>1</td><td>2</td>"),
        "{page}"
    );
    // Asked for by hand, such a column leaves the report in its own order.
    let by_hand = run(addr, &sender, &path, "sort=3");
    assert!(!by_hand.contains("aria-sort"), "{by_hand}");

    let csv = run(addr, &sender, &path, "size=50&format=csv");
    let line = format!("Copies,{}\r\n", heads.join(","));
    assert!(
        csv.contains(&line) && csv.contains("Total of the report,5,2,1,2\r\n"),
        "{csv}"
    );
    let json = run(addr, &sender, &path, "size=50&format=json");
    assert!(json.contains(r#""totals":[null,5,2,1,2]"#), "{json}");

    let two = json!([{"of": {"count": "id"}}, {"of": {"count": "id"}, "share": true}]);
    let named = cross("main_class", two);
    assert_status(&keep(addr, &sender, "Two measures", &named), 303);
    let page = run(addr, &sender, &format!("{STUDIO}/2/rodar"), "");
    assert!(
        page.contains(">No value \u{b7} Item ID: how many (%)</th>"),
        "{page}"
    );
}

#[test]
fn a_cross_with_too_many_columns_says_how_many_it_can_have() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 101);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let by_barcode = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "across": "barcode", "measures": [{"of": {"count": "id"}}]
        }}
    });
    assert_status(&keep(addr, &sender, "Too wide", &by_barcode), 303);
    let path = format!("{STUDIO}/1/rodar");
    let refused = "and here it can have 100. There are more.";
    for asked in ["", "size=50&format=csv"] {
        let page = run(addr, &sender, &path, asked);
        assert_status(&page, 422);
        assert!(page.contains(refused), "{page}");
    }
}

#[test]
fn a_ready_report_is_saved_as_a_copy_and_runs() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 5);
    db.execute_batch(
        "UPDATE items SET call_number = '869.3 A1' WHERE barcode IN ('C0001', 'C0002');
         UPDATE instances SET publisher = 'Blue House';",
    )
    .unwrap();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let templates = format!("{STUDIO}/modelos");
    let take = |report: &str| run(addr, &sender, &templates, &format!("report={report}"));

    let taken = take("collection");
    assert_status(&taken, 303);
    let own = format!("{STUDIO}/1/rodar");
    assert!(taken.contains(&format!("location: {own}")), "{taken}");
    let page = run(addr, &sender, &own, "");
    for part in [
        "<h1>Collection by class and content</h1>",
        "<tr><td>800\u{2013}899</td><td>2</td><td>2</td></tr>",
        "Total of the report</th><td>5</td><td>5</td>",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    // The same Items as the report on the fixed page.
    let fixed = request(
        addr,
        "GET",
        "/equipe/relatorios?relatorio=acervo",
        &sender,
        "",
    );
    for (class, items) in [("800\u{2013}899", 2), ("No class", 3)] {
        let line = format!("<td>{class}</td><td>Not described</td><td>{items}</td>");
        assert!(fixed.contains(&line), "{line}: {fixed}");
    }

    let again = take("collection");
    assert_status(&again, 409);
    assert!(again.contains("The report was not saved."), "{again}");
    assert_status(&take("other"), 400);
    let publishers = take("publishers");
    assert_status(&publishers, 303);
    let page = run(addr, &sender, &format!("{STUDIO}/2/rodar"), "");
    assert!(
        page.contains("<tr><td>Blue House</td><td>1</td></tr>"),
        "{page}"
    );

    let forged = request(
        addr,
        "POST",
        &templates,
        &format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n"),
        "csrf=other&report=authors",
    );
    assert_status(&forged, 403);
}
