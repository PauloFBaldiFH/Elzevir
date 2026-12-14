// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing, closing and reopening a subscription, and the expiry warnings, through the
//! running server (docs/specs/serials/renewal-and-expiry.md, items 15 to 17).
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

/// A staff member who renews and edits subscriptions, one who only edits them and one
/// who only receives issues; a subscription whose expected issue is the last before its
/// end (about to expire) and one whose expected issue is past its end (expired).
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
            "assinaturas",
            vec![
                Permission::EditSubscriptions,
                Permission::CreateSubscriptions,
                Permission::RenewSubscriptions,
                Permission::ReceiveIssues,
            ],
        ),
        ("editor", vec![Permission::EditSubscriptions]),
        ("recebimento", vec![Permission::ReceiveIssues]),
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
    let review = journal(&store, "Revista Fictícia de Letras", "0034-7280");
    let bulletin = journal(&store, "Boletim Imaginário", "1234-5679");
    subscribe(&store, actor, review);
    subscribe(&store, actor, bulletin);
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE serial_issues SET planned = '2026-12-15', published = '2026-12-15'
                 WHERE subscription_id = 1;
             UPDATE serial_issues SET planned = '2027-02-15', published = '2027-02-15'
                 WHERE subscription_id = 2;",
        )
        .unwrap();
}

const PAGE: &str = "/equipe/periodicos/assinaturas/1";
const RENEW: &str = "/equipe/periodicos/assinaturas/1/renovar";

fn renewal_fields<'a>(
    form: &'a str,
    version: &'a str,
    start: &'a str,
    length: &'a str,
) -> Vec<(&'a str, &'a str)> {
    vec![
        ("csrf", form),
        ("row_version", version),
        ("start", start),
        ("length", length),
        ("length_unit", "issues"),
        ("intent", "renew"),
    ]
}

#[test]
fn staff_renew_a_subscription_about_to_expire() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let page = get(address, &session, PAGE);
    assert!(
        page.contains("This subscription is about to expire: it ends on"),
        "{page}"
    );
    assert!(page.contains(&format!("href=\"{RENEW}\"")), "{page}");
    assert!(page.contains("Never renewed"), "{page}");

    // The form starts on the current end date with the current length.
    let form = get(address, &session, RENEW);
    assert_status(&form, 200);
    assert!(form.contains("value=\"2027-01-15\""), "{form}");
    assert!(form.contains("name=\"length\" type=\"number\""), "{form}");
    assert!(form.contains("The renewal ends on 2028-01-15."), "{form}");
    let token = csrf(&form);
    let version = hidden(&form, "row_version");

    // Asking for the end date only shows it again.
    let mut preview = renewal_fields(&token, &version, "2027-01-01", "6");
    preview.retain(|(name, _)| *name != "intent");
    preview.push(("intent", "preview"));
    let shown = post(address, &session, RENEW, &preview);
    assert_status(&shown, 200);
    assert!(shown.contains("data-subscription-preview"), "{shown}");

    // A renewal without a length is refused, and the form keeps what was typed.
    let refused = post(
        address,
        &session,
        RENEW,
        &renewal_fields(&token, &version, "2027-03-01", ""),
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("Type the length of the renewal."),
        "{refused}"
    );
    assert!(refused.contains("value=\"2027-03-01\""), "{refused}");

    let renewed = post(
        address,
        &session,
        RENEW,
        &renewal_fields(&token, &version, "2027-01-01", "12"),
    );
    assert_status(&renewed, 303);
    assert_eq!(
        location(&renewed),
        "/equipe/periodicos/assinaturas/1?feito=renovada"
    );
    let page = get(address, &session, location(&renewed));
    assert!(page.contains("Subscription renewed."), "{page}");
    assert!(!page.contains("Never renewed"), "{page}");
    assert!(!page.contains("about to expire"), "{page}");
    // Twelve monthly issues after the new start (`GetExpirationDate` counts from it).
    assert!(page.contains("<dd>2028-01-01</dd>"), "{page}");

    // The version read is stale now.
    let stale = post(
        address,
        &session,
        RENEW,
        &renewal_fields(&token, &version, "2028-01-01", "12"),
    );
    assert_status(&stale, 422);
    assert!(
        stale.contains("Someone changed this subscription meanwhile."),
        "{stale}"
    );
}

