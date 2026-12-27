// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's routing list page through the running server
//! (docs/specs/serials/routing-lists.md, items 6 to 10), with fictional patrons.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::num::NonZeroU16;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, InstanceChange, NewIdentifier, WorkChange,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::subscriptions::{SubscriptionCommand, SubscriptionDraft, Subscriptions};
use elzevir_domain::catalog::{BranchId, IdentifierKind, InstanceId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

fn start(data: &Path) -> (Server, SocketAddr) {
    let path = data.join("output.log");
    let output = std::fs::File::create(&path).unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["serve", "--data-dir"])
            .arg(data)
            .args(["--listen", "127.0.0.1:0"])
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let output = std::fs::read_to_string(&path).unwrap();
        if let Some(address) = output
            .lines()
            .find_map(|line| line.strip_prefix("elzevir: listening on http://"))
        {
            return (server, address.parse().unwrap());
        }
        assert!(server.0.try_wait().unwrap().is_none(), "{output}");
        assert!(Instant::now() < deadline, "{output}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len(),
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

fn csrf(page: &str) -> String {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

fn cookie(response: &str, name: &str) -> String {
    let line = response
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with(&format!("set-cookie: {name}="))
        })
        .unwrap();
    line.split_once(": ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0
        .to_owned()
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let login_cookie = cookie(&page, "elzevir_login_csrf");
    let headers =
        format!("Cookie: {login_cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n");
    let signed = request(
        address,
        "POST",
        "/equipe/login",
        &headers,
        &format!(
            "login={login}&password=synthetic-password&csrf={}",
            csrf(&page)
        ),
    );
    assert_status(&signed, 303);
    format!("Cookie: {}\r\n", cookie(&signed, "elzevir_session"))
}

fn encoded(fields: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for (name, value) in fields {
        if !body.is_empty() {
            body.push('&');
        }
        body.push_str(name);
        body.push('=');
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() {
                body.push(char::from(byte));
            } else {
                write!(body, "%{byte:02X}").unwrap();
            }
        }
    }
    body
}

fn post(address: SocketAddr, session: &str, path: &str, fields: &[(&str, &str)]) -> String {
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, &encoded(fields))
}

/// The address a redirect answers.
fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| {
            line.split_once(": ")
                .filter(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value)
        })
        .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn journal(store: &ElzevirStore, title: &str, issn: &str) -> InstanceId {
    let record = new_record(
        vec![WorkChange::Title(title.to_owned())],
        vec![InstanceChange::Identifiers(vec![NewIdentifier {
            kind: IdentifierKind::Issn,
            value: issn.to_owned(),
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

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    request(address, "GET", path, session, "")
}

/// The value of `name` in the first form of `page` that has it.
fn hidden(page: &str, name: &str) -> String {
    page.split_once(&format!("name=\"{name}\" value=\""))
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

/// A monthly subscription of `instance` from 2026-01-01 for 12 issues, so it ends on
/// 2027-01-15 (its first issue arrives on 2026-01-15).
fn subscribe(store: &ElzevirStore, actor: StaffId, instance: InstanceId) {
    let draft = SubscriptionDraft {
        instance,
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: FrequencyId(7),
        pattern: PatternId(1),
        language: None,
        terms: Terms {
            first_issue: date(2026, 1, 15),
            start: date(2026, 1, 1),
            length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
            typed_end: None,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    Subscriptions::change(store, actor, command).unwrap();
}

/// A staff member who creates subscriptions, one who keeps routing lists and one who
/// only edits subscriptions; one
/// subscription; three fictional patrons.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut actor = None;
    for (login, permission) in [
        ("assinaturas", Permission::CreateSubscriptions),
        ("circulacao", Permission::RoutingLists),
        ("editor", Permission::EditSubscriptions),
    ] {
        let granted = BTreeSet::from([Permission::StaffInterface, permission]);
        let created = submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: granted,
            }),
        );
        let WriteOutput::StaffCreated(id) = created else {
            panic!("expected a staff account, got {created:?}")
        };
        actor.get_or_insert(id);
    }
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central') ON CONFLICT (id) DO NOTHING;",
        )
        .unwrap();
    let review = journal(&store, "Revista Fictícia de Letras", "0034-7280");
    subscribe(&store, actor.unwrap(), review);
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (2, 'Norte');
             INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
             INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                                  enrolled, expires)
                 VALUES (5, 'FIC-5', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-31'),
                        (6, 'FIC-6', 'Inventada', 'Rui', 2, 1, '2026-01-01', '2027-02-28'),
                        (7, 'FIC-7', 'Imaginária', 'Eva', 1, 1, '2026-01-01', '2027-03-31');",
        )
        .unwrap();
}

const SUBSCRIPTION: &str = "/equipe/periodicos/assinaturas/1";
const ROUTING: &str = "/equipe/periodicos/assinaturas/1/circulacao";

/// The patrons' names in the order the page lists them.
fn order(page: &str) -> Vec<&'static str> {
    let mut found: Vec<(usize, &'static str)> = ["Lia Fictícia", "Rui Inventada", "Eva Imaginária"]
        .into_iter()
        .filter_map(|name| {
            page.find(&format!("<th scope=\"row\">{name}</th>"))
                .map(|at| (at, name))
        })
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, name)| name).collect()
}

