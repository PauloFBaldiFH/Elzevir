// SPDX-License-Identifier: GPL-3.0-or-later
//! The claims page through the running server: the vendors with late and missing issues,
//! one vendor's issues, and the claim e-mailed and then recorded
//! (docs/specs/serials/late-issues.md, items 17 to 21).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::num::NonZeroU16;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, WorkChange};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::serial_issues::{IssueAction, IssueChange, IssueCommand, SerialIssues};
use elzevir_app::serial_items::ReceivedItems;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, Subscriptions,
};
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::receiving::{IssueEdit, IssueState, Missing};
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

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    request(address, "GET", path, session, "")
}

fn post(address: SocketAddr, session: &str, path: &str, fields: &[(&str, &str)]) -> String {
    let encode = |text: &str| {
        text.bytes()
            .map(|byte| match byte {
                b' ' => "+".to_owned(),
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' => {
                    char::from(byte).to_string()
                }
                other => format!("%{other:02X}"),
            })
            .collect::<String>()
    };
    let body = fields
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, &body)
}

fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| {
            line.strip_prefix("location: ")
                .or_else(|| line.strip_prefix("Location: "))
        })
        .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn staff(store: &ElzevirStore, login: &str, permission: Permission) -> StaffId {
    let created = submit(
        store,
        WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, permission].into(),
        }),
    );
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected a staff account, got {created:?}")
    };
    id
}

/// A monthly subscription of a fictional journal, numbered from 7.
fn subscribe(store: &ElzevirStore, actor: StaffId) -> SubscriptionId {
    let record = new_record(
        vec![WorkChange::Title("Revista Fictícia de Letras".to_owned())],
        Vec::new(),
    )
    .unwrap();
    let instance: InstanceId = match submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
    ) {
        WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => instance,
        other => panic!("a new record answers with its Instance, got {other:?}"),
    };
    let first = date(2026, 1, 15);
    let draft = SubscriptionDraft {
        instance,
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: Some(VendorId(1)),
        frequency: FrequencyId(7),
        pattern: PatternId(1),
        language: None,
        terms: Terms {
            first_issue: first,
            start: first,
            length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
            typed_end: None,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [7, 0, 0],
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
    match Subscriptions::change(store, actor, command).unwrap() {
        elzevir_app::subscriptions::SubscriptionOutput::Saved { id, .. } => id,
        other => panic!("expected a saved subscription, got {other:?}"),
    }
}

/// Gives the expected issue `state`, numbered `number`, published on its planned date.
fn settle(
    store: &ElzevirStore,
    actor: StaffId,
    id: SubscriptionId,
    number: &str,
    state: IssueState,
) {
    let expected = store
        .issues(id)
        .unwrap()
        .into_iter()
        .find(|issue| issue.state == IssueState::Expected)
        .unwrap();
    let mut edit = IssueEdit {
        number: number.to_owned(),
        planned: expected.planned,
        published: expected.planned,
        published_on: None,
        note: None,
        state,
    };
    if state == IssueState::Arrived && number == "No. 9" {
        edit.note = Some("Capa rasgada".to_owned());
        edit.published_on = Some("março de 2026".to_owned());
    }
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![IssueChange {
            issue: expected.id,
            row_version: expected.row_version,
            action: IssueAction::Edit(edit),
        }],
        skipped: 0,
        carry_notes: false,
        added: None,
        items: ReceivedItems::default(),
    };
    SerialIssues::change(store, actor, command).unwrap();
}

/// Staff who claim, desk staff, two vendors (one whose contacts receive claims, one
/// without such a contact) and a subscription of the first with issue 8 missing and 11
/// expected since May.
fn library(data: &Path) -> SubscriptionId {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let receiver = staff(&store, "recebe", Permission::ReceiveIssues);
    let editor = staff(&store, "editor", Permission::CreateSubscriptions);
    staff(&store, "balcao", Permission::OperateDesk);
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central') ON CONFLICT (id) DO NOTHING;
             INSERT INTO vendors (id, name, active, notes) VALUES
                 (1, 'Agência Fictícia de Periódicos', 1, ''),
                 (2, 'Distribuidora Sem Contato', 1, '');
             INSERT INTO vendor_contacts VALUES
                 (1, 0, 'Pedidos', '', '', '', 'pedidos@agencia.example', '', 1, 0),
                 (1, 1, 'Rita Assinaturas', '', '', '', 'rita@agencia.example', '', 1, 1),
                 (1, 2, 'Financeiro', '', '', '', 'financeiro@agencia.example', '', 0, 0),
                 (2, 0, 'Vendas', '', '', '', 'vendas@distribuidora.example', '', 0, 0);",
        )
        .unwrap();
    let id = subscribe(&store, editor);
    settle(&store, receiver, id, "No. 7", IssueState::Arrived);
    settle(
        &store,
        receiver,
        id,
        "No. 8",
        IssueState::Missing(Missing::Lost),
    );
    settle(&store, receiver, id, "No. 9", IssueState::Arrived);
    settle(&store, receiver, id, "No. 10", IssueState::Arrived);
    store.shutdown().unwrap();
    id
}