#[test]
fn an_expired_subscription_warns_on_its_page_issues_and_receiving() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let renew = "href=\"/equipe/periodicos/assinaturas/2/renovar\"";
    for path in [
        "/equipe/periodicos/assinaturas/2",
        "/equipe/periodicos/assinaturas/2/fasciculos",
        "/equipe/periodicos/assinaturas/2/receber",
    ] {
        let page = get(address, &session, path);
        assert_status(&page, 200);
        assert!(
            page.contains("This subscription has expired: it ended on"),
            "{path}: {page}"
        );
        assert!(page.contains(renew), "{path}: {page}");
    }
    // Staff who only receive see the warning without the link.
    let receiver = sign_in(address, "recebimento");
    let page = get(
        address,
        &receiver,
        "/equipe/periodicos/assinaturas/2/receber",
    );
    assert!(page.contains("This subscription has expired"), "{page}");
    assert!(!page.contains(renew), "{page}");
    assert_status(
        &get(
            address,
            &receiver,
            "/equipe/periodicos/assinaturas/2/renovar",
        ),
        403,
    );
}

#[test]
fn staff_who_edit_close_and_reopen_a_subscription() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let editor = sign_in(address, "editor");
    let page = get(address, &editor, PAGE);
    // Editing is not renewing.
    assert!(!page.contains(&format!("href=\"{RENEW}\"")), "{page}");
    assert_status(&get(address, &editor, RENEW), 403);
    assert!(
        page.contains("action=\"/equipe/periodicos/assinaturas/1/encerrar\""),
        "{page}"
    );
    let token = csrf(&page);
    let version = hidden(&page, "row_version");
    assert_status(
        &post(
            address,
            &editor,
            "/equipe/periodicos/assinaturas/1/encerrar",
            &[("csrf", "forged"), ("row_version", &version)],
        ),
        403,
    );
    let closed = post(
        address,
        &editor,
        "/equipe/periodicos/assinaturas/1/encerrar",
        &[("csrf", &token), ("row_version", &version)],
    );
    assert_status(&closed, 303);
    assert_eq!(
        location(&closed),
        "/equipe/periodicos/assinaturas/1?feito=encerrada"
    );
    let page = get(address, &editor, location(&closed));
    assert!(page.contains("Subscription closed."), "{page}");
    assert!(
        page.contains("action=\"/equipe/periodicos/assinaturas/1/reabrir\""),
        "{page}"
    );
    // A closed subscription shows no warning.
    assert!(!page.contains("about to expire"), "{page}");

    // The renewer finds no renewal while it is closed.
    let session = sign_in(address, "assinaturas");
    let renewer_page = get(address, &session, PAGE);
    assert!(
        !renewer_page.contains(&format!("href=\"{RENEW}\"")),
        "{renewer_page}"
    );
    let form = get(address, &session, RENEW);
    assert_status(&form, 303);

    // Closing again with the old version is refused on the page.
    let stale = post(
        address,
        &editor,
        "/equipe/periodicos/assinaturas/1/reabrir",
        &[("csrf", &token), ("row_version", &version)],
    );
    assert_status(&stale, 422);
    assert!(
        stale.contains("Someone changed this subscription meanwhile."),
        "{stale}"
    );

    let version = hidden(&page, "row_version");
    let reopened = post(
        address,
        &editor,
        "/equipe/periodicos/assinaturas/1/reabrir",
        &[("csrf", &token), ("row_version", &version)],
    );
    assert_status(&reopened, 303);
    let page = get(address, &editor, location(&reopened));
    assert!(page.contains("Subscription reopened."), "{page}");
    assert!(page.contains("about to expire"), "{page}");
}

#[test]
fn a_renewal_adds_a_suggestion_when_the_library_asks() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[serials]\nrenewal_adds_suggestion = true\n",
    )
    .unwrap();
    let (server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let form = get(address, &session, RENEW);
    assert!(form.contains("Purchase suggestion"), "{form}");
    let token = csrf(&form);
    let version = hidden(&form, "row_version");
    let mut fields = renewal_fields(&token, &version, "2027-01-01", "12");
    fields.push(("branch", "1"));
    fields.push(("note", "Renovar por mais um ano"));
    assert_status(&post(address, &session, RENEW, &fields), 303);
    drop(server);
    let (title, note, branch): (String, String, i64) =
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .query_row(
                "SELECT title, note, branch_id FROM suggestions WHERE patron_id IS NULL",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
    assert_eq!(
        (title.as_str(), note.as_str(), branch),
        ("Revista Fictícia de Letras", "Renovar por mais um ano", 1)
    );
}