#[test]
fn staff_add_patrons_by_card_number_on_the_list_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "circulacao");
    let subscription = get(address, &session, SUBSCRIPTION);
    assert_status(&subscription, 200);
    assert!(
        subscription.contains(&format!("href=\"{ROUTING}\">Create routing list</a>")),
        "{subscription}"
    );
    let page = get(address, &session, ROUTING);
    assert_status(&page, 200);
    assert!(
        page.contains("Routing list for Revista Fictícia de Letras"),
        "{page}"
    );
    assert!(page.contains("No one is on this list yet."), "{page}");
    let token = csrf(&page);

    // Card numbers join in the order typed; a repeat is read once and an unknown number
    // stays in the box.
    let added = post(
        address,
        &session,
        ROUTING,
        &[
            ("csrf", &token),
            ("row_version", "0"),
            ("cartoes", "FIC-5 FIC-6\nNONE-1 FIC-7 FIC-5"),
            ("acao", "adicionar"),
        ],
    );
    assert_status(&added, 422);
    assert!(
        added.contains("3 patrons were added at the end of the list."),
        "{added}"
    );
    assert!(added.contains("1 card number found no patron"), "{added}");
    assert!(added.contains(">NONE-1</textarea>"), "{added}");
    assert_eq!(
        order(&added),
        ["Lia Fictícia", "Rui Inventada", "Eva Imaginária"]
    );
    assert!(
        added.contains("<td data-label=\"Card number\">FIC-6</td>"),
        "{added}"
    );
    assert!(added.contains(">Norte</td>"), "{added}");
    let version = hidden(&added, "row_version");
    assert_eq!(version, "1");

    // Adding one already there says so, and the address carries counts only.
    let again = post(
        address,
        &session,
        ROUTING,
        &[
            ("csrf", &token),
            ("row_version", "1"),
            ("cartoes", "FIC-6"),
            ("acao", "adicionar"),
        ],
    );
    assert_status(&again, 303);
    assert_eq!(
        location(&again),
        format!("{ROUTING}?feito=adicionados&n=0&ja=1")
    );
    let page = get(address, &session, location(&again));
    assert!(page.contains("1 was on the list already."), "{page}");
    let subscription = get(address, &session, SUBSCRIPTION);
    assert!(
        subscription.contains("Routing list (3)</a>"),
        "{subscription}"
    );

    // A note too long is refused and kept as typed.
    let long = "x".repeat(2_001);
    let refused = post(
        address,
        &session,
        ROUTING,
        &[
            ("csrf", &token),
            ("row_version", "2"),
            ("nota", &long),
            ("acao", "salvar"),
        ],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("The note may have at most 2,000 characters."),
        "{refused}"
    );
    assert!(
        refused.contains(&format!(">{long}</textarea>")),
        "{refused}"
    );

    // A form without its token is refused.
    let forged = post(
        address,
        &session,
        ROUTING,
        &[("row_version", "0"), ("acao", "apagar-sim")],
    );
    assert_status(&forged, 403);
}

/// Adds Lia, Rui and Eva to the empty list and returns the form token.
fn three_on_the_list(address: SocketAddr, session: &str) -> String {
    let token = csrf(&get(address, session, ROUTING));
    let fields = [
        ("csrf", token.as_str()),
        ("row_version", "0"),
        ("cartoes", "FIC-5 FIC-6 FIC-7"),
        ("acao", "adicionar"),
    ];
    assert_status(&post(address, session, ROUTING, &fields), 303);
    token
}

