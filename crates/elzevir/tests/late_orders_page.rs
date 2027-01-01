// SPDX-License-Identifier: GPL-3.0-or-later
//! The late orders page through the running server
//! (docs/specs/acquisitions/late-orders.md, items 5 to 8).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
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

fn vendor(store: &ElzevirStore, keeper: StaffId, name: &str, days: Option<u16>) -> VendorId {
    let added = Vendors::change(
        store,
        keeper,
        VendorCommand::Add(Vendor {
            name: name.to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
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

/// Two vendors with one late line each, in baskets closed long ago, so they are late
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
    let alfa = vendor(&store, keeper, "Agência Alfa", Some(10));
    let beta = vendor(&store, keeper, "Livraria Beta", None);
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

fn assert_has(page: &str, text: &str) {
    assert!(page.contains(text), "missing {text:?} in {page}");
}

#[test]
fn the_late_list_needs_receiving_and_filters_by_delay_window_and_vendor() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let page = "/equipe/aquisicao/pedidos-atrasados";

    assert_status(&get(address, "", page), 303);
    let reader = sign_in(address, "leitura");
    assert_status(&get(address, &reader, page), 403);
    let hub = get(address, &reader, "/equipe/modulo/aquisicoes");
    assert!(!hub.contains(page), "{hub}");

    let receiver = sign_in(address, "recebimento");
    let hub = get(address, &receiver, "/equipe/modulo/aquisicoes");
    assert_has(&hub, &format!("href=\"{page}\""));
    let listed = get(address, &receiver, page);
    assert_status(&listed, 200);
    let shown = body(&listed);
    assert_has(shown, "Romance fictício");
    assert_has(shown, "Editora Fictícia, 2019");
    assert_has(shown, "9788500000000");
    assert_has(shown, "Atlas fictício");
    assert_has(shown, "2020-01-20");
    assert_has(shown, "20.00 × 3 = 60.00");
    assert_has(shown, "20.00 × 2 = 40.00");
    assert_has(shown, "100.00");
    assert_has(shown, "Cesta 1 (1)");
    assert_has(shown, "Livros 2020");
    assert_has(shown, "Nota interna");
    assert!(
        !shown.contains("data-prevista"),
        "receiving alone changes no date"
    );
    // Alfa's line is expected ten days after closing, Beta's on its closing day.
    let alfa_at = shown.find("Romance fictício").unwrap();
    let beta_at = shown.find("Atlas fictício").unwrap();
    assert!(beta_at < alfa_at, "oldest expected date first");

    // The Acquisitions hub page counts the list's rows as it opens, for those who may
    // open it only (interface §22 item 19).
    let hub = get(address, &receiver, "/equipe/modulo/aquisicoes");
    assert_has(
        body(&hub),
        &format!("<a href=\"{page}\">2 late order lines</a>"),
    );
    let other = get(address, &reader, "/equipe/modulo/aquisicoes");
    assert!(!other.contains("late order line"), "{other}");

    let alfa = id_of(data.path(), "Agência Alfa");
    let only = body(&get(
        address,
        &receiver,
        &format!("{page}?atraso=&de=&ate=&fornecedor={alfa}"),
    ))
    .to_owned();
    assert_has(&only, "Romance fictício");
    assert!(!only.contains("Atlas fictício"), "{only}");
    assert_has(&only, "Livraria Beta");

    let window = body(&get(
        address,
        &receiver,
        &format!("{page}?de=2020-01-15&ate=2020-01-31"),
    ))
    .to_owned();
    assert_has(&window, "Romance fictício");
    assert!(!window.contains("Atlas fictício"), "{window}");

    let none = get(address, &receiver, &format!("{page}?de=2021-01-01"));
    assert_has(body(&none), "Nothing is late.");

    let wrong = get(address, &receiver, &format!("{page}?atraso=abc"));
    assert_status(&wrong, 422);
    assert_has(body(&wrong), "whole number of days from 0 to 999");
    let reversed = get(
        address,
        &receiver,
        &format!("{page}?de=2020-02-01&ate=2020-01-01"),
    );
    assert_status(&reversed, 422);
    assert_has(body(&reversed), "first expected day comes after the last");
}

#[test]
fn staff_who_manage_the_basket_change_the_expected_date() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let page = "/equipe/aquisicao/pedidos-atrasados";
    let action = format!("{page}/data-prevista?atraso=&de=&ate=&fornecedor=");

    let receiver = sign_in(address, "recebimento");
    let refused = post(
        address,
        &receiver,
        &action,
        &[("csrf", "sem-token"), ("linha", "1"), ("versao", "1")],
    );
    assert_status(&refused, 403);

    let buyer = sign_in(address, "compras");
    let listed = get(address, &buyer, page);
    let token = csrf(body(&listed));
    assert_has(body(&listed), "data-prevista");
    let saved = post(
        address,
        &buyer,
        &action,
        &[
            ("csrf", &token),
            ("linha", "1"),
            ("versao", "1"),
            ("data", "2020-03-01"),
        ],
    );
    assert_status(&saved, 303);
    let location = saved
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap();
    assert!(location.contains("salva=1"), "{location}");
    let shown = get(address, &buyer, location);
    assert_has(body(&shown), "The expected date of line 1 was saved.");
    assert_has(body(&shown), "value=\"2020-03-01\"");

    let stale = post(
        address,
        &buyer,
        &action,
        &[
            ("csrf", &token),
            ("linha", "1"),
            ("versao", "1"),
            ("data", ""),
        ],
    );
    assert_status(&stale, 422);
    assert_has(body(&stale), "The line changed since this page was opened.");

    let not_yours = post(
        address,
        &buyer,
        &action,
        &[
            ("csrf", &token),
            ("linha", "2"),
            ("versao", "1"),
            ("data", ""),
        ],
    );
    assert_status(&not_yours, 422);
    assert_has(body(&not_yours), "You may not manage this line");

    let complete = post(
        address,
        &buyer,
        &action,
        &[
            ("csrf", &token),
            ("linha", "3"),
            ("versao", "1"),
            ("data", ""),
        ],
    );
    assert_status(&complete, 422);
    assert_has(body(&complete), "no longer waiting for copies");
}

#[test]
fn the_ticked_lines_export_as_csv() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let page = "/equipe/aquisicao/pedidos-atrasados";
    let alfa = id_of(data.path(), "Agência Alfa");
    let reader = sign_in(address, "leitura");
    let receiver = sign_in(address, "recebimento");

    let listed = get(address, &receiver, page);
    assert!(
        !body(&listed).contains("todas=1"),
        "tick all needs a vendor"
    );
    let chosen = get(address, &receiver, &format!("{page}?fornecedor={alfa}"));
    let tick_all = format!("{page}?atraso=&#38;de=&#38;ate=&#38;fornecedor={alfa}&#38;todas=1");
    assert_has(body(&chosen), &tick_all);
    let ticked = get(address, &receiver, &tick_all.replace("&#38;", "&"));
    assert_has(
        body(&ticked),
        "value=\"1\" form=\"late-orders-export\" checked",
    );
    let token = csrf(body(&listed));
    let action = format!("{page}/csv?atraso=&de=&ate=&fornecedor=");

    assert_status(&post(address, &reader, &action, &[("csrf", &token)]), 403);
    let none = post(address, &receiver, &action, &[("csrf", &token)]);
    assert_status(&none, 422);
    assert_has(body(&none), "Tick at least one line to export.");

    let exported = post(
        address,
        &receiver,
        &action,
        &[
            ("csrf", &token),
            ("linha", "2"),
            ("linha", "1"),
            ("linha", "3"),
        ],
    );
    assert_status(&exported, 200);
    assert_has(&exported, "attachment; filename=\"late-orders.csv\"");
    let rows: Vec<&str> = body(&exported).lines().collect();
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert_eq!(
        rows[0],
        "\u{feff}Order date,Estimated delivery date,Vendor,Information,Total cost,Basket,\
         Claims count,Claimed date,Internal note,Vendor note,ISBN"
    );
    let beta = id_of(data.path(), "Livraria Beta");
    assert!(rows[1].starts_with("2020-01-10 ("), "{}", rows[1]);
    assert!(
        rows[1].ends_with(&format!(
            "2020-01-10,Livraria Beta ({beta}),Atlas fictício,\
             20.00 x 2 = 40.00 (Livros),Cesta 2 (2),0,,Nota interna,,"
        )),
        "{}",
        rows[1]
    );
    assert!(
        rows[2].ends_with(&format!(
            "2020-01-20,Agência Alfa ({alfa}),\
             Romance fictício Published by: Editora Fictícia.,\
             20.00 x 3 = 60.00 (Livros),Cesta 1 (1),0,,Nota interna,,9788500000000"
        )),
        "{}",
        rows[2]
    );
    assert_eq!(
        rows[3], ",,Total orders in late,2",
        "the received line is left out"
    );
}

fn id_of(data: &Path, name: &str) -> String {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT id FROM vendors WHERE name = ?1", [name], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap()
        .to_string()
}