/// A mail server that answers one session, refusing the recipients when `refuse` is set,
/// and hands back the message it was given.
fn mail_server(refuse: bool) -> (u16, std::thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let mut seen = String::new();
        writer.write_all(b"220 localhost ESMTP\r\n").unwrap();
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            let command = line.to_ascii_uppercase();
            let answer: &[u8] = if command.starts_with("EHLO") {
                b"250-localhost\r\n250 8BITMIME\r\n"
            } else if command.starts_with("RCPT") && refuse {
                b"550 no such mailbox\r\n"
            } else if command.starts_with("RCPT") {
                seen.push_str(&line);
                b"250 ok\r\n"
            } else if command.starts_with("DATA") {
                writer.write_all(b"354 go on\r\n").unwrap();
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == ".\r\n" {
                        break;
                    }
                    seen.push_str(&line);
                }
                b"250 queued\r\n"
            } else if command.starts_with("QUIT") {
                writer.write_all(b"221 bye\r\n").unwrap();
                break;
            } else {
                b"250 ok\r\n"
            };
            writer.write_all(answer).unwrap();
            line.clear();
        }
        seen
    });
    (port, server)
}

/// Points the server at a mail server on `port`, with the claims' own sender.
fn mail_config(data: &Path, port: u16) {
    std::fs::write(
        data.join("elzevir.toml"),
        format!(
            "[notices.email]\nfrom = \"biblioteca@example.org\"\nhost = \"127.0.0.1\"\n\
             port = {port}\nsecurity = \"none\"\n\
             [serials]\nclaims_from = \"Periódicos <periodicos@example.org>\"\n\
             claims_reply_to = \"aquisicao@example.org\"\n"
        ),
    )
    .unwrap();
}

fn grant_claims(data: &Path) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO staff_permissions SELECT id, 'claim_issues' FROM staff_accounts
             WHERE login = 'recebe' ON CONFLICT DO NOTHING;",
        )
        .unwrap();
}

fn count(data: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

/// The id of the issue whose row on `page` shows `number`.
fn ticked_id(page: &str, number: &str) -> String {
    let row = page
        .split("<tr ")
        .find(|row| row.contains(&format!("<td data-label=\"Number\">{number}</td>")))
        .unwrap_or_else(|| panic!("no row {number} in {page}"));
    row.split_once("name=\"fasciculo\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

const PAGE: &str = "/equipe/periodicos/reclamacoes";

/// `text` with its quoted-printable body read back: soft breaks joined and `=XX` bytes
/// decoded.
fn quoted_printable(text: &str) -> String {
    let joined = text.replace("=\r\n", "");
    let mut bytes = Vec::new();
    let mut rest = joined.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let hex = after
            .get(..2)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        if let (b'=', Some(decoded)) = (byte, hex) {
            bytes.push(decoded);
            rest = after.get(2..).unwrap();
        } else {
            bytes.push(byte);
            rest = after;
        }
    }
    String::from_utf8(bytes).unwrap()
}

#[test]
fn the_page_lists_vendors_and_issues_and_says_when_claims_cannot_go() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    grant_claims(data.path());
    let (server, address) = start(data.path());
    let desk = sign_in(address, "balcao");
    assert_status(&get(address, &desk, PAGE), 403);
    let session = sign_in(address, "recebe");
    let hub = get(address, &session, "/equipe/modulo/periodicos");
    assert!(
        hub.contains("href=\"/equipe/periodicos/reclamacoes\""),
        "{hub}"
    );
    let hub = get(address, &desk, "/equipe/modulo/periodicos");
    assert!(!hub.contains("/equipe/periodicos/reclamacoes"), "{hub}");
    let page = get(address, &session, PAGE);
    assert_status(&page, 200);
    assert!(
        page.contains("Claims cannot be sent: the server has no e-mail set up.")
            && page.contains("Agência Fictícia de Periódicos")
            && page.contains("2 issues")
            && !page.contains("Distribuidora Sem Contato")
            && page.contains("Choose a vendor to see its issues."),
        "{page}"
    );
    let vendor = get(address, &session, &format!("{PAGE}?fornecedor=1"));
    assert!(
        vendor.contains(
            "The claim goes to Rita Assinaturas (rita@agencia.example), with a copy to Pedidos (pedidos@agencia.example)."
        ) && vendor.contains("Revista Fictícia de Letras")
            && vendor.contains("<td data-label=\"Number\">No. 8</td>")
            && vendor.contains("<td data-label=\"Number\">No. 11</td>")
            && !vendor.contains("<td data-label=\"Number\">No. 9</td>")
            && vendor.contains("data-label=\"Last claim\">Never</td>")
            && vendor.contains(" disabled")
            && !vendor.contains("Claim the ticked issues"),
        "{vendor}"
    );
    let refused = post(
        address,
        &session,
        PAGE,
        &[
            ("csrf", &csrf(&vendor)),
            ("fornecedor", "1"),
            ("fasciculo", &ticked_id(&vendor, "No. 8")),
        ],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("The claim was not sent: the server has no e-mail set up."),
        "{refused}"
    );
    drop(server);
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM serial_issues WHERE claims > 0"
        ),
        0
    );
}

