// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving serial issues by their covers, through the running server
//! (docs/specs/serials/receiving.md, items 35 to 44; evolution roadmap item W3-20). The
//! readings in a row, with a simulated barcode reader, are in `e2e/receive-by-cover.mjs`.

use elzevir_app::catalog::{InstanceChange, NewIdentifier};
use elzevir_domain::catalog::IdentifierKind;
use elzevir_domain::serial::cover_code::CoverCode;
use jiff::ToSpan;
use jiff::civil::Date;
use serde_json::Value;

use super::*;

const PAGE: &str = "/equipe/periodicos/receber";

/// The first day of this month: the months of the covers are counted from it.
fn this_month() -> Date {
    jiff::Zoned::now().date().first_of_month()
}

/// The code of a cover: the seven digits of its ISSN and its two-digit add-on.
fn cover(seven: &str, add_on: &str) -> String {
    let body = format!("977{seven}00");
    let sum: u32 = body
        .chars()
        .zip([1, 3].into_iter().cycle())
        .map(|(digit, weight)| digit.to_digit(10).unwrap() * weight)
        .sum();
    format!("{body}{}{add_on}", (10 - sum % 10) % 10)
}

fn month(date: Date) -> String {
    format!("{:02}", date.month())
}

/// A fictional journal with the ISSN of `seven`.
fn journal(store: &ElzevirStore, title: &str, seven: &str) -> InstanceId {
    let issn = CoverCode::barcode(&cover(seven, "")).unwrap().issn;
    let record = new_record(
        vec![WorkChange::Title(title.to_owned())],
        vec![InstanceChange::Identifiers(vec![NewIdentifier {
            kind: IdentifierKind::Issn,
            value: issn.to_string(),
            qualifier: None,
        }])],
    )
    .unwrap();
    match submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
    ) {
        WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => instance,
        other => panic!("a new record answers with its Instance, got {other:?}"),
    }
}

/// A monthly subscription of `instance` for `branch`, its first issue dated `first`.
fn monthly(
    store: &ElzevirStore,
    actor: StaffId,
    instance: InstanceId,
    branch: i64,
    first: Date,
) -> SubscriptionId {
    let model = subscribe(store, actor);
    let stored = store.lines(&[model]).unwrap().remove(0);
    let mut draft = stored.subscription.draft;
    draft.instance = instance;
    draft.branch = BranchId(branch);
    draft.terms.first_issue = first;
    draft.terms.start = first;
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    match Subscriptions::change(store, actor, command).unwrap() {
        elzevir_app::subscriptions::SubscriptionOutput::Saved { id, .. } => id,
        other => panic!("expected a saved subscription, got {other:?}"),
    }
}

/// What the tests read: "Letras" waits for this month, has the month before and misses
/// the one before that; "Duas Casas" goes to two branches; "Encerrada" is closed.
fn covers(data: &Path) -> SubscriptionId {
    library(data);
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let actor = staff(&store, "prepara", Permission::CreateSubscriptions);
    let receiver = staff(&store, "guarda", Permission::ReceiveIssues);
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute("INSERT INTO branches (id, name) VALUES (2, 'Bairro')", [])
        .unwrap();
    let month = this_month();
    let letters = journal(&store, "Letras Fictícias", "2000001");
    let letters = monthly(
        &store,
        actor,
        letters,
        1,
        month.checked_sub(2.months()).unwrap(),
    );
    settle(
        &store,
        receiver,
        letters,
        "No. 7",
        IssueState::Missing(Missing::Plain),
    );
    settle(&store, receiver, letters, "No. 8", IssueState::Arrived);
    let twice = journal(&store, "Duas Casas", "2000002");
    monthly(&store, actor, twice, 1, month);
    monthly(&store, actor, twice, 2, month);
    let closed = journal(&store, "Encerrada", "2000003");
    let closed = monthly(&store, actor, closed, 1, month);
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE subscriptions SET closed = 1 WHERE id = ?1",
            [closed.0],
        )
        .unwrap();
    letters
}

