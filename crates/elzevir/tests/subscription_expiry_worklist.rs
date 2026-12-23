// SPDX-License-Identifier: GPL-3.0-or-later
//! The expiry worklist and renewing several subscriptions at once, through the running
//! server (docs/specs/serials/renewal-and-expiry.md, items 9 and 18).
//!
//! The end dates are far in the past or the future, so the real today decides nothing.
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
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, Subscriptions,
};
use elzevir_domain::catalog::{BranchId, IdentifierKind, InstanceId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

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

/// A monthly subscription of `instance` that starts on `start`, a month before its first
/// issue, with `length` monthly issues and the end date `end`.
fn subscribe(
    store: &ElzevirStore,
    actor: StaffId,
    instance: InstanceId,
    start: Date,
    length: Option<u16>,
    end: Date,
) {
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
            first_issue: start.checked_add(jiff::Span::new().days(14)).unwrap(),
            start,
            length: length.map(|issues| Length::Issues(NonZeroU16::new(issues).unwrap())),
            typed_end: Some(end),
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: Some("Assinatura doada".to_owned()),
            staff_note: Some("Conferir a nota fiscal".to_owned()),
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    Subscriptions::change(store, actor, command).unwrap();
}

/// Staff "gerente" (creates the subscriptions), "prazos" (check expiry and renew) and "consulta" (check expiry only); four
/// subscriptions:
/// 1. "Revista Futura", ending 2099-06-01 after 12 issues;
/// 2. "Boletim Antigo", which ended 2001-01-01;
/// 3. "Gazeta Perene", ending 2099-03-01 with no length;
/// 4. "Anuário Encerrado", ending 2099-01-01, closed.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut actor = None;
    for (login, permissions) in [
        (
            "gerente",
            vec![
                Permission::CreateSubscriptions,
                Permission::EditSubscriptions,
            ],
        ),
        (
            "prazos",
            vec![Permission::CheckExpiry, Permission::RenewSubscriptions],
        ),
        ("consulta", vec![Permission::CheckExpiry]),
        ("editor", vec![Permission::EditSubscriptions]),
    ] {
        let mut granted: BTreeSet<_> = permissions.into_iter().collect();
        granted.insert(Permission::StaffInterface);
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
    let actor = actor.unwrap();
    for (title, issn, start, length, end) in [
        (
            "Revista Futura",
            "0034-7280",
            date(2098, 6, 1),
            Some(12),
            date(2099, 6, 1),
        ),
        (
            "Boletim Antigo",
            "1234-5679",
            date(2000, 1, 1),
            Some(12),
            date(2001, 1, 1),
        ),
        (
            "Gazeta Perene",
            "0000-0019",
            date(2098, 3, 1),
            None,
            date(2099, 3, 1),
        ),
        (
            "Anuário Encerrado",
            "2049-3630",
            date(2098, 1, 1),
            Some(12),
            date(2099, 1, 1),
        ),
    ] {
        let instance = journal(&store, title, issn);
        subscribe(&store, actor, instance, start, length, end);
    }
    let closed = store.subscription(SubscriptionId(4)).unwrap().unwrap();
    Subscriptions::change(
        &store,
        actor,
        SubscriptionCommand::Close {
            id: closed.id,
            row_version: closed.row_version,
        },
    )
    .unwrap();
    store.shutdown().unwrap();
}

const WORKLIST: &str = "/equipe/periodicos/vencimentos";

/// The worklist until the index has caught up with the four subscriptions.
fn listed(address: SocketAddr, session: &str, path: &str, expected: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let page = get(address, session, path);
        if page.contains(expected) || Instant::now() > deadline {
            return page;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn the_worklist_lists_open_subscriptions_ending_before_the_date() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "consulta");

    let empty = get(address, &session, WORKLIST);
    assert_status(&empty, 200);
    assert!(
        empty.contains("Choose a date to see the subscriptions that end before it."),
        "{empty}"
    );

    let page = listed(
        address,
        &session,
        &format!("{WORKLIST}?ate=2100-01-01"),
        "Revista Futura",
    );
    assert_status(&page, 200);
    assert!(page.contains("Revista Futura"), "{page}");
    assert!(page.contains("Gazeta Perene"), "{page}");
    assert!(page.contains("ISSN 0034-7280"), "{page}");
    assert!(page.contains("Assinatura doada"), "{page}");
    assert!(page.contains("Conferir a nota fiscal"), "{page}");
    assert!(page.contains("2099-06-01"), "{page}");
    // Expired ones only when asked; closed ones never.
    assert!(!page.contains("Boletim Antigo"), "{page}");
    assert!(!page.contains("Anuário Encerrado"), "{page}");
    // In title order.
    let gazette = page.find("Gazeta Perene").unwrap();
    let review = page.find("Revista Futura").unwrap();
    assert!(gazette < review, "{page}");
    // Staff who only check expiry get no tick boxes or Renew.
    assert!(!page.contains("name=\"assinatura\""), "{page}");
    assert!(!page.contains("Renew selected"), "{page}");

    let with_expired = get(
        address,
        &session,
        &format!("{WORKLIST}?ate=2100-01-01&vencidas=1"),
    );
    assert!(with_expired.contains("Boletim Antigo"), "{with_expired}");
    assert!(
        !with_expired.contains("Anuário Encerrado"),
        "{with_expired}"
    );

    // "Before" leaves out the subscription ending on that very day.
    let before = get(address, &session, &format!("{WORKLIST}?ate=2099-06-01"));
    assert!(!before.contains("Revista Futura"), "{before}");
    assert!(before.contains("Gazeta Perene"), "{before}");

    let searched = get(
        address,
        &session,
        &format!("{WORKLIST}?ate=2100-01-01&busca=gazeta"),
    );
    assert!(searched.contains("Gazeta Perene"), "{searched}");
    assert!(!searched.contains("Revista Futura"), "{searched}");

    let bad = get(address, &session, &format!("{WORKLIST}?ate=amanha"));
    assert_status(&bad, 200);
    assert!(bad.contains("Choose a date."), "{bad}");

    // The worklist's holders may open the subscription it links to.
    assert_status(
        &get(address, &session, "/equipe/periodicos/assinaturas/1"),
        200,
    );
    // Without "check expiry" the worklist is closed.
    let editor = sign_in(address, "editor");
    assert_status(&get(address, &editor, WORKLIST), 403);
    assert_status(
        &post(address, &session, WORKLIST, &[("csrf", &csrf(&page))]),
        403,
    );
}

#[test]
fn renew_selected_renews_each_and_lists_those_skipped() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "prazos");
    let path = format!("{WORKLIST}?ate=2100-01-01&vencidas=1");
    let page = listed(address, &session, &path, "Revista Futura");
    assert!(page.contains("Renew selected"), "{page}");
    assert!(
        page.contains("href=\"/equipe/periodicos/assinaturas/1/renovar\""),
        "{page}"
    );
    let token = csrf(&page);
    let tick = |id: &str| {
        page.split_once(&format!("name=\"assinatura\" value=\"{id}:"))
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
            .to_owned()
    };
    let (review, bulletin, gazette) = (
        format!("1:{}", tick("1")),
        format!("2:{}", tick("2")),
        format!("3:{}", tick("3")),
    );
    let renewed = post(
        address,
        &session,
        WORKLIST,
        &[
            ("csrf", &token),
            ("ate", "2100-01-01"),
            ("vencidas", "1"),
            ("assinatura", &review),
            ("assinatura", &bulletin),
            ("assinatura", &gazette),
        ],
    );
    assert_status(&renewed, 200);
    assert!(renewed.contains("2 subscriptions renewed."), "{renewed}");
    assert!(
        renewed.contains("Gazeta Perene: it has no length to keep."),
        "{renewed}"
    );

    // Each started again on its end date and kept its length of 12 monthly issues.
    let review_page = get(address, &session, "/equipe/periodicos/assinaturas/1");
    assert!(
        review_page.contains("<dt>Starts</dt><dd>2099-06-01</dd>"),
        "{review_page}"
    );
    assert!(review_page.contains("<dd>2100-06-01</dd>"), "{review_page}");
    let bulletin_page = get(address, &session, "/equipe/periodicos/assinaturas/2");
    assert!(
        bulletin_page.contains("<dt>Starts</dt><dd>2001-01-01</dd>"),
        "{bulletin_page}"
    );

    // The versions read are stale now: a second post renews nothing.
    let again = post(
        address,
        &session,
        WORKLIST,
        &[
            ("csrf", &token),
            ("ate", "2100-01-01"),
            ("assinatura", &review),
        ],
    );
    assert_status(&again, 200);
    assert!(again.contains("0 subscriptions renewed."), "{again}");
    assert!(again.contains("Revista Futura: "), "{again}");

    // A wrong session token changes nothing.
    let forged = post(
        address,
        &session,
        WORKLIST,
        &[("csrf", "forged"), ("assinatura", &review)],
    );
    assert_status(&forged, 403);
}