#[test]
fn staff_move_remove_and_delete_with_the_version_read() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "circulacao");
    let token = three_on_the_list(address, &session);

    // "Save" moves Lia to the end and keeps the note.
    let saved = post(
        address,
        &session,
        ROUTING,
        &[
            ("csrf", &token),
            ("row_version", "1"),
            ("posicao-5", "3"),
            ("posicao-6", "2"),
            ("posicao-7", "3"),
            ("nota", " Two days each. "),
            ("acao", "salvar"),
        ],
    );
    assert_status(&saved, 303);
    assert_eq!(location(&saved), format!("{ROUTING}?feito=salva"));
    let page = get(address, &session, location(&saved));
    assert!(page.contains("The list was saved."), "{page}");
    assert_eq!(
        order(&page),
        ["Rui Inventada", "Eva Imaginária", "Lia Fictícia"]
    );
    assert!(page.contains(">Two days each.</textarea>"), "{page}");

    // A change on the list as read before the last one is refused.
    let stale = post(
        address,
        &session,
        ROUTING,
        &[("csrf", &token), ("row_version", "1"), ("remover", "6")],
    );
    assert_status(&stale, 422);
    assert!(
        stale.contains("The routing list changed since you opened it."),
        "{stale}"
    );
    assert_eq!(order(&stale).len(), 3);
    let removed = post(
        address,
        &session,
        ROUTING,
        &[("csrf", &token), ("row_version", "2"), ("remover", "6")],
    );
    assert_status(&removed, 303);
    let page = get(address, &session, location(&removed));
    assert!(
        page.contains("The patron was removed from the list."),
        "{page}"
    );
    assert_eq!(order(&page), ["Eva Imaginária", "Lia Fictícia"]);

    // "Delete the list" asks first.
    let asked = post(
        address,
        &session,
        ROUTING,
        &[("csrf", &token), ("row_version", "3"), ("acao", "apagar")],
    );
    assert_status(&asked, 200);
    assert!(
        asked.contains("Delete every patron and the note of this list?"),
        "{asked}"
    );
    let deleted = post(
        address,
        &session,
        ROUTING,
        &[
            ("csrf", &token),
            ("row_version", "3"),
            ("acao", "apagar-sim"),
        ],
    );
    assert_status(&deleted, 303);
    let page = get(address, &session, location(&deleted));
    assert!(page.contains("The list was deleted."), "{page}");
    assert!(page.contains("No one is on this list yet."), "{page}");
    assert!(!page.contains("Two days each."), "{page}");
}

#[test]
fn the_page_needs_the_permission_and_the_setting() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    {
        let (_server, address) = start(data.path());
        let editor = sign_in(address, "editor");
        assert_status(&get(address, &editor, ROUTING), 403);
        let subscription = get(address, &editor, SUBSCRIPTION);
        assert!(!subscription.contains(ROUTING), "{subscription}");
        let keeper = sign_in(address, "circulacao");
        assert_status(
            &get(
                address,
                &keeper,
                "/equipe/periodicos/assinaturas/9/circulacao",
            ),
            404,
        );
    }
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[serials]\nrouting_lists = false\n",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let keeper = sign_in(address, "circulacao");
    assert_status(&get(address, &keeper, ROUTING), 404);
    let subscription = get(address, &keeper, SUBSCRIPTION);
    assert_status(&subscription, 200);
    assert!(!subscription.contains(ROUTING), "{subscription}");
}

/// The library's choice wins over the server's file and counts from the next page on, with
/// no restart (policy-choices.md, item 130).
#[test]
fn the_choice_of_routing_lists_counts_without_a_restart() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[serials]\nrouting_lists = false\n",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let keeper = sign_in(address, "circulacao");
    assert_status(&get(address, &keeper, ROUTING), 404);
    let choose = |used: bool| {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .execute(
                "UPDATE technical_settings SET routing_lists = ?1, row_version = row_version + 1",
                [used],
            )
            .unwrap()
    };
    assert_eq!(choose(true), 1);
    assert_status(&get(address, &keeper, ROUTING), 200);
    choose(false);
    assert_status(&get(address, &keeper, ROUTING), 404);
}

