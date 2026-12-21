// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting a subscription, the catalog's link to a new one and the counts on the
//! frequency and pattern lists, through the running server
//! (docs/specs/serials/subscriptions.md, items 16, 18, 22.4, 22.5 and 24.4).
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

/// A subscription of `instance` with fictional terms: monthly, numbered from 1.
fn subscribe(
    store: &ElzevirStore,
    actor: StaffId,
    instance: InstanceId,
    ends: Option<jiff::civil::Date>,
) {
    let first = date(2026, 1, 15);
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
            first_issue: first,
            start: first,
            length: ends
                .is_none()
                .then(|| Length::Issues(NonZeroU16::new(120).unwrap())),
            typed_end: ends,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [7, 0, 0],
            inner: [0, 0, 0],
            call_number: Some("050 R454".to_owned()),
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

/// A staff member who works and deletes subscriptions, one who only edits them, one who
/// does not, two journals with a subscription each (the second with an arrived issue)
/// and a third title with none.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut worker = None;
    for (login, permission) in [
        ("assinaturas", Permission::EditSubscriptions),
        ("editor", Permission::EditSubscriptions),
        ("balcao", Permission::OperateDesk),
    ] {
        let created = submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }),
        );
        let WriteOutput::StaffCreated(id) = created else {
            panic!("expected a staff account, got {created:?}")
        };
        worker.get_or_insert(id);
    }
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central') ON CONFLICT (id) DO NOTHING;
             INSERT INTO staff_permissions SELECT id, value FROM staff_accounts,
                 (SELECT 'create_subscriptions' AS value
                  UNION ALL SELECT 'delete_subscriptions'
                  UNION ALL SELECT 'cataloguing'
                  UNION ALL SELECT 'serial_settings')
                 WHERE login = 'assinaturas';",
        )
        .unwrap();
    let actor = worker.unwrap();
    let review = journal(&store, "Revista Fictícia de Letras", "0034-7280");
    let bulletin = journal(&store, "Boletim Imaginário", "1234-5679");
    journal(&store, "Atlas Imaginário de Rios", "2049-3630");
    subscribe(&store, actor, review, None);
    subscribe(&store, actor, bulletin, Some(date(2026, 3, 1)));
    store.shutdown().unwrap();
    // The bulletin's first issue arrived: it is the library's record of what came.
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE serial_issues SET status = 'arrived' WHERE subscription_id = 2;
             INSERT INTO serial_issues (subscription_id, status, planned, published,
                 value_x, value_y, value_z) VALUES (2, 'expected', '2026-02-15', '2026-02-15', 8, 0, 0);",
        )
        .unwrap();
}

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    request(address, "GET", path, session, "")
}

const NEW: &str = "/equipe/periodicos/assinaturas/nova";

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

#[test]
fn staff_delete_a_subscription_with_only_its_expected_issue() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let page = get(address, &session, "/equipe/periodicos/assinaturas/1");
    assert!(page.contains("Delete this subscription"), "{page}");
    assert!(
        page.contains("action=\"/equipe/periodicos/assinaturas/1/apagar\""),
        "{page}"
    );
    // Its History of changes (docs/specs/catalog/history.md, section 8).
    let changes = "/equipe/periodicos/assinaturas/1/alteracoes";
    assert!(page.contains(&format!("href=\"{changes}\"")), "{page}");
    let fields = [
        ("csrf", csrf(&page)),
        ("row_version", hidden(&page, "row_version")),
    ];
    let fields: Vec<_> = fields
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();

    // Someone else may not delete.
    let editor = sign_in(address, "editor");
    let editor_page = get(address, &editor, "/equipe/periodicos/assinaturas/1");
    assert!(
        !editor_page.contains("Delete this subscription"),
        "{editor_page}"
    );
    let editor_token = csrf(&get(
        address,
        &editor,
        "/equipe/periodicos/assinaturas/1/editar",
    ));
    assert_status(
        &post(
            address,
            &editor,
            "/equipe/periodicos/assinaturas/1/apagar",
            &[("csrf", &editor_token), ("row_version", fields[1].1)],
        ),
        403,
    );
    // Nor without the form's token.
    assert_status(
        &post(
            address,
            &session,
            "/equipe/periodicos/assinaturas/1/apagar",
            &[("csrf", "forged"), ("row_version", fields[1].1)],
        ),
        403,
    );

    let deleted = post(
        address,
        &session,
        "/equipe/periodicos/assinaturas/1/apagar",
        &fields,
    );
    assert_status(&deleted, 303);
    assert_eq!(
        location(&deleted),
        "/equipe/periodicos/assinaturas?feito=apagada"
    );
    let list = get(address, &session, location(&deleted));
    assert!(list.contains("Subscription deleted."), "{list}");
    assert_status(
        &get(address, &session, "/equipe/periodicos/assinaturas/1"),
        404,
    );
    // Its History stays, under its number, and says who may not read it.
    let trail = get(address, &session, changes);
    assert_status(&trail, 200);
    for said in [
        "Subscription number 1, deleted",
        "2 entries, page 1 of 1, newest first.",
        "Subscription created",
        "Subscription deleted",
        "href=\"/equipe/periodicos/assinaturas\"",
    ] {
        assert!(trail.contains(said), "{said}: {trail}");
    }
    assert_status(&get(address, &sign_in(address, "balcao"), changes), 403);
    assert_status(
        &post(
            address,
            &session,
            "/equipe/periodicos/assinaturas/1/apagar",
            &fields,
        ),
        404,
    );
}

