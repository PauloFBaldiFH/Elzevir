// SPDX-License-Identifier: GPL-3.0-or-later
//! Claims of late order lines through the running server
//! (docs/specs/acquisitions/late-orders.md, items 10 to 14).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::{Contact, Vendor};
use elzevir_domain::catalog::IdentifierKind;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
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

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = submit(
        store,
        WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: std::iter::once(Permission::StaffInterface)
                .chain(permissions.iter().copied())
                .collect(),
        }),
    );
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected an account, got {created:?}")
    };
    id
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

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").unwrap().1
}

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    request(address, "GET", path, session, "")
}

fn vendor(
    store: &ElzevirStore,
    keeper: StaffId,
    (name, days): (&str, Option<u16>),
    contacts: Vec<Contact>,
) -> VendorId {
    let added = Vendors::change(
        store,
        keeper,
        VendorCommand::Add(Vendor {
            name: name.to_owned(),
            active: true,
            notes: String::new(),
            contacts,
            purchasing: Purchasing {
                delivery_days: days,
                ..Purchasing::new_vendor()
            },
        }),
    )
    .unwrap();
    let VendorOutput::Saved { id, .. } = added else {
        panic!("expected a vendor, got {added:?}")
    };
    id
}

/// Two vendors with one late line each, Alfa with two contacts for claims (Bruno the
/// primary one) and Beta with none, in baskets closed long ago, so they are late
/// whatever day the server reads: Alfa's line (1) in a basket the buyer created, Beta's
/// (2) in a basket nobody manages; and a line received in full (3), which waits for
/// nothing.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(&store, "fornecedores", &[Permission::Vendors]);
    account(&store, "leitura", &[]);
    account(&store, "recebimento", &[Permission::ReceiveOrders]);
    let buyer = account(
        &store,
        "compras",
        &[Permission::ReceiveOrders, Permission::Orders],
    );
    let claims = |name: &str, email: &str, primary: bool| Contact {
        name: name.to_owned(),
        email: email.to_owned(),
        acquisitions_claims: true,
        acquisitions_primary: primary,
        ..Contact::default()
    };
    let alfa = vendor(
        &store,
        keeper,
        ("Agência Alfa", Some(10)),
        vec![
            claims("Ana", "ana@example.org", false),
            claims("Bruno", "bruno@example.org", true),
        ],
    );
    let beta = vendor(&store, keeper, ("Livraria Beta", None), Vec::new());
    store.shutdown().unwrap();
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
             INSERT INTO works (id, title) VALUES (1, 'Romance fictício'), (2, 'Atlas fictício');
             INSERT INTO instances (id, work_id, title, publisher, date)
                 VALUES (10, 1, 'Romance fictício', 'Editora Fictícia', '2019'),
                        (20, 2, 'Atlas fictício', NULL, NULL);
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2020', '2020-01-01', '2020-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone');",
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO instance_identifiers (instance_id, kind, value, position)
             VALUES (10, ?1, '9788500000000', 0)",
            [i64::from(IdentifierKind::Isbn.code())],
        )
        .unwrap();
    for (id, vendor, creator) in [(1, alfa, Some(buyer.0)), (2, beta, None)] {
        connection
            .execute(
                "INSERT INTO baskets (id, vendor_id, name, creator_id, created_on, closed_on)
                 VALUES (?1, ?2, ?3, ?4, '2020-01-02', '2020-01-10')",
                rusqlite::params![id, vendor.0, format!("Cesta {id}"), creator],
            )
            .unwrap();
    }
    for (id, basket, instance, status, received) in [
        (1, 1, 10, "ordered", 0),
        (2, 2, 20, "partial", 1),
        (3, 1, 20, "complete", 3),
    ] {
        connection
            .execute(
                "INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity,
                     received, rate, list_includes_tax, list_price, discount, tax_rate, retail,
                     replacement, estimated, unit, retail_tax_included, retail_tax_excluded,
                     estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                     unit_tax_excluded, tax_value, status, created_on, note)
                 VALUES (?1, ?2, ?3, 1, 3, ?4, 100000, 1, 20000000, 0, 0, 20000000,
                     20000000, 20000000, 20000000, 20000000, 20000000, 20000000, 20000000,
                     20000000, 20000000, 0, ?5, '2020-01-02', 'Nota interna')",
                rusqlite::params![id, basket, instance, received, status],
            )
            .unwrap();
    }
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

fn assert_has(page: &str, text: &str) {
    assert!(page.contains(text), "missing {text:?} in {page}");
}

/// Points the server at a mail server on `port`, with the acquisitions' own sender.
fn mail_config(data: &Path, port: u16) {
    std::fs::write(
        data.join("elzevir.toml"),
        format!(
            "[notices.email]\nfrom = \"biblioteca@example.org\"\nhost = \"127.0.0.1\"\n\
             port = {port}\nsecurity = \"none\"\n\
             [acquisitions]\norders_from = \"Compras <compras@example.org>\"\n\
             orders_reply_to = \"aquisicao@example.org\"\n"
        ),
    )
    .unwrap();
}

