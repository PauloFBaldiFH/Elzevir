// SPDX-License-Identifier: GPL-3.0-or-later
//! What a report written in SQL asks when it runs (docs/specs/operations/reports.md,
//! "Questions in SQL").

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, request, sign_in, start};
use super::statements::{allow, send};
use super::{STUDIO, import_file, run, shelve};

const ASKING: &str = "SELECT barcode FROM item WHERE home_branch = :branch AND last_seen >= :since \
    AND barcode IN codes AND policy = :policy ORDER BY barcode";

/// The questions of [`ASKING`] as the form of the page sends them, and a blank row.
const QUESTIONS: [(&str, &str); 20] = [
    ("ask.name", "branch"),
    ("ask.title", "Which branch?"),
    ("ask.answer", "branch.id"),
    ("ask.many", ""),
    ("ask.name", "since"),
    ("ask.title", ""),
    ("ask.answer", "day"),
    ("ask.many", ""),
    ("ask.name", "codes"),
    ("ask.title", "Barcodes"),
    ("ask.answer", "text"),
    ("ask.many", "true"),
    ("ask.name", "policy"),
    ("ask.title", "Rule"),
    ("ask.answer", "item.policy"),
    ("ask.many", ""),
    ("ask.name", ""),
    ("ask.title", ""),
    ("ask.answer", "text"),
    ("ask.many", ""),
];