#[test]
fn staff_print_a_routing_slip_for_an_arrived_or_missing_issue() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO serial_issues (id, subscription_id, status, planned, published,
                                        value_x, value_y, value_z, number)
                 VALUES (10, 1, 'arrived', '2026-02-15', '2026-02-15', 2, 0, 0, 'n. 2'),
                        (11, 1, 'missing_lost', '2026-03-15', '2026-03-15', 3, 0, 0, 'n. 3'),
                        (12, 1, 'late', '2026-04-15', '2026-04-15', 4, 0, 0, 'n. 4');
             INSERT INTO contents (kind, title, body, audience, place, branch_id, updated_at)
                 VALUES ('block', 'Prazo', 'Pass it on within two days.', 'staff',
                         'staff_routing_slip', NULL, 0),
                        ('block', 'Central', 'Return it to the Central desk.', 'staff',
                         'staff_routing_slip', 1, 0),
                        ('block', 'Norte', 'Return it to the Norte desk.', 'staff',
                         'staff_routing_slip', 2, 0);",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let session = sign_in(address, "circulacao");
    let token = three_on_the_list(address, &session);
    let note = [
        ("csrf", token.as_str()),
        ("row_version", "1"),
        ("nota", "Sign and pass on."),
        ("acao", "salvar"),
    ];
    assert_status(&post(address, &session, ROUTING, &note), 303);

    // The page offers the arrived and missing issues, newest published first.
    let page = get(address, &session, ROUTING);
    let missing = page
        .find("<option value=\"11\">n. 3 (2026-03-15)</option>")
        .unwrap();
    let arrived = page
        .find("<option value=\"10\">n. 2 (2026-02-15)</option>")
        .unwrap();
    assert!(missing < arrived, "{page}");
    assert!(!page.contains("n. 4"), "{page}");

    let slip = get(address, &session, &format!("{ROUTING}/guia?fasciculo=10"));
    assert_status(&slip, 200);
    assert!(
        slip.contains("<h1>Routing slip for Revista Fictícia de Letras</h1>"),
        "{slip}"
    );
    // No Item: the subscription's branch.
    assert!(
        slip.contains("<p class=\"routing-slip-branch\">Central</p>"),
        "{slip}"
    );
    assert!(slip.contains("<dd>n. 2 (2026-02-15)</dd>"), "{slip}");
    let names: Vec<usize> = ["Lia Fictícia", "Rui Inventada", "Eva Imaginária"]
        .iter()
        .map(|name| {
            slip.find(&format!("<tr><td>{name}</td><td></td></tr>"))
                .unwrap()
        })
        .collect();
    assert!(names.windows(2).all(|pair| pair[0] < pair[1]), "{slip}");
    let every = slip.find("Pass it on within two days.").unwrap();
    let central = slip.find("Return it to the Central desk.").unwrap();
    let note = slip.find("Sign and pass on.").unwrap();
    assert!(every < note && central < note, "{slip}");
    assert!(!slip.contains("Norte desk"), "{slip}");

    for wrong in ["12", "99", "x"] {
        let path = format!("{ROUTING}/guia?fasciculo={wrong}");
        assert_status(&get(address, &session, &path), 404);
    }
    assert_status(&get(address, &session, &format!("{ROUTING}/guia")), 404);
    let editor = sign_in(address, "editor");
    let path = format!("{ROUTING}/guia?fasciculo=10");
    assert_status(&get(address, &editor, &path), 403);
    // Without `routing_adds_holds`, the slip only prints.
    let print = [
        ("csrf", token.as_str()),
        ("row_version", "2"),
        ("fasciculo", "10"),
    ];
    let guia = format!("{ROUTING}/guia");
    assert_status(&post(address, &session, &guia, &print), 404);
}

#[test]
fn printing_the_slip_places_holds_in_the_list_order_when_the_setting_is_on() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO serial_issues (id, subscription_id, status, planned, published,
                                        value_x, value_y, value_z, number)
                 VALUES (10, 1, 'arrived', '2026-02-15', '2026-02-15', 2, 0, 0, 'n. 2');",
        )
        .unwrap();
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[serials]\nrouting_adds_holds = true\n",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let session = sign_in(address, "circulacao");
    let token = three_on_the_list(address, &session);
    let guia = format!("{ROUTING}/guia");
    let page = get(address, &session, ROUTING);
    assert!(
        page.contains(&format!("<form method=\"post\" action=\"{guia}\"")),
        "{page}"
    );
    assert!(
        page.contains("without checking the circulation rules"),
        "{page}"
    );

    let print = |version: &'static str| {
        let fields = [
            ("csrf", token.as_str()),
            ("row_version", version),
            ("fasciculo", "10"),
        ];
        post(address, &session, &guia, &fields)
    };
    // A list read before its last change is refused, and no hold is placed.
    let stale = print("0");
    assert_status(&stale, 422);
    assert!(
        stale.contains("The routing list changed since you opened it."),
        "{stale}"
    );
    let printed = print("1");
    assert_status(&printed, 303);
    assert_eq!(
        location(&printed),
        format!("{guia}?fasciculo=10&reservas=3&movidas=0&mantidas=0")
    );
    let slip = get(address, &session, location(&printed));
    assert!(
        slip.contains("Holds: 3 placed, 0 moved to the list")
            && slip.contains("0 left as they were"),
        "{slip}"
    );
    // Record-level holds in list order, picked up at the slip's branch.
    let holds: Vec<(i64, i64, Option<i64>, i64)> =
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .prepare("SELECT patron_id, priority, item_id, pickup_id FROM holds ORDER BY priority")
            .unwrap()
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
    assert_eq!(holds, [(5, 1, None, 1), (6, 2, None, 1), (7, 3, None, 1)]);
}

