// SPDX-License-Identifier: GPL-3.0-or-later
//! The subscriptions list through the running server
//! (docs/specs/serials/subscriptions.md, items 20 and 22).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::collections::BTreeSet;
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

/// A staff member who works subscriptions, one who does not, two journals with a
/// subscription each, one of them already expired.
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
             INSERT INTO staff_permissions SELECT id, 'create_subscriptions' FROM staff_accounts
                 WHERE login = 'assinaturas';",
        )
        .unwrap();
    let actor = worker.unwrap();
    let review = journal(&store, "Revista Fictícia de Letras", "0034-7280");
    let bulletin = journal(&store, "Boletim Imaginário", "1234-5679");
    subscribe(&store, actor, review, None);
    subscribe(&store, actor, bulletin, Some(date(2026, 3, 1)));
    store.shutdown().unwrap();
}

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    request(address, "GET", path, session, "")
}

#[test]
fn staff_list_search_and_filter_subscriptions() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    // The indexer follows the outbox about once a second.
    let deadline = Instant::now() + Duration::from_mins(1);
    let open = loop {
        let page = get(address, &session, "/equipe/periodicos/assinaturas");
        if page.contains("Revista Fictícia de Letras") || Instant::now() > deadline {
            break page;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_status(&open, 200);
    let hub = get(address, &session, "/equipe/modulo/periodicos");
    assert!(
        hub.contains("href=\"/equipe/periodicos/assinaturas\""),
        "hub page entry"
    );
    assert!(open.contains("ISSN 0034-7280"), "{open}");
    assert!(open.contains("050 R454"));
    // The expected issue is numbered from the starting value with the pattern.
    assert!(
        open.contains("<span class=\"subscription-number\">"),
        "{open}"
    );
    assert!(open.contains("7</span>"), "{open}");
    // The bulletin ended on 1 March 2026, so it is not open.
    assert!(!open.contains("Boletim Imaginário"), "{open}");

    let expired = get(
        address,
        &session,
        "/equipe/periodicos/assinaturas?situacao=expired",
    );
    assert!(expired.contains("Boletim Imaginário"), "{expired}");
    assert!(!expired.contains("Revista Fictícia de Letras"));

    let found = get(
        address,
        &session,
        "/equipe/periodicos/assinaturas?situacao=all&busca=00347280",
    );
    assert!(found.contains("Revista Fictícia de Letras"), "{found}");
    assert!(!found.contains("Boletim Imaginário"));
    let none = get(
        address,
        &session,
        "/equipe/periodicos/assinaturas?situacao=all&busca=atlas",
    );
    assert!(none.contains("atlas"), "{none}");
    assert!(!none.contains("Revista Fictícia"));
    // No count above the empty message.
    assert!(!none.contains("subscription-total"), "{none}");

    // Staff without a subscription permission are refused, and see no entry.
    let desk = sign_in(address, "balcao");
    assert_status(&get(address, &desk, "/equipe/periodicos/assinaturas"), 403);
    let desk_hub = get(address, &desk, "/equipe/modulo/periodicos");
    assert!(!desk_hub.contains("/equipe/periodicos/assinaturas"));
    // Without a session the list sends to the sign-in page.
    assert_status(&get(address, "", "/equipe/periodicos/assinaturas"), 303);
}

/// docs/specs/catalog/barcode-scan.md, item 4.4: the catalog's one field reads the code on
/// a magazine's cover.
#[test]
fn the_catalog_box_finds_a_serial_by_its_cover() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let deadline = Instant::now() + Duration::from_mins(1);
    // The cover with the add-on of an issue, as a reader sends it.
    let page = loop {
        let page = get(address, &session, "/equipe/acervo?q=977003472800305");
        if page.contains("Revista Fictícia de Letras") || Instant::now() > deadline {
            break page;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_status(&page, 200);
    assert!(page.contains("Revista Fictícia de Letras"), "{page}");
    assert!(!page.contains("Boletim Imaginário"), "{page}");
    // The box keeps what was read.
    assert!(page.contains("value=\"977003472800305\""), "{page}");
    // A code read in halves is not taken for the cover.
    let half = get(address, &session, "/equipe/acervo?q=97700347280030");
    assert!(!half.contains("Revista Fictícia de Letras"), "{half}");
}

#[test]
fn a_subscription_page_shows_its_terms_and_preview() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    // The list leads to each subscription's page once the indexer caught up.
    let deadline = Instant::now() + Duration::from_mins(1);
    let list = loop {
        let page = get(
            address,
            &session,
            "/equipe/periodicos/assinaturas?situacao=all",
        );
        if page.contains("Boletim Imaginário") || Instant::now() > deadline {
            break page;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(
        list.contains(
            "<a href=\"/equipe/periodicos/assinaturas/1\">Revista Fictícia de Letras</a>"
        ),
        "{list}"
    );

    let review = get(address, &session, "/equipe/periodicos/assinaturas/1");
    assert_status(&review, 200);
    for shown in [
        "Revista Fictícia de Letras",
        "ISSN 0034-7280",
        "Central",
        "050 R454",
        "Adds no item",
        "120 issues",
        "(from the length)",
        "The library&#39;s",
        "1 per month</dd>",
    ] {
        assert!(review.contains(shown), "{shown}: {review}");
    }
    // The preview starts at the first issue with the starting value, a month apart.
    assert!(review.contains("<td>1</td>"), "{review}");
    assert!(review.contains("<td>12</td>"), "{review}");
    assert!(!review.contains("<td>13</td>"), "{review}");
    assert!(review.contains("And 108 more issues."), "{review}");
    // No note was written, so there is no notes group.
    assert!(!review.contains("subscription-notes"), "{review}");

    // The bulletin's end was typed: it is shown as is, and the preview stops there.
    let bulletin = get(address, &session, "/equipe/periodicos/assinaturas/2");
    assert_status(&bulletin, 200);
    assert!(!bulletin.contains("(from the length)"), "{bulletin}");
    assert!(bulletin.contains("<td>2</td>"), "{bulletin}");
    assert!(!bulletin.contains("<td>3</td>"), "{bulletin}");
    assert!(!bulletin.contains("more issue"), "{bulletin}");

    for missing in [
        "/equipe/periodicos/assinaturas/99",
        "/equipe/periodicos/assinaturas/x",
    ] {
        assert_status(&get(address, &session, missing), 404);
    }
    let desk = sign_in(address, "balcao");
    assert_status(
        &get(address, &desk, "/equipe/periodicos/assinaturas/1"),
        403,
    );
    assert_status(&get(address, "", "/equipe/periodicos/assinaturas/1"), 303);
}

#[test]
fn subscriptions_are_found_by_vendor_and_the_vendor_page_links_them() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    // The first subscription names an active vendor, the second one an inactive vendor;
    // the desk clerk keeps the vendors but sees no subscription.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes)
                 VALUES (1, 'Agência Fictícia', 1, ''), (2, 'Livraria Antiga', 0, ''),
                        (3, 'Editora Sem Assinaturas', 1, '');
             INSERT INTO subscription_vendors VALUES (1, 1), (2, 2);
             INSERT INTO staff_permissions SELECT id, 'vendors' FROM staff_accounts;",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let filtered = "/equipe/periodicos/assinaturas?situacao=all&fornecedor=1";
    let deadline = Instant::now() + Duration::from_mins(1);
    let by_vendor = loop {
        let page = get(address, &session, filtered);
        if page.contains("Revista Fictícia de Letras") || Instant::now() > deadline {
            break page;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(
        by_vendor.contains("Revista Fictícia de Letras"),
        "{by_vendor}"
    );
    assert!(!by_vendor.contains("Boletim Imaginário"), "{by_vendor}");
    assert!(
        by_vendor.contains("<option value=\"1\" selected>Agência Fictícia</option>"),
        "{by_vendor}"
    );
    // An inactive vendor stays in the filter, marked.
    assert!(
        by_vendor.contains("<option value=\"2\">Livraria Antiga (inactive)</option>"),
        "{by_vendor}"
    );
    let old = get(
        address,
        &session,
        "/equipe/periodicos/assinaturas?situacao=all&fornecedor=2",
    );
    assert!(old.contains("Boletim Imaginário"), "{old}");
    assert!(!old.contains("Revista Fictícia de Letras"), "{old}");

    let vendor = get(address, &session, "/equipe/aquisicao/fornecedores/1");
    assert!(
        vendor.contains(
            "<a href=\"/equipe/periodicos/assinaturas?situacao=all&#38;fornecedor=1\">See the subscription that names this vendor</a>"
        ),
        "{vendor}"
    );
    let unused = get(address, &session, "/equipe/aquisicao/fornecedores/3");
    assert!(
        unused.contains("No subscription names this vendor."),
        "{unused}"
    );
    let desk = get(
        address,
        &sign_in(address, "balcao"),
        "/equipe/aquisicao/fornecedores/1",
    );
    assert_status(&desk, 200);
    assert!(!desk.contains("vendor-subscriptions"), "{desk}");
}