#[test]
fn a_query_asks_a_text_a_date_a_choice_and_a_pasted_list() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 12);
    allow(&db, &["report_sql"], &["sender", "recipient"]);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let blank = format!("{STUDIO}/sql");
    let written = [&[("sql", ASKING), ("name", "Asking")], QUESTIONS.as_slice()].concat();

    // It asks first, with a field for each kind of answer.
    let asks = send(addr, &sender, &blank, &written);
    assert_status(&asks, 200);
    assert!(asks.contains("Which branch?") && !asks.contains(r#"id="report-lines""#));
    assert!(
        asks.contains(r#"<select id="q-branch" name="q.branch" required autofocus>"#),
        "{asks}"
    );
    assert!(asks.contains(r#"<option value="71">East</option>"#));
    assert!(asks.contains(r#"<input type="date" id="q-since""#));
    assert!(asks.contains(r#"<textarea id="q-codes""#));
    assert!(asks.contains(r#"<option value="71">Shelf</option>"#));

    // Every wrong answer is told apart, and the text and the questions stay.
    let wrong = [
        ("asked", "true"),
        ("q.branch", "99"),
        ("q.since", "2026-02-30"),
        ("q.codes", " "),
        ("q.policy", "71"),
    ];
    let wrong = send(
        addr,
        &sender,
        &blank,
        &[&written, wrong.as_slice()].concat(),
    );
    assert_status(&wrong, 422);
    assert_eq!(
        wrong.matches(r#"aria-invalid="true""#).count(),
        3,
        "{wrong}"
    );
    assert!(wrong.contains(r#"name="ask.name" value="codes""#));

    let given = [
        ("asked", "true"),
        ("q.branch", "71"),
        ("q.since", "2026-01-05"),
        ("q.codes", "C0001\r\nC0003\r\nC0004\r\nC0005' OR '1'='1\r\n"),
        ("q.policy", "71"),
    ];
    let ran = send(
        addr,
        &sender,
        &blank,
        &[&written, given.as_slice()].concat(),
    );
    assert_status(&ran, 200);
    assert!(ran.contains("2 lines in the whole report."), "{ran}");
    assert!(ran.contains("<td>C0001</td>") && ran.contains("<td>C0003</td>"));
    // The next page asks nothing again.
    assert!(ran.contains(r#"<input type="hidden" name="ask.name" value="codes">"#));
    assert!(ran.contains(r#"<input type="hidden" name="q.branch" value="71">"#));

    let save = [written.as_slice(), &[("format", "save")]].concat();
    assert_status(&send(addr, &sender, &blank, &save), 303);
    let there = format!("{STUDIO}/1/rodar");
    let opened = request(addr, "GET", &there, &sender, "");
    assert!(opened.contains("Which branch?") && opened.contains(r#"<label for="q-since">since"#));
    let answers = "q.branch=71&q.since=2026-01-05&q.codes=C0001%0D%0AC0003&q.policy=71";
    let ran = run(addr, &sender, &there, answers);
    assert_status(&ran, 200);
    assert!(ran.contains("2 lines in the whole report."), "{ran}");
    let file = run(addr, &sender, &there, &format!("{answers}&format=csv"));
    assert!(file.contains("C0003") && !file.contains("C0005"), "{file}");
    assert_status(&run(addr, &sender, &there, "q.branch=71"), 422);

    // What was answered is nowhere in the History, and what is asked is.
    let logged: String = db
        .query_row(
            "SELECT group_concat(command) FROM audit_log WHERE kind = 'reports.run'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!logged.contains("C0001"), "{logged}");
    let history = request(addr, "GET", &format!("{STUDIO}/1/historico"), &sender, "");
    assert!(
        history.contains("<code>:branch</code></dt><dd>Which branch? · Branch</dd>"),
        "{history}"
    );
    assert!(history.contains("<code>codes</code></dt><dd>Barcodes · Text · Several</dd>"));
    assert!(history.contains("SELECT barcode FROM item") && !history.contains("&#34;statement"));

    // The definition file takes the questions to another library.
    let file = request(addr, "GET", &format!("{STUDIO}/1/definicao"), &sender, "");
    let file = file.split("\r\n\r\n").nth(1).unwrap();
    assert!(file.contains(r#""questions":[{"name":"branch""#), "{file}");
    let recipient = sign_in(addr, "recipient");
    let came = import_file(addr, &recipient, file);
    assert_status(&came, 200);
    assert!(
        came.contains(r#"name="ask.title" value="Which branch?""#),
        "{came}"
    );
}

#[test]
fn a_question_written_wrong_says_what_to_change() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 3);
    allow(&db, &["report_sql"], &["sender"]);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let blank = format!("{STUDIO}/sql");
    let within = "SELECT id FROM item WHERE barcode IN codes";
    let one = "SELECT id FROM item WHERE barcode = :codes";
    for (statement, name, many, why) in [
        (one, "Codes", "", "“Codes” cannot be the name of a question"),
        (one, "today", "", "“today” is taken"),
        (within, "item", "true", "“item” is taken"),
        (one, "", "", "A question has no name in the query"),
        (
            "SELECT id FROM item",
            "codes",
            "",
            "does not use the question “codes”",
        ),
        (within, "codes", "", "“codes” takes one answer"),
        (one, "codes", "true", "“codes” takes several answers"),
    ] {
        let form = [
            ("sql", statement),
            ("ask.name", name),
            ("ask.title", "Which?"),
            ("ask.answer", "text"),
            ("ask.many", many),
            ("asked", "true"),
            (if name.is_empty() { "q.none" } else { "q.codes" }, "C0001"),
            ("q.today", "x"),
            ("q.item", "x"),
        ];
        let page = send(addr, &sender, &blank, &form);
        assert_status(&page, 422);
        assert!(page.contains(why), "{statement}: {page}");
        assert!(page.contains(r#"name="ask.title" value="Which?""#));
    }

    // One that nothing asks yet is added, ready to say what it takes.
    let added = send(addr, &sender, &blank, &[("sql", one)]);
    assert_status(&added, 422);
    assert!(added.contains("The query asks for “codes”"), "{added}");
    assert!(added.contains(r#"name="ask.name" value="codes""#));
    // A source of before takes no question.
    let sample = [
        (
            "sql",
            "SELECT item_id FROM inventory_v1 WHERE item_id = :codes",
        ),
        ("ask.name", "codes"),
        ("ask.title", ""),
        ("ask.answer", "number"),
        ("ask.many", ""),
        ("asked", "true"),
        ("q.codes", "1"),
    ];
    assert_status(&send(addr, &sender, &blank, &sample), 422);
}