#[test]
fn a_subscription_with_received_issues_is_not_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let page = get(address, &session, "/equipe/periodicos/assinaturas/2");
    let token = csrf(&page);
    let version = hidden(&page, "row_version");
    let refused = post(
        address,
        &session,
        "/equipe/periodicos/assinaturas/2/apagar",
        &[("csrf", &token), ("row_version", &version)],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("role=\"alert\">An issue of this subscription was already handled"),
        "{refused}"
    );
    assert!(
        refused.contains("<details class=\"content-remove\" open>"),
        "{refused}"
    );
    // A version read before a change is refused too.
    let stale = post(
        address,
        &session,
        "/equipe/periodicos/assinaturas/2/apagar",
        &[("csrf", &token), ("row_version", "999")],
    );
    assert_status(&stale, 422);
    assert_status(
        &get(address, &session, "/equipe/periodicos/assinaturas/2"),
        200,
    );
}

#[test]
fn the_lists_count_the_subscriptions_of_each_row() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let frequencies = get(address, &session, "/equipe/periodicos/frequencias");
    assert_status(&frequencies, 200);
    assert!(
        frequencies.contains("<th scope=\"col\">Subscriptions</th>"),
        "{frequencies}"
    );
    assert_eq!(
        frequencies
            .matches("<td class=\"serial-uses\">2 subscriptions</td>")
            .count(),
        1,
        "{frequencies}"
    );
    assert_eq!(
        frequencies
            .matches("<td class=\"serial-uses\">No subscriptions</td>")
            .count(),
        12,
        "{frequencies}"
    );
    let patterns = get(address, &session, "/equipe/periodicos/padroes");
    assert!(
        patterns.contains("<td class=\"serial-uses\">2 subscriptions</td>"),
        "{patterns}"
    );
}

#[test]
fn a_serial_offers_a_subscription_on_its_catalog_card() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    // The listing reads the index, which the indexer fills shortly after start.
    let deadline = Instant::now() + Duration::from_mins(1);
    let catalog = loop {
        let page = get(address, &session, "/equipe/acervo?q=imaginario");
        if (page.contains("Atlas Imaginário") && page.contains("Boletim Imaginário"))
            || Instant::now() > deadline
        {
            break page;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_status(&catalog, 200);
    assert!(catalog.contains("Atlas Imaginário"), "{catalog}");
    // The bulletin is a serial since its subscription; the atlas is not.
    assert!(
        catalog.contains(&format!("href=\"{NEW}?instancia=2\"")),
        "{catalog}"
    );
    assert!(
        !catalog.contains(&format!("href=\"{NEW}?instancia=3\"")),
        "{catalog}"
    );
    let editor = sign_in(address, "editor");
    let theirs = get(address, &editor, "/equipe/acervo?q=imaginario");
    assert!(!theirs.contains(NEW), "{theirs}");
}