/// Reads `code` as the script does, once the subscriptions' index is up to date.
fn read_code(address: SocketAddr, session: &str, token: &str, code: &str) -> String {
    let headers = format!("{session}HX-Request: true\r\n");
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let answer = post(
            address,
            &headers,
            PAGE,
            &[("csrf", token), ("codigo", code)],
        );
        if !answer.contains("No subscription has the ISSN") || Instant::now() > deadline {
            return answer;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// How the one line of `answer` ended.
fn outcome(answer: &str) -> &str {
    assert_status(answer, 200);
    assert_eq!(answer.matches("<li ").count(), 1, "{answer}");
    answer
        .split_once("data-outcome=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

/// The commands that changed issues, without the moment they were made, and the rows they
/// left.
fn written(data: &Path) -> (Vec<Value>, Vec<String>) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let commands = db
        .prepare("SELECT command FROM audit_log WHERE kind = 'serial_issues.change' ORDER BY seq")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|command| {
            let mut command: Value = serde_json::from_str(&command.unwrap()).unwrap();
            forget_moment(&mut command);
            command
        })
        .collect();
    let rows = [
        "serial_issues",
        "serial_items",
        "item_issues",
        "items",
        "subscription_history",
        "notice_serial_issues",
    ]
    .into_iter()
    .flat_map(|table| {
        let mut read = db.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns = read.column_count();
        read.query_map([], |row| {
            let values: Vec<rusqlite::types::Value> = (0..columns)
                .map(|column| row.get(column).unwrap())
                .collect();
            Ok(format!("{table}: {values:?}"))
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
    })
    .collect();
    (commands, rows)
}

fn forget_moment(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.remove("at");
            fields.values_mut().for_each(forget_moment);
        }
        Value::Array(values) => values.iter_mut().for_each(forget_moment),
        _ => {}
    }
}

/// Saves the receiving form of `id` as it opens, with `state` for its first issue and what
/// the form's script does when staff choose "arrived": today in the planned date.
fn save_form(address: SocketAddr, session: &str, id: SubscriptionId, state: &str) {
    let path = format!("/equipe/periodicos/assinaturas/{}/receber", id.0);
    let form = get(address, session, &path);
    let key = field(&form, "issue");
    let mut sent = vec![
        ("csrf".to_owned(), csrf(&form)),
        ("issue".to_owned(), key.clone()),
        ("skipped".to_owned(), field(&form, "skipped")),
        (
            format!("planned-{key}"),
            if state == "arrived" {
                jiff::Zoned::now().date().to_string()
            } else {
                field(&form, &format!("planned-{key}"))
            },
        ),
        (format!("state-{key}"), state.to_owned()),
    ];
    for name in [
        "version",
        "number",
        "published",
        "published_on",
        "item_call_number",
        "item_enumeration",
        "item_barcode",
        "item_copy_number",
        "item_copies",
    ] {
        let name = format!("{name}-{key}");
        sent.push((name.clone(), field(&form, &name)));
    }
    for name in [
        "item_branch",
        "item_location",
        "item_collection",
        "item_policy",
    ] {
        let name = format!("{name}-{key}");
        sent.push((name.clone(), chosen_option(&form, &name)));
    }
    let sent: Vec<(&str, &str)> = sent
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    assert_status(&post(address, session, &path, &sent), 303);
}

/// Item 40: the cover writes what the subscription's own form writes.
#[test]
fn a_cover_receives_as_the_receiving_form_does() {
    let by_cover = tempfile::tempdir().unwrap();
    let id = covers(by_cover.path());
    adds_items(by_cover.path(), id, &[]);
    asking(by_cover.path(), id);
    let by_form = tempfile::tempdir().unwrap();
    std::fs::copy(
        by_cover.path().join("elzevir.db"),
        by_form.path().join("elzevir.db"),
    )
    .unwrap();
    {
        let (_server, address) = start(by_form.path());
        let receiver = sign_in(address, "recebe");
        save_form(address, &receiver, id, "arrived");
    }
    let answer = {
        let (_server, address) = start(by_cover.path());
        let receiver = sign_in(address, "recebe");
        let token = csrf(&get(address, &receiver, PAGE));
        read_code(
            address,
            &receiver,
            &token,
            &cover("2000001", &month(this_month())),
        )
    };
    assert_eq!(outcome(&answer), "done");
    let (cover_commands, cover_rows) = written(by_cover.path());
    let (form_commands, form_rows) = written(by_form.path());
    assert_eq!(cover_commands, form_commands);
    assert_eq!(cover_rows, form_rows);
    assert_eq!(alerts(by_cover.path()), alerts(by_form.path()));
    // The line says what came of it, and counts the patron without naming them.
    for said in [
        "Letras Fictícias",
        "received.",
        "Next expected:",
        "1 Item made",
        "1 patron asked to be told of new issues.",
    ] {
        assert!(answer.contains(said), "{said}: {answer}");
    }
    assert!(!answer.contains("Fictícia, Bia"), "{answer}");
}

/// Items 36 to 39: which issue a cover is for, and what is refused.
#[test]
fn each_cover_finds_its_issue_or_says_why_not() {
    let data = tempfile::tempdir().unwrap();
    let letters = covers(data.path());
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let page = get(address, &receiver, PAGE);
    assert!(
        page.contains("name=\"codigo\" maxlength=\"64\" autocomplete=\"off\" autofocus data-scan"),
        "{page}"
    );
    let token = csrf(&page);
    let read = |code: &str| read_code(address, &receiver, &token, code);
    let now = this_month();
    let ago = |months: i64| month(now.checked_sub(months.months()).unwrap());

    // Out of order: the missing issue of two months ago, then the same cover again.
    let old = cover("2000001", &ago(2));
    let answer = read(&old);
    assert_eq!(outcome(&answer), "done", "{answer}");
    assert!(answer.contains("No. 7 received."), "{answer}");
    let answer = read(&old);
    assert_eq!(outcome(&answer), "again");
    assert!(answer.contains("No. 7 was already received."), "{answer}");
    // The awaited one, with the add-on apart, as some readers send it.
    let code = cover("2000001", "");
    assert_eq!(
        outcome(&read(&format!("{code} {}", ago(0)))),
        "done",
        "the expected issue"
    );

    // Without the add-on a person chooses; the expected issue is ready for Enter.
    let answer = read(&code);
    assert_eq!(outcome(&answer), "asking");
    assert!(answer.contains(" checked>"), "{answer}");
    // An add-on of no awaited issue leaves nothing chosen.
    let answer = read(&cover("2000001", &ago(6)));
    assert_eq!(outcome(&answer), "asking");
    assert!(!answer.contains(" checked>"), "{answer}");
    assert!(answer.contains("matches none"), "{answer}");

    for (code, reason) in [
        (cover("2000003", &ago(0)), "the subscription is closed"),
        ("9788535902778".to_owned(), "starts with 977"),
        (cover("2000001", "123"), "starts with 977"),
    ] {
        let answer = read(&code);
        assert_eq!(outcome(&answer), "refused", "{code}");
        assert!(answer.contains(reason), "{answer}");
    }
    // Without the script the same form answers with the page.
    let unknown = cover("2000009", "");
    let unknown = post(
        address,
        &receiver,
        PAGE,
        &[("csrf", token.as_str()), ("codigo", unknown.as_str())],
    );
    assert_eq!(outcome(&unknown), "refused");
    assert!(unknown.contains("<h1>"), "{unknown}");
    assert!(
        unknown.contains("No subscription has the ISSN 2000-009"),
        "{unknown}"
    );
    // The form is still where everything can be done.
    let form = format!("/equipe/periodicos/assinaturas/{}/receber", letters.0);
    assert!(read(&code).contains(&form));
}

/// Item 38: the choice between two subscriptions, and what became of the issue meanwhile.
#[test]
fn a_title_with_two_subscriptions_asks_and_receives_what_was_chosen() {
    let data = tempfile::tempdir().unwrap();
    covers(data.path());
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebe");
    let token = csrf(&get(address, &receiver, PAGE));
    let code = cover("2000002", &month(this_month()));
    let answer = read_code(address, &receiver, &token, &code);
    assert_eq!(outcome(&answer), "asking");
    // Each subscription's issue, the one after it, or a supplement.
    assert_eq!(answer.matches("type=\"radio\"").count(), 6, "{answer}");
    // The session is at Bairro, the first by name, so its subscription comes first and
    // chosen, though the other is older.
    assert!(
        answer.find("Bairro").unwrap() < answer.find("Central").unwrap(),
        "{answer}"
    );
    let chosen = field(&answer, "escolha");
    let choose = |choice: &str| answer_choice(address, &receiver, &token, &code, choice);
    let stale = chosen.rsplit_once('.').unwrap().0;
    let answer = choose(&format!("{stale}.99"));
    assert_eq!(outcome(&answer), "refused");
    assert!(answer.contains("changed meanwhile"), "{answer}");
    assert_eq!(outcome(&choose(&chosen)), "done");
    assert_eq!(outcome(&choose(&chosen)), "again", "a repeated Enter");
    // The second copy still goes to the other branch, after a question.
    let answer = read_code(address, &receiver, &token, &code);
    assert_eq!(outcome(&answer), "asking");
    let ready = answer.split_once(" checked>").unwrap().1;
    let ready = ready.split_once("</label>").unwrap().0;
    assert!(ready.contains("Central"), "{answer}");
}

/// Answers the choice left open for `code` with `choice`, as the script does.
fn answer_choice(
    address: SocketAddr,
    session: &str,
    token: &str,
    code: &str,
    choice: &str,
) -> String {
    answer_supplement(address, session, token, code, (choice, ""))
}

/// Answers the choice left open for `code` with `choice` and a supplement's `number`.
fn answer_supplement(
    address: SocketAddr,
    session: &str,
    token: &str,
    code: &str,
    (choice, number): (&str, &str),
) -> String {
    post(
        address,
        &format!("{session}HX-Request: true\r\n"),
        PAGE,
        &[
            ("csrf", token),
            ("codigo", ""),
            ("capa", code),
            ("escolha", choice),
            ("suplemento", number),
        ],
    )
}

/// The value of the only choice of `answer` that ends as `end` says.
fn choice_ending(answer: &str, end: &str) -> String {
    let values: Vec<&str> = answer
        .split("name=\"escolha\" value=\"")
        .skip(1)
        .filter_map(|rest| rest.split_once('"').map(|(value, _)| value))
        .filter(|value| value.ends_with(end))
        .collect();
    let [only] = values.as_slice() else {
        panic!("expected one choice, got {values:?}: {answer}")
    };
    (*only).to_owned()
}

/// Item 43: the expected issue did not come, and the cover is for the one after it; what is
/// written is what the form writes in two saves.
#[test]
fn a_cover_of_the_issue_after_one_that_did_not_come() {
    let by_cover = tempfile::tempdir().unwrap();
    let id = covers(by_cover.path());
    adds_items(by_cover.path(), id, &[]);
    let by_form = tempfile::tempdir().unwrap();
    std::fs::copy(
        by_cover.path().join("elzevir.db"),
        by_form.path().join("elzevir.db"),
    )
    .unwrap();
    {
        let (_server, address) = start(by_form.path());
        let receiver = sign_in(address, "recebe");
        save_form(address, &receiver, id, "missing_never_received");
        save_form(address, &receiver, id, "arrived");
    }
    let (_server, address) = start(by_cover.path());
    let receiver = sign_in(address, "recebe");
    let token = csrf(&get(address, &receiver, PAGE));
    let ahead = |months: i64| month(this_month().checked_add(months.months()).unwrap());
    let code = cover("2000001", &ahead(1));
    let answer = read_code(address, &receiver, &token, &code);
    assert_eq!(outcome(&answer), "asking");
    assert!(!answer.contains(" checked>"), "{answer}");
    let absent = choice_ending(&answer, ".faltou");
    let answer = answer_choice(address, &receiver, &token, &code, &absent);
    assert_eq!(outcome(&answer), "done", "{answer}");
    assert!(answer.contains("No. 10 received."), "{answer}");
    assert!(
        answer.contains("No. 9 marked as missing, never received."),
        "{answer}"
    );
    assert_eq!(written(by_cover.path()), written(by_form.path()));
    // A repeated Enter marks nothing else.
    let answer = answer_choice(address, &receiver, &token, &code, &absent);
    assert_eq!(outcome(&answer), "refused");
    assert_eq!(written(by_cover.path()), written(by_form.path()));

    // Two issues that did not come are two answers: the add-on says so.
    let code = cover("2000001", &ahead(4));
    let answer = read_code(address, &receiver, &token, &code);
    let absent = choice_ending(&answer, ".faltou");
    let answer = answer_choice(address, &receiver, &token, &code, &absent);
    assert_eq!(outcome(&answer), "asking");
    assert!(
        answer.contains("No. 11 marked as missing, never received."),
        "{answer}"
    );
    assert!(!answer.contains(" checked>"), "{answer}");
    let absent = choice_ending(&answer, ".faltou");
    let answer = answer_choice(address, &receiver, &token, &code, &absent);
    assert_eq!(outcome(&answer), "done");
    assert!(answer.contains("No. 13 received."), "{answer}");
}

/// Item 44: a supplement is what the receiving form's line for an unexpected issue makes,
/// and the expected issue still arrives by its own cover.
#[test]
fn a_supplement_is_added_as_the_receiving_form_adds_it() {
    const NAME: &str = "Suplemento de Natal";
    let by_cover = tempfile::tempdir().unwrap();
    let id = covers(by_cover.path());
    adds_items(by_cover.path(), id, &[]);
    let by_form = tempfile::tempdir().unwrap();
    std::fs::copy(
        by_cover.path().join("elzevir.db"),
        by_form.path().join("elzevir.db"),
    )
    .unwrap();
    {
        let (_server, address) = start(by_form.path());
        let receiver = sign_in(address, "recebe");
        let path = format!("/equipe/periodicos/assinaturas/{}/receber", id.0);
        let form = get(address, &receiver, &path);
        let mut sent = vec![
            ("csrf".to_owned(), csrf(&form)),
            ("skipped".to_owned(), "0".to_owned()),
            ("number-new".to_owned(), NAME.to_owned()),
            // The form's script copies the number here.
            ("item_enumeration-new".to_owned(), NAME.to_owned()),
        ];
        for name in [
            "planned-new",
            "published-new",
            "published_on-new",
            "item_call_number-new",
            "item_barcode-new",
            "item_copy_number-new",
            "item_copies-new",
        ] {
            sent.push((name.to_owned(), field(&form, name)));
        }
        for name in [
            "state-new",
            "item_branch-new",
            "item_location-new",
            "item_collection-new",
            "item_policy-new",
        ] {
            sent.push((name.to_owned(), chosen_option(&form, name)));
        }
        let sent: Vec<(&str, &str)> = sent
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        assert_status(&post(address, &receiver, &path, &sent), 303);
    }
    let (_server, address) = start(by_cover.path());
    let receiver = sign_in(address, "recebe");
    let token = csrf(&get(address, &receiver, PAGE));
    // It repeats the code of last month's issue, which is here already.
    let last = month(this_month().checked_sub(1.months()).unwrap());
    let code = cover("2000001", &last);
    let answer = read_code(address, &receiver, &token, &code);
    assert_eq!(outcome(&answer), "again");
    let supplement = choice_ending(&answer, ".suplemento");
    let named = |choice: &str, number: &str| {
        answer_supplement(address, &receiver, &token, &code, (choice, number))
    };
    let answer = named(&supplement, " ");
    assert_eq!(outcome(&answer), "refused", "without a name");
    let other = supplement.replace(".suplemento", ".1.1");
    assert_eq!(outcome(&named(&other, NAME)), "refused", "two answers");
    assert_eq!(outcome(&named(&supplement, &"9".repeat(256))), "refused");
    assert_eq!(outcome(&named(&supplement, &code)), "again", "a reading");
    let answer = named(&supplement, NAME);
    assert_eq!(outcome(&answer), "done", "{answer}");
    assert!(answer.contains("Suplemento de Natal received."), "{answer}");
    assert!(answer.contains("1 Item made"), "{answer}");
    assert_eq!(written(by_cover.path()), written(by_form.path()));

    let code = cover("2000001", &month(this_month()));
    let answer = read_code(address, &receiver, &token, &code);
    assert_eq!(outcome(&answer), "done");
    assert!(answer.contains("No. 9 received."), "{answer}");
}

/// Item 35: who may receive, and only with the session's token.
#[test]
fn only_staff_who_receive_issues_read_covers() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    for login in ["editor", "balcao"] {
        let session = sign_in(address, login);
        assert_status(&get(address, &session, PAGE), 403);
    }
    let receiver = sign_in(address, "recebe");
    let forged = post(
        address,
        &receiver,
        PAGE,
        &[("csrf", "none"), ("codigo", "9772000001003")],
    );
    assert_status(&forged, 403);
    let hub = get(address, &receiver, "/equipe/modulo/periodicos");
    assert!(hub.contains(PAGE), "{hub}");
}