/// The message is seen before it goes, for one issue and for all of the vendor's; the mail
/// server of the test takes one message, which is the claim's.
fn sees_the_message_first(
    address: SocketAddr,
    session: &str,
    token: &str,
    [eight, eleven]: [&str; 2],
) {
    // The message is seen first, for one issue and for all of them, and nothing goes.
    let one = [
        ("csrf", token),
        ("fornecedor", "1"),
        ("fasciculo", eight),
        ("acao", "ver"),
    ];
    let seen = post(address, session, PAGE, &one);
    assert_status(&seen, 200);
    assert!(seen.contains("The message for 1 issue"), "{seen}");
    assert!(
        seen.contains("Claim of serial issues not received"),
        "{seen}"
    );
    assert!(
        seen.contains("Revista Fictícia de Letras: No. 8, expected on")
            && !seen.contains("Revista Fictícia de Letras: No. 11, expected on"),
        "{seen}"
    );
    let all = [one[0], one[1], ("acao", "ver-todos")];
    let seen = post(address, session, PAGE, &all);
    assert!(seen.contains("The message for 2 issues"), "{seen}");
    for id in [eight, eleven] {
        let sent_again = format!("type=\"hidden\" name=\"fasciculo\" value=\"{id}\"");
        assert!(seen.contains(&sent_again), "{seen}");
    }
    let empty = [one[0], one[1], one[3]];
    assert_status(&post(address, session, PAGE, &empty), 422);
}

#[test]
fn a_claim_goes_by_e_mail_and_then_counts_and_marks_the_issues() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    grant_claims(data.path());
    let (port, mail) = mail_server(false);
    mail_config(data.path(), port);
    let (server, address) = start(data.path());
    let session = sign_in(address, "recebe");
    let vendor = get(address, &session, &format!("{PAGE}?fornecedor=1"));
    assert!(vendor.contains("Claim the ticked issues"), "{vendor}");
    // Nothing ticked: refused before anything goes.
    let none = post(
        address,
        &session,
        PAGE,
        &[("csrf", &csrf(&vendor)), ("fornecedor", "1")],
    );
    assert_status(&none, 422);
    let (eight, eleven) = (ticked_id(&vendor, "No. 8"), ticked_id(&vendor, "No. 11"));
    let token = csrf(&vendor);
    sees_the_message_first(address, &session, &token, [&eight, &eleven]);
    let untouched = "SELECT count(*) FROM serial_issues WHERE claims > 0";
    assert_eq!(count(data.path(), untouched), 0);

    // "Send this message" sends what was shown.
    let claimed = post(
        address,
        &session,
        PAGE,
        &[
            ("csrf", &token),
            ("fornecedor", "1"),
            ("fasciculo", &eight),
            ("fasciculo", &eleven),
            ("acao", "enviar"),
        ],
    );
    assert_status(&claimed, 303);
    let sent = quoted_printable(&mail.join().unwrap());
    for part in [
        "RCPT TO:<rita@agencia.example>",
        "RCPT TO:<pedidos@agencia.example>",
        "To: \"Rita Assinaturas\" <rita@agencia.example>",
        "Cc: Pedidos <pedidos@agencia.example>",
        "Reply-To: aquisicao@example.org",
        "Subject: Claim of serial issues not received",
        "To Agência Fictícia de Periódicos,",
        "Revista Fictícia de Letras: No. 8, expected on",
        "Revista Fictícia de Letras: No. 11, expected on",
    ] {
        assert!(sent.contains(part), "{part} in {sent}");
    }
    assert!(!sent.contains("financeiro@"), "{sent}");
    let after = get(address, &session, location(&claimed));
    assert!(
        after.contains("The claim of 2 issues went by e-mail.")
            && after.contains("<td class=\"claim-count\" data-label=\"Claims\">1</td>"),
        "{after}"
    );
    drop(server);
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM serial_issues
             WHERE status = 'claimed' AND claims = 1 AND claimed_on IS NOT NULL"
        ),
        2
    );
    // The claimed expected issue made the next one, as receiving does.
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM serial_issues WHERE status = 'expected'"
        ),
        1
    );
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM audit_log WHERE kind = 'serial_issues.claim'"
        ),
        1
    );
}