/// Signs a patron in on the OPAC; the `Cookie:` line of the session.
fn reader(address: SocketAddr, card: &str) -> String {
    let page = get(address, "", "/conta/entrar");
    let session = format!("Cookie: {}\r\n", cookie(&page, "elzevir_patron_csrf"));
    let signed = post(
        address,
        &session,
        "/conta/entrar",
        &[
            ("csrf", csrf(&page).as_str()),
            ("card", card),
            ("password", "leitura-segura"),
        ],
    );
    assert_status(&signed, 303);
    format!("Cookie: {}\r\n", cookie(&signed, "elzevir_patron"))
}

/// Rui first and Lia second on the list; Lia and Eva may sign in on the OPAC; the list
/// keeper also works the desk.
fn two_on_the_list(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO routing_lists (subscription_id, note, row_version) VALUES (1, NULL, 1);
         INSERT INTO routing_list_patrons (subscription_id, patron_id, position)
             VALUES (1, 6, 1), (1, 5, 2);
         INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, 'operate_desk' FROM staff_accounts WHERE login IN ('circulacao', 'editor');",
    )
    .unwrap();
    let password = hash_password("leitura-segura").unwrap();
    db.execute(
        "UPDATE patrons SET password_hash = ?1 WHERE id IN (5, 7)",
        [password],
    )
    .unwrap();
}

#[test]
fn patrons_see_their_lists_on_the_opac_and_staff_on_the_patron_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    two_on_the_list(data.path());
    let lists = "/conta/listas-de-circulacao";
    {
        let (_server, address) = start(data.path());
        let lia = reader(address, "FIC-5");
        let account = get(address, &lia, "/conta");
        assert!(account.contains(&format!("href=\"{lists}\"")), "{account}");
        let page = get(address, &lia, lists);
        assert_status(&page, 200);
        assert!(page.contains("please contact the library"), "{page}");
        assert!(page.contains(">Revista Fictícia de Letras</a>"), "{page}");
        assert!(
            page.contains("<td data-label=\"Library\">Central</td>"),
            "{page}"
        );
        // Eva is on no list: no link, and the page says so.
        let eva = reader(address, "FIC-7");
        assert!(!get(address, &eva, "/conta").contains(lists));
        let page = get(address, &eva, lists);
        assert!(page.contains("not listed on any routing lists"), "{page}");
        // Staff see the list on the patron's page, linked for those who keep lists.
        let keeper = sign_in(address, "circulacao");
        let patron = get(address, &keeper, "/equipe/leitores/5");
        assert!(patron.contains("On 1 routing list"), "{patron}");
        assert!(
            patron.contains(&format!(
                "<a href=\"{ROUTING}\">Revista Fictícia de Letras</a>"
            )),
            "{patron}"
        );
        assert!(patron.contains("<td>2</td>"), "{patron}");
        let editor = sign_in(address, "editor");
        let patron = get(address, &editor, "/equipe/leitores/5");
        assert!(patron.contains("On 1 routing list"), "{patron}");
        assert!(!patron.contains(ROUTING), "{patron}");
        // Without a session the OPAC page asks to sign in.
        assert_status(&get(address, "", lists), 303);
    }
    // Turned off, the lists are kept but shown nowhere.
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[serials]\nrouting_lists = false\n",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let lia = reader(address, "FIC-5");
    assert!(!get(address, &lia, "/conta").contains(lists));
    assert_status(&get(address, &lia, lists), 404);
    let keeper = sign_in(address, "circulacao");
    let patron = get(address, &keeper, "/equipe/leitores/5");
    assert!(!patron.contains("patron-routing-lists"), "{patron}");
}