#[test]
fn the_staff_home_counts_subscriptions_ending_soon_or_past() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "consulta");
    // Only the subscription that ended in 2001 counts: the others end in 2099, and the
    // closed one never counts.
    let home = listed(address, &session, "/equipe", "1 subscription to renew");
    assert!(
        home.contains("<a class=\"pending-chip\" href=\"/equipe/periodicos/vencimentos?ate="),
        "{home}"
    );
    assert!(
        home.contains("&#38;vencidas=1\">1 subscription to renew</a>"),
        "{home}"
    );
    // The Serials hub page has the same count, opening the worklist on what it counted
    // (interface §22 item 19).
    let hub = get(address, &session, "/equipe/modulo/periodicos");
    assert_status(&hub, 200);
    assert!(
        hub.contains("&#38;vencidas=1\">1 subscription ending within 30 days or ended</a>"),
        "{hub}"
    );
    // Without "check expiry" the home shows no count.
    let editor = sign_in(address, "editor");
    let hub = get(address, &editor, "/equipe/modulo/periodicos");
    assert!(!hub.contains("ending within 30 days"), "{hub}");
    let home = get(address, &editor, "/equipe");
    assert_status(&home, 200);
    // The header's renewal scope has "to renew" in its hint (interface §22 item 15).
    assert!(!home.contains("to renew</a>"), "{home}");
}

#[test]
fn a_subscription_page_warns_when_the_home_counts_it() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "consulta");
    let home = listed(address, &session, "/equipe", "1 subscription to renew");
    let counted = home
        .split("<a class=\"pending-chip\" href=\"/equipe/periodicos/vencimentos?")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .replace("&#38;", "&");
    let worklist = get(address, &session, &format!("{WORKLIST}?{counted}"));
    for (id, title) in [
        (1, "Revista Futura"),
        (2, "Boletim Antigo"),
        (3, "Gazeta Perene"),
        (4, "Anuário Encerrado"),
    ] {
        let page = get(
            address,
            &session,
            &format!("/equipe/periodicos/assinaturas/{id}"),
        );
        assert_status(&page, 200);
        let warned = page.contains("This subscription has expired")
            || page.contains("This subscription is about to expire");
        assert_eq!(warned, worklist.contains(title), "{title}: {page}");
        assert_eq!(warned, id == 2, "{title}");
        assert_eq!(page.contains(" days ago."), id == 2, "{title}: {page}");
    }
}