fn count(data: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

const PAGE: &str = "/equipe/aquisicao/pedidos-atrasados";

fn claim(address: SocketAddr, session: &str, lines: &[&str]) -> String {
    let page = get(address, session, PAGE);
    let token = csrf(body(&page));
    let mut fields = vec![("csrf", token.as_str())];
    fields.extend(lines.iter().map(|line| ("linha", *line)));
    post(
        address,
        session,
        &format!("{PAGE}/reclamar?atraso=&de=&ate=&fornecedor="),
        &fields,
    )
}

#[test]
fn without_a_mail_server_the_page_says_claims_cannot_go() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebimento");
    let page = get(address, &receiver, PAGE);
    assert_has(
        body(&page),
        "Claims cannot be sent: the server has no e-mail set up.",
    );
    assert!(!body(&page).contains("/reclamar"), "no claim button");
    assert_status(&claim(address, &receiver, &["1"]), 404);
}

#[test]
fn a_claim_goes_by_e_mail_to_the_vendor_and_then_is_recorded() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (port, mail) = mail_server(false);
    mail_config(data.path(), port);
    let (_server, address) = start(data.path());
    let reader = sign_in(address, "leitura");
    let action = format!("{PAGE}/reclamar");
    let forbidden = post(address, &reader, &action, &[("csrf", "x"), ("linha", "1")]);
    assert_status(&forbidden, 403);
    let receiver = sign_in(address, "recebimento");
    let page = get(address, &receiver, PAGE);
    assert_has(body(&page), "/equipe/aquisicao/pedidos-atrasados/reclamar?");

    let sent = claim(address, &receiver, &["1"]);
    assert_status(&sent, 200);
    assert_has(
        body(&sent),
        "Claim sent to bruno@example.org: 1 lines claimed.",
    );
    let message = quoted_printable(&mail.join().unwrap());
    assert!(message.contains("<bruno@example.org>"), "{message}");
    assert!(message.contains("<ana@example.org>"), "{message}");
    assert!(message.contains("Cc: Ana <ana@example.org>"), "{message}");
    assert!(
        message.contains("Compras <compras@example.org>"),
        "{message}"
    );
    assert!(
        message.contains("Reply-To: aquisicao@example.org"),
        "{message}"
    );
    assert!(message.contains("Subject: Item not received"), "{message}");
    assert!(message.contains("To Agência Alfa,"), "{message}");
    assert!(
        message.contains(
            "Romance fictício (ISBN 9788500000000): basket Cesta 1, closed on 2020-01-10; \
             3 of 3 copies not received; 20.00 each."
        ),
        "{message}"
    );
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM order_line_claims WHERE line_id = 1"
        ),
        1
    );
    assert_eq!(
        count(
            data.path(),
            "SELECT count(*) FROM audit_log WHERE kind = 'acquisitions.claim_order_lines'"
        ),
        1
    );
    // The list counts the claim, and the line's own page shows it with its day.
    assert_has(
        body(&sent),
        "<td class=\"claim-count\" data-label=\"Claims\">1</td>",
    );
    let buyer = sign_in(address, "compras");
    let line = get(address, &buyer, "/equipe/aquisicao/linhas/1");
    assert_status(&line, 200);
    assert_has(body(&line), "Claims");
    assert_has(body(&line), "1: 20");
    let other = get(address, &buyer, "/equipe/aquisicao/linhas/2");
    assert!(
        !body(&other).contains("1: 20"),
        "a line without claims shows none"
    );
}

#[test]
fn a_refused_claim_records_nothing_and_keeps_the_ticks() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (port, mail) = mail_server(true);
    mail_config(data.path(), port);
    let (_server, address) = start(data.path());
    let receiver = sign_in(address, "recebimento");

    let other = claim(address, &receiver, &["1", "2"]);
    assert_status(&other, 422);
    assert_has(
        body(&other),
        "A line of the claim is in a basket of another vendor.",
    );
    assert_has(
        body(&other),
        "value=\"1\" form=\"late-orders-export\" checked",
    );
    assert_has(
        body(&other),
        "value=\"2\" form=\"late-orders-export\" checked",
    );
    let silent = claim(address, &receiver, &["2"]);
    assert_status(&silent, 422);
    assert_has(
        body(&silent),
        "The vendor has no contact for acquisitions claims",
    );
    let complete = claim(address, &receiver, &["3"]);
    assert_status(&complete, 422);
    let none = claim(address, &receiver, &[]);
    assert_status(&none, 422);

    let failed = claim(address, &receiver, &["1"]);
    assert_status(&failed, 422);
    assert_has(body(&failed), "The claim was not sent");
    drop(mail.join());
    assert_eq!(
        count(data.path(), "SELECT count(*) FROM order_line_claims"),
        0
    );
}