#[test]
fn a_mail_server_that_refuses_records_nothing_and_a_vendor_without_contact_cannot_be_claimed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    grant_claims(data.path());
    let (port, mail) = mail_server(true);
    mail_config(data.path(), port);
    let (server, address) = start(data.path());
    let session = sign_in(address, "recebe");
    let vendor = get(address, &session, &format!("{PAGE}?fornecedor=1"));
    let refused = post(
        address,
        &session,
        PAGE,
        &[
            ("csrf", &csrf(&vendor)),
            ("fornecedor", "1"),
            ("fasciculo", &ticked_id(&vendor, "No. 8")),
        ],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("The mail server did not take the e-mail, so nothing was recorded.")
            && refused.contains(" checked"),
        "{refused}"
    );
    mail.join().unwrap();
    drop(server);
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM serial_issues WHERE claims > 0"
        ),
        0
    );

    // The subscription moves to the vendor without a claims contact.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch("UPDATE subscription_vendors SET vendor_id = 2;")
        .unwrap();
    let (server, address) = start(data.path());
    let session = sign_in(address, "recebe");
    let vendor = get(address, &session, &format!("{PAGE}?fornecedor=2"));
    assert!(
        vendor.contains("No contact of this vendor receives serial claims.")
            && !vendor.contains("Claim the ticked issues"),
        "{vendor}"
    );
    let refused = post(
        address,
        &session,
        PAGE,
        &[
            ("csrf", &csrf(&vendor)),
            ("fornecedor", "2"),
            ("fasciculo", &ticked_id(&vendor, "No. 8")),
        ],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("This vendor has no contact that receives serial claims"),
        "{refused}"
    );
    drop(server);
}

/// The figure `label` of a subscription's page.
fn figure(page: &str, label: &str) -> String {
    page.split(&format!(
        "<dt>{label}</dt><dd><span class=\"subscription-figure\">"
    ))
    .nth(1)
    .and_then(|rest| rest.split("</span>").next())
    .unwrap_or_else(|| panic!("no figure {label}: {page}"))
    .to_owned()
}

#[test]
fn the_subscription_page_counts_what_the_claims_page_lists() {
    let data = tempfile::tempdir().unwrap();
    let id = library(data.path());
    grant_claims(data.path());
    let (_server, address) = start(data.path());
    let path = format!("/equipe/periodicos/assinaturas/{}", id.0);
    let session = sign_in(address, "recebe");
    let claims = get(address, &session, &format!("{PAGE}?fornecedor=1"));
    let listed = claims.matches("<td data-label=\"Number\">").count();
    assert_eq!(listed, 2, "{claims}");
    let page = get(address, &session, &path);
    assert_status(&page, 200);
    assert_eq!(
        figure(&page, "Issues that did not come"),
        listed.to_string()
    );
    assert_eq!(figure(&page, "Issues that came"), "3");
    let line = format!(
        "<span class=\"situation-operation\">{listed} issues to claim</span> <span>From Agência Fictícia de Periódicos.</span> <a class=\"situation-action\" href=\"{PAGE}?fornecedor=1\">Claim issues</a>"
    );
    assert!(page.contains(&line), "{page}");
    // Who may not claim reads the count without the link.
    let editor = sign_in(address, "editor");
    let page = get(address, &editor, &path);
    assert!(page.contains("2 issues to claim"), "{page}");
    assert!(!page.contains(PAGE), "{page}");

    // Without a vendor both pages agree that nothing can be claimed.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute("DELETE FROM subscription_vendors", [])
        .unwrap();
    let claims = get(address, &session, PAGE);
    assert!(claims.contains("No issue is late or missing."), "{claims}");
    let page = get(address, &session, &path);
    assert!(
        page.contains("No vendor: its late issues cannot be claimed.")
            && page.contains("2 issues did not come.")
            && !page.contains("issues to claim"),
        "{page}"
    );

    // Closed, it leaves the work lists, and its page says only that.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE subscriptions SET closed = 1", [])
        .unwrap();
    let page = get(address, &session, &path);
    assert!(
        page.contains("Closed: no issue is expected or claimed until it is reopened.")
            && page.matches("class=\"situation-line").count() == 1,
        "{page}"
    );
}
