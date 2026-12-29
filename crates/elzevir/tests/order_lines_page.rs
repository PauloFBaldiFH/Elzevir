// SPDX-License-Identifier: GPL-3.0-or-later
//! The order line pages through the running server (docs/specs/acquisitions/orders.md,
//! items 10, 11, 13, 16 and 24).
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

use elzevir_app::baskets::{BasketCommand, BasketHeader, BasketId, BasketOutput, Baskets};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, WorkChange};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::subscriptions::{
    HistorySettings, SubscriptionCommand, SubscriptionDraft, SubscriptionOutput, Subscriptions,
};
use elzevir_app::vendors::{VendorCommand, VendorOutput, Vendors};
use elzevir_domain::acquisitions::amount::DecimalMark;
use elzevir_domain::acquisitions::basket::{BasketDraft, ItemsMade};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_domain::catalog::{BranchId, InstanceId, MatchRule};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

mod fund_in_view;
mod index_ready;
mod order_line_from_source;
mod order_on_the_way;
mod order_sheet_back;
mod purchase_documents;
mod sru_stand_in;
mod subscription_figures;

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
            // A stand-in source is local: no proxy between the two.
            .env("NO_PROXY", "127.0.0.1")
            .env("no_proxy", "127.0.0.1")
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
            index_ready::wait(&path);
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

fn account(store: &ElzevirStore, login: &str, permission: Permission) -> StaffId {
    let created = submit(
        store,
        WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, permission].into(),
        }),
    );
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected an account, got {created:?}")
    };
    id
}

/// Staff with `orders` (the buyer and a colleague) and a cataloguer; a record; the real
/// and the US dollar at 5; a fund in an open budget and one in a locked budget; a vendor
/// that lists in dollars without tax, with a 10% discount and a 5% tax rate; and the
/// buyer's basket.
fn library(data: &Path) -> (BasketId, InstanceId) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(&store, "fornecedores", Permission::Vendors);
    let buyer = account(&store, "compras", Permission::Orders);
    account(&store, "colega", Permission::Orders);
    account(&store, "cat", Permission::Cataloguing);
    account(&store, "orcamento", Permission::Budgets);
    let record = new_record(
        vec![WorkChange::Title("Romance Fictício das Marés".to_owned())],
        Vec::new(),
    )
    .unwrap();
    let instance = match submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
    ) {
        WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => instance,
        other => panic!("a new record answers with its Instance, got {other:?}"),
    };
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active'),
                 ('USD', 'US$', 1, 0, 500000, 'offered');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0),
                        (2, 'Livros 2026', '2026-01-01', '2026-12-31', 1, 1);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 1000000000, 'anyone'),
                        (3, 2, 'ANT', 'ant', 'Antigo', 0, 'anyone');",
        )
        .unwrap();
    let purchasing = Purchasing {
        list_currency: Some(CurrencyCode::parse("USD").unwrap()),
        list_includes_tax: false,
        discount: Discount::parse("10", DecimalMark::Point).unwrap(),
        tax_rate: TaxRate::parse("5", DecimalMark::Point).unwrap(),
        ..Purchasing::new_vendor()
    };
    let added = Vendors::change(
        &store,
        keeper,
        VendorCommand::Add(Vendor {
            name: "Livraria Fictícia".to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
            purchasing,
        }),
    )
    .unwrap();
    let VendorOutput::Saved { id: vendor, .. } = added else {
        panic!("expected a vendor, got {added:?}")
    };
    let saved = store
        .change_baskets(
            buyer,
            BasketCommand::Add {
                send: None,
                vendor,
                header: BasketHeader {
                    basket: BasketDraft {
                        name: "Livros 2027".to_owned(),
                        // Items come on receiving here; a_line_makes_its_items_on_order
                        // takes the library's default, on ordering.
                        items_made: Some(ItemsMade::Receiving),
                        ..BasketDraft::default()
                    },
                    contract: None,
                },
                today: jiff::civil::date(2027, 3, 10),
            },
        )
        .unwrap();
    let BasketOutput::Saved { id: basket, .. } = saved else {
        panic!("expected a basket, got {saved:?}")
    };
    store.shutdown().unwrap();
    (basket, instance)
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

/// The `Location:` of a redirect.
fn location(response: &str) -> String {
    response
        .lines()
        .find(|line| line.to_ascii_lowercase().starts_with("location: "))
        .and_then(|line| line.split_once(": "))
        .unwrap()
        .1
        .trim()
        .to_owned()
}

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").unwrap().1
}

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    request(address, "GET", path, session, "")
}

#[test]
fn lines_are_found_added_changed_and_removed() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let basket_page = format!("/equipe/aquisicao/cestas/{}", basket.0);
    let new_line = format!("{basket_page}/linhas/nova");

    // The basket offers a line to its manager and lists none yet.
    let empty = get(address, &buyer, &basket_page);
    assert_status(&empty, 200);
    assert!(body(&empty).contains(&format!("href=\"{new_line}\"")));
    assert!(body(&empty).contains("No lines yet."));

    record_is_found(address, &buyer, &new_line, instance);
    let line = line_is_added(address, &buyer, &new_line, instance);
    line_is_changed(address, &buyer, &line);
    budget_counts_the_line(address, &line);
    others_only_see(address, &line, &basket_page);
    line_is_removed(address, &buyer, &line, &basket_page);
}

#[test]
fn a_line_brings_a_typed_record() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);

    // The search offers a typed record; its form has the record's fields and the
    // vendor's terms.
    record_is_found(address, &buyer, &new_line, instance);
    let pick = get(address, &buyer, &format!("{new_line}?busca=atlas"));
    assert!(
        body(&pick).contains(&format!("href=\"{new_line}?novo=1\"")),
        "{pick}"
    );
    let form = get(address, &buyer, &format!("{new_line}?novo=1"));
    assert_status(&form, 200);
    let page = body(&form);
    for fact in [
        "New line with a new record",
        "name=\"novo\" value=\"1\"",
        "name=\"title\"",
        "name=\"ean\"",
        "name=\"edition\"",
        "name=\"format\"",
        "name=\"discount\" value=\"10\"",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    let token = csrf(page);
    let send = |title: &str, isbn: &str, fund: &str, confirmed: bool| {
        let mut fields = vec![
            ("csrf", token.as_str()),
            ("novo", "1"),
            ("title", title),
            ("author", ""),
            ("isbn", isbn),
            ("publisher", "Editora Fictícia"),
            ("year", "2027"),
            ("format", "text"),
            ("fund", fund),
            ("currency", "BRL"),
            ("quantity", "1"),
            ("list_price", "40"),
        ];
        if confirmed {
            fields.push(("confirmed", "1"));
        }
        post(address, &buyer, &new_line, &fields)
    };
    let instances = || -> i64 {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .query_row("SELECT count(*) FROM instances", [], |row| row.get(0))
            .unwrap()
    };
    let before = instances();

    // Refusals keep what was typed and store nothing.
    let untitled = send(" ", "", "1", false);
    assert_status(&untitled, 422);
    assert!(body(&untitled).contains("The title cannot be empty."));
    let bad_isbn = send("Atlas Inédito", "978-85-359-0277-0", "1", false);
    assert_status(&bad_isbn, 422);
    assert!(
        body(&bad_isbn).contains("This ISBN is not valid"),
        "{bad_isbn}"
    );
    assert!(body(&bad_isbn).contains("value=\"Atlas Inédito\""));
    let locked = send("Atlas Inédito", "", "3", true);
    assert_status(&locked, 422);
    assert!(body(&locked).contains("is not active or is locked"));
    assert_eq!(instances(), before);

    // A title the catalog has is a probable duplicate: the stored record is offered,
    // and "Create anyway" stores the typed one with the line.
    let repeated = send("Romance Fictício das Marés", "", "1", false);
    assert_status(&repeated, 200);
    let page = body(&repeated);
    assert!(
        page.contains("This may already be in the catalog"),
        "{page}"
    );
    assert!(
        page.contains(&format!("href=\"{new_line}?registro={}\"", instance.0)),
        "{page}"
    );
    assert!(page.contains("name=\"confirmed\" value=\"1\""), "{page}");
    assert_eq!(instances(), before);
    let saved = send("Romance Fictício das Marés", "", "1", true);
    assert_status(&saved, 303);
    let line = location(&saved);
    assert_eq!(instances(), before + 1);
    let shown = get(address, &buyer, &line);
    assert!(
        body(&shown).contains("Romance Fictício das Marés"),
        "{shown}"
    );
    assert!(body(&shown).contains("40.00 BRL"), "{shown}");
}

#[test]
fn a_line_orders_an_accepted_suggestion() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO suggestions (id, title, author, quantity, instance_id, status,
                 suggested_on)
                 VALUES (5, 'Romance Fictício das Marés', 'Souza, Bia Fictícia', 3, {}, 'accepted',
                         '2027-03-01'),
                        (6, 'Guia Fictício do Litoral', NULL, NULL, NULL, 'accepted', '2027-03-02'),
                        (7, 'Pedido Recusado', NULL, NULL, NULL, 'rejected', '2027-03-03');
             INSERT INTO suggestion_costs (suggestion_id, fund_id, price, currency, total)
                 VALUES (5, 1, 12500000, 'USD', 187500000);",
            instance.0
        ))
        .unwrap();
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);

    // The search lists the accepted suggestions only.
    let pick = get(address, &buyer, &new_line);
    let page = body(&pick);
    assert!(page.contains("Accepted suggestions"), "{page}");
    assert!(
        page.contains(&format!("href=\"{new_line}?sugestao=5\"")),
        "{page}"
    );
    assert!(page.contains("Souza, Bia Fictícia · 3 copies"), "{page}");
    assert!(page.contains("Guia Fictício do Litoral"), "{page}");
    assert!(!page.contains("Pedido Recusado"), "{page}");

    // A rejected one leads back to the search; one without a record is typed.
    let rejected = get(address, &buyer, &format!("{new_line}?sugestao=7"));
    assert_status(&rejected, 303);
    let typed = get(address, &buyer, &format!("{new_line}?sugestao=6"));
    assert!(
        body(&typed).contains("name=\"title\" value=\"Guia Fictício do Litoral\""),
        "{typed}"
    );
    assert!(body(&typed).contains("name=\"suggestion\" value=\"6\""));

    // One with a record starts from its fund, price, currency and copies.
    let form = get(address, &buyer, &format!("{new_line}?sugestao=5"));
    assert_status(&form, 200);
    let page = body(&form);
    for fact in [
        "This line orders the suggestion “Romance Fictício das Marés”",
        "name=\"suggestion\" value=\"5\"",
        &format!("name=\"record\" value=\"{}\"", instance.0),
        "name=\"quantity\" value=\"3\"",
        "name=\"list_price\" value=\"12.50\"",
        "value=\"USD\" selected",
        "value=\"1\" selected",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    let token = csrf(page);
    let record = instance.0.to_string();
    let saved = post(
        address,
        &buyer,
        &new_line,
        &[
            ("csrf", &token),
            ("record", &record),
            ("suggestion", "5"),
            ("fund", "1"),
            ("currency", "USD"),
            ("quantity", "3"),
            ("list_price", "12.50"),
        ],
    );
    assert_status(&saved, 303);
    let status: String = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT status FROM suggestions WHERE id = 5", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(status, "ordered");
    // Ordered, it is no longer offered.
    let pick = get(address, &buyer, &new_line);
    assert!(!body(&pick).contains("?sugestao=5"), "{pick}");
}

/// The search finds the record once the indexer caught up.
fn record_is_found(address: SocketAddr, buyer: &str, new_line: &str, instance: InstanceId) {
    let deadline = Instant::now() + Duration::from_mins(1);
    let found = loop {
        let page = get(address, buyer, &format!("{new_line}?busca=mar%C3%A9s"));
        if page.contains("Romance Fictício das Marés") || Instant::now() > deadline {
            break page;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_status(&found, 200);
    assert!(
        body(&found).contains(&format!("href=\"{new_line}?registro={}\"", instance.0)),
        "{found}"
    );
    let none = get(address, buyer, &format!("{new_line}?busca=atlas"));
    assert!(body(&none).contains("No record matches"), "{none}");
    assert_status(
        &get(address, buyer, &format!("{new_line}?registro=999")),
        404,
    );
}

/// The form starts from the vendor's terms; a bad field and a locked fund are refused
/// and named; then the line is saved with Koha's prices. Returns its page.
fn line_is_added(address: SocketAddr, buyer: &str, new_line: &str, instance: InstanceId) -> String {
    let form = get(
        address,
        buyer,
        &format!("{new_line}?registro={}", instance.0),
    );
    assert_status(&form, 200);
    let page = body(&form);
    assert!(page.contains("Romance Fictício das Marés"), "{page}");
    assert!(page.contains("name=\"discount\" value=\"10\""), "{page}");
    assert!(page.contains("name=\"tax_rate\" value=\"5\""), "{page}");
    assert!(page.contains("value=\"USD\" selected"), "{page}");
    assert!(page.contains("LIV – Livros"), "{page}");
    assert!(
        !page.contains("ANT – Antigo"),
        "the locked budget's fund: {page}"
    );
    let token = csrf(page);
    let record = instance.0.to_string();
    let fields = |fund: &'static str, price: &'static str| {
        vec![
            ("csrf", token.clone()),
            ("record", record.clone()),
            ("fund", fund.to_owned()),
            ("currency", "USD".to_owned()),
            ("quantity", "2".to_owned()),
            ("list_price", price.to_owned()),
            ("discount", "10".to_owned()),
            ("tax_rate", "5".to_owned()),
            ("note", "Para a sala infantil".to_owned()),
        ]
    };
    let send = |fields: Vec<(&str, String)>| {
        let pairs: Vec<(&str, &str)> = fields
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        post(address, buyer, new_line, &pairs)
    };
    let bad_price = send(fields("1", "vinte"));
    assert_status(&bad_price, 422);
    assert!(body(&bad_price).contains("Type the price as a number"));
    assert!(body(&bad_price).contains("Para a sala infantil"));
    let locked = send(fields("3", "20"));
    assert_status(&locked, 422);
    assert!(
        body(&locked).contains("is not active or is locked"),
        "{locked}"
    );

    let saved = send(fields("1", "20"));
    assert_status(&saved, 303);
    let line = location(&saved);
    assert!(line.ends_with("?salvo=1"), "{line}");
    let shown = get(address, buyer, &line);
    let page = body(&shown);
    // 20 US$ at 5 is 100.00; less 10% is 90.00 without tax, 94.50 with 5%; the tax on
    // two copies is 9.00.
    for fact in [
        "The line was saved.",
        "USD at 5",
        "100.00 BRL",
        "94.50 BRL",
        "90.00 BRL",
        "9.00 BRL",
        "LIV",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    line.split('?').next().unwrap().to_owned()
}

/// A change prices the line again; a stale form is refused.
fn line_is_changed(address: SocketAddr, buyer: &str, line: &str) {
    let shown = get(address, buyer, line);
    let token = csrf(body(&shown));
    let change = |version: &str, quantity: &str| {
        post(
            address,
            buyer,
            line,
            &[
                ("csrf", &token),
                ("row_version", version),
                ("fund", "1"),
                ("currency", "BRL"),
                ("quantity", quantity),
                ("list_price", "50"),
                ("discount", ""),
                ("tax_rate", ""),
                ("uncertain", "1"),
            ],
        )
    };
    let too_many = change("1", "1001");
    assert_status(&too_many, 422);
    assert!(body(&too_many).contains("1 to 1,000 copies"));
    assert_status(&change("1", "3"), 303);
    let page = get(address, buyer, line);
    assert!(body(&page).contains("50.00 BRL"), "{page}");
    assert!(body(&page).contains("uncertain"), "{page}");
    let stale = change("1", "4");
    assert_status(&stale, 422);
    assert!(body(&stale).contains("someone changed this line after you opened it"));
    // What was typed stays, over the line as it is now: saving again puts it in place.
    for kept in [
        "name=\"quantity\" value=\"4\"",
        "name=\"row_version\" value=\"2\"",
    ] {
        assert!(body(&stale).contains(kept), "{kept}: {stale}");
    }
}

/// The budget's page counts the line as ordered by its fund and links to it, and what
/// the fund has left (budgets.md, items 14, 17 and 20).
fn budget_counts_the_line(address: SocketAddr, line: &str) {
    let keeper = sign_in(address, "orcamento");
    let shown = get(address, &keeper, "/equipe/aquisicao/orcamentos/1");
    assert_status(&shown, 200);
    let page = body(&shown);
    // Three copies at 50.00 without tax: 150.00 ordered, nothing spent.
    for fact in [
        "Use of the funds",
        ">150.00<",
        ">850.00<",
        "1 entry",
        &format!("href=\"{line}\""),
        "Romance Fictício das Marés",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    assert!(!page.contains("Uses more than"), "{page}");
}

/// A colleague who does not manage the basket sees the line without its form; staff
/// without an order permission are refused.
fn others_only_see(address: SocketAddr, line: &str, basket_page: &str) {
    let colleague = sign_in(address, "colega");
    let seen = get(address, &colleague, line);
    assert_status(&seen, 200);
    assert!(!body(&seen).contains("name=\"row_version\""), "{seen}");
    assert!(body(&seen).contains("Only staff who manage the basket"));
    let basket = get(address, &colleague, basket_page);
    assert!(!body(&basket).contains("/linhas/nova"), "{basket}");
    assert_status(
        &get(address, &colleague, &format!("{basket_page}/linhas/nova")),
        303,
    );
    let cataloguer = sign_in(address, "cat");
    assert_status(&get(address, &cataloguer, line), 403);
    assert_status(
        &get(
            address,
            &sign_in(address, "compras"),
            "/equipe/aquisicao/linhas/999",
        ),
        404,
    );
}

/// The basket lists the line; removing it empties the basket again.
fn line_is_removed(address: SocketAddr, buyer: &str, line: &str, basket_page: &str) {
    let listed = get(address, buyer, basket_page);
    let page = body(&listed);
    assert!(page.contains(&format!("href=\"{line}\"")), "{page}");
    assert!(page.contains("Romance Fictício das Marés"), "{page}");
    // Three copies at 50.00 without tax: the line's total and the basket's.
    assert!(page.contains("Totals in BRL"), "{page}");
    assert!(page.contains("Tax rate 0%"), "{page}");
    assert_eq!(page.matches(">150.00<").count(), 5, "{page}");
    let token = csrf(body(&get(address, buyer, line)));
    let removed = post(
        address,
        buyer,
        &format!("{line}/remover"),
        &[("csrf", &token), ("row_version", "2")],
    );
    assert_status(&removed, 303);
    let after = get(address, buyer, &location(&removed));
    assert!(body(&after).contains("The line was removed."), "{after}");
    assert!(body(&after).contains("No lines yet."), "{after}");
    assert!(!body(&after).contains("Totals in"), "{after}");
    assert_status(&get(address, buyer, line), 404);
}

/// A line that takes its fund past a limit asks first; "Save anyway" saves it
/// (orders.md, item 17).
#[test]
fn a_line_shares_its_copies_out_among_three_branches() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let base = || rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    base()
        .execute_batch(
            "INSERT OR IGNORE INTO branches (id, name)
                 VALUES (1, 'Central'), (2, 'Anexo'), (3, 'Zona Sul');",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let form = get(
        address,
        &buyer,
        &format!("{new_line}?registro={}", instance.0),
    );
    assert_status(&form, 200);
    let page = body(&form);
    assert!(page.contains("Copies for each branch"), "{page}");
    assert!(page.contains("name=\"branch_copies_3\""), "{page}");
    let token = csrf(page);
    let instance = instance.0.to_string();
    let send = |to: &str, shares: [&str; 3]| {
        let fields = [
            ("csrf", token.as_str()),
            ("record", &instance),
            ("fund", "1"),
            ("currency", "BRL"),
            ("quantity", "4"),
            ("list_price", "40"),
            ("branch_copies_1", shares[0]),
            ("branch_copies_2", shares[1]),
            ("branch_copies_3", shares[2]),
        ];
        post(address, &buyer, to, &fields)
    };
    // More copies than were ordered, and a branch's copies that are no number.
    let too_many = send(&new_line, ["2", "2", "1"]);
    assert_status(&too_many, 422);
    assert!(
        body(&too_many).contains("The branches got more copies than there are"),
        "{too_many}"
    );
    assert!(body(&too_many).contains("aria-invalid=\"true\""));
    let no_number = send(&new_line, ["x", "", ""]);
    assert_status(&no_number, 422);
    assert!(body(&no_number).contains("The copies of a branch must be a whole number"));

    let saved = send(&new_line, ["2", "", "1"]);
    assert_status(&saved, 303);
    let line = location(&saved);
    let shown = get(address, &buyer, &line);
    for fact in ["Central: 2", "Zona Sul: 1", "to be decided: 1"] {
        assert!(body(&shown).contains(fact), "{fact}: {shown}");
    }
    assert!(!body(&shown).contains("Anexo: "), "{shown}");
    let shares: Vec<(i64, i64)> = base()
        .prepare("SELECT branch_id, copies FROM order_line_branches ORDER BY branch_id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(shares, [(1, 2), (3, 1)]);
}

#[test]
fn a_line_past_its_fund_s_limits_asks_first() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE funds SET allocated = 100000000, warn_amount = 50000000 WHERE id = 1",
            [],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    let form = get(
        address,
        &buyer,
        &format!("{new_line}?registro={}", instance.0),
    );
    let token = csrf(body(&form));
    let record = instance.0.to_string();
    let send = |price: &str, confirmed: bool| {
        let mut fields = vec![
            ("csrf", token.as_str()),
            ("record", record.as_str()),
            ("fund", "1"),
            ("currency", "BRL"),
            ("quantity", "1"),
            ("list_price", price),
            ("discount", ""),
            ("tax_rate", ""),
        ];
        if confirmed {
            fields.push(("fund_confirmed", "1"));
        }
        post(address, &buyer, &new_line, &fields)
    };
    let lines = || -> i64 {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .query_row("SELECT count(*) FROM order_lines", [], |row| row.get(0))
            .unwrap()
    };

    // 80.00 fits in what is left, but passes the warning amount.
    let warned = send("80", false);
    assert_status(&warned, 200);
    let page = body(&warned);
    for fact in [
        "takes its fund past its limits",
        "The fund&#39;s warnings",
        "the fund passes its warning amount of 50.00.",
        "name=\"fund_confirmed\"",
        "Save anyway",
        "name=\"list_price\" value=\"80\"",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    assert_eq!(lines(), 0);
    assert_status(&send("80", true), 303);
    assert_eq!(lines(), 1);

    // 30.00 is more than the 20.00 left: that warning alone.
    let over = send("30", false);
    assert_status(&over, 200);
    let page = body(&over);
    assert!(
        page.contains("This line costs more than the fund has left (20.00)."),
        "{page}"
    );
    assert!(!page.contains("warning amount"), "{page}");
    assert_eq!(lines(), 1);
}

#[test]
fn studio_counts_each_visible_funds_direct_orders_and_rechecks_grants() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_permissions SELECT id,'report_studio' FROM staff_accounts WHERE login IN ('cat','orcamento');
         INSERT INTO staff_permissions SELECT id,'report_export' FROM staff_accounts WHERE login='orcamento';
         INSERT INTO funds(id,budget_id,code,code_key,name,allocated,access,parent_id)
         VALUES(4,1,'SUB','sub','Child',0,'anyone',1),(5,1,'HID','hid','Hidden',0,'owner_users',NULL);"
    ).unwrap();
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let add = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    for _ in 0..2 {
        line_is_added(address, &buyer, &add, instance);
    }
    let path = "/equipe/relatorios/estudio/pedidos-por-fundo";
    let user = sign_in(address, "orcamento");
    let cataloguer = sign_in(address, "cat");
    let templates = "/equipe/relatorios/estudio/modelos";
    assert!(!get(address, &cataloguer, templates).contains(path));
    assert_status(&get(address, &cataloguer, path), 403);
    assert!(get(address, &user, templates).contains(path));
    let page = get(address, &user, path);
    assert_status(&page, 200);
    let token = csrf(&page);
    let run = |budget: &str, prefix: &str, format: &str| {
        post(
            address,
            &user,
            path,
            &[
                ("csrf", &token),
                ("budget", budget),
                ("prefix", prefix),
                ("format", format),
            ],
        )
    };
    let export = || run("1", "", "csv");
    let csv = export();
    assert_status(&csv, 200);
    assert!(
        csv.contains("cache-control: no-store") && csv.contains("relatorio-pedidos-por-fundo.csv")
    );
    // Both lines order two copies at 94.50 with tax.
    assert!(
        csv.ends_with("LIV,Livros,378.00\r\nSUB,Child,0.00\r\nTotal,,378.00\r\n"),
        "{csv}"
    );
    assert!(!csv.contains("Hidden") && !csv.contains("Romance") && !csv.contains("Antigo"));
    assert!(get(address, &user, "/equipe/aquisicao/orcamentos/1").contains(">378.00<"));
    assert!(run("1", "", "html").contains("<td>Livros</td><td>378.00</td>"));
    assert_status(&run("999", "", "html"), 404);
    assert_status(
        &post(
            address,
            &user,
            path,
            &[("csrf", "bad"), ("budget", "1"), ("format", "csv")],
        ),
        403,
    );
    db.execute("UPDATE order_lines SET fund_id=4 WHERE id=1", [])
        .unwrap();
    assert!(export().ends_with("LIV,Livros,189.00\r\nSUB,Child,189.00\r\nTotal,,378.00\r\n"));
    assert!(run("1", "sU", "csv").ends_with("SUB,Child,189.00\r\nTotal,,189.00\r\n"));
    db.execute_batch(
        "UPDATE order_lines SET status='cancelled' WHERE id=1;
        UPDATE order_lines SET received=1 WHERE id=2;",
    )
    .unwrap();
    assert!(export().ends_with("LIV,Livros,0.00\r\nSUB,Child,0.00\r\nTotal,,0.00\r\n"));
    db.execute("UPDATE funds SET access='owner_users' WHERE id=1", [])
        .unwrap();
    assert!(!export().contains("Livros"));
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_export'",
        [],
    )
    .unwrap();
    assert_status(&export(), 403);
    assert_status(&run("1", "", "html"), 200);
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='budgets'",
        [],
    )
    .unwrap();
    assert_status(&run("1", "", "html"), 403);
}

#[test]
fn studio_never_publishes_a_partial_fund_total() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_permissions SELECT id,'report_studio' FROM staff_accounts WHERE login='orcamento';
         INSERT INTO staff_permissions SELECT id,'report_export' FROM staff_accounts WHERE login='orcamento';
         WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<100)
         INSERT INTO funds(budget_id,code,code_key,name,allocated,access)
         SELECT 1,'A'||i,'a'||i,'Extra',0,'anyone' FROM n;"
    ).unwrap();
    let (_server, address) = start(data.path());
    let user = sign_in(address, "orcamento");
    let path = "/equipe/relatorios/estudio/pedidos-por-fundo";
    let token = csrf(&get(address, &user, path));
    let run = |prefix: &str, format: &str| {
        post(
            address,
            &user,
            path,
            &[
                ("csrf", &token),
                ("budget", "1"),
                ("prefix", prefix),
                ("format", format),
            ],
        )
    };
    for format in ["html", "csv"] {
        let refused = run("", format);
        assert_status(&refused, 422);
        assert!(refused.contains("More than 100 funds") && !refused.contains("Extra"));
    }
    // A block predicate that would exclude every row must not bypass the prefix limit.
    let blocked = post(
        address,
        &user,
        "/equipe/relatorios/estudio",
        &[
            ("csrf", &token),
            ("budget", "1"),
            ("format", "csv"),
            ("amount", "100"),
            (
                "definition",
                r#"{"version":103,"columns":["fund_code"],"filter":{"greater":"ordered_amount"}}"#,
            ),
        ],
    );
    assert_status(&blocked, 422);
    assert!(blocked.contains("More than 100 funds"));
    let narrowed = run("a", "csv");
    assert_status(&narrowed, 200);
    assert_eq!(narrowed.matches(",Extra,").count(), 100);
    assert!(!run("%", "csv").contains("Extra"));
    db.execute("UPDATE funds SET access='owner_users' WHERE id=1", [])
        .unwrap();
    assert_status(&run("", "csv"), 200);
    db.execute("INSERT INTO staff_permissions SELECT id,'all_funds' FROM staff_accounts WHERE login='orcamento'",[]).unwrap();
    assert_status(&run("", "csv"), 422);
}

#[test]
fn studio_edits_order_amounts_without_saving_budget_or_grants() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_permissions SELECT id,'report_studio' FROM staff_accounts WHERE login IN ('cat','orcamento');
         INSERT INTO staff_permissions SELECT id,'report_export' FROM staff_accounts WHERE login='orcamento';
         INSERT INTO funds(id,budget_id,code,code_key,name,allocated,access)
         VALUES(4,1,'SUB','sub','Child',0,'anyone'),(5,1,'HID','hid','Hidden',0,'owner_users');"
    ).unwrap();
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    line_is_added(
        address,
        &buyer,
        &format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0),
        instance,
    );
    db.execute("UPDATE order_lines SET estimated_tax_included=94500001", [])
        .unwrap();
    let user = sign_in(address, "orcamento");
    let editor = "/equipe/relatorios/estudio";
    let template = format!("{editor}/modelo?template=fund_orders");
    assert_status(&get(address, &sign_in(address, "cat"), &template), 403);
    let page = get(address, &user, &template);
    assert_status(&page, 200);
    // It opens in blocks, over the funds and asking the budget (RS4-07).
    assert_funds_in_blocks(&page);
    let token = csrf(&page);
    let blocks = r#"{"version":103,"columns":["ordered_amount","fund_code"],"filter":{"greater":"ordered_amount"}}"#;
    let run = |fmt: &str, body: &str, amount: &str| {
        post(
            address,
            &user,
            editor,
            &[
                ("csrf", &token),
                ("definition", body),
                ("format", fmt),
                ("name", "Orders"),
                ("budget", "1"),
                ("prefix", ""),
                ("amount", amount),
            ],
        )
    };
    let csv = run("csv", blocks, "189.000001");
    assert_status(&csv, 200);
    assert!(
        csv.ends_with("ordered_amount,fund_code\r\n189.000002,LIV\r\n"),
        "{csv}"
    );
    assert!(!run("csv", blocks, "189.000002").contains("LIV"));
    assert!(run("json", blocks, "0").contains(r#"["189.000002","LIV"]"#));
    for amount in ["189.0000001", "-1", "1e2", "1000000000000"] {
        assert_status(&run("html", blocks, amount), 422);
    }
    for invalid in [
        blocks.replace("fund_code", "item_id"),
        blocks.replace("greater", "is_null"),
        blocks.replace("greater\":\"ordered_amount", "greater\":\"fund_name"),
    ] {
        assert_status(&run("html", &invalid, "0"), 422);
    }
    assert_status(&run("count", blocks, "0"), 400);
    assert_status(&run("to_sql", blocks, "0"), 400);
    let saved = location(&run("save", blocks, "189.000001"));
    let runs = saved_funds_run(address, &user, &saved, &token);
    check_fund_revision(address, &user, editor, &token);
    db.execute("UPDATE funds SET access='owner_users' WHERE id=1", [])
        .unwrap();
    assert!(!run("csv", blocks, "0").contains("LIV"));
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_export'",
        [],
    )
    .unwrap();
    assert_status(&run("csv", blocks, "0"), 403);
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='budgets'",
        [],
    )
    .unwrap();
    assert_status(&run("html", blocks, "0"), 403);
    assert_status(&get(address, &user, &saved), 404);
    assert_status(&run_funds(address, &user, &runs, &token), 404);
    assert!(!get(address, &user, editor).contains(&saved));
    assert!(!get(address, &user, editor).contains(&runs));
}

/// A saved report runs where the reports run, which asks for the budget; gives that address.
fn saved_funds_run(address: SocketAddr, user: &str, saved: &str, token: &str) -> String {
    let reopened = get(address, user, saved);
    assert_status(&reopened, 303);
    let runs = location(&reopened);
    let asks = get(address, user, &runs);
    assert_status(&asks, 200);
    assert!(
        asks.contains("q.budget") && !asks.contains("189.000001"),
        "{asks}"
    );
    let blocks = runs.replace("/rodar", "/montar");
    assert_funds_in_blocks(&get(address, user, &blocks));
    let found = run_funds(address, user, &runs, token);
    assert_status(&found, 200);
    assert!(found.contains("LIV"), "{found}");
    runs
}

fn run_funds(address: SocketAddr, user: &str, runs: &str, token: &str) -> String {
    let answers = [("csrf", token), ("q.budget", "1"), ("q.value", "0")];
    post(address, user, runs, &answers)
}

/// The page is the block editor, with a report on the funds of the budget it asks.
fn assert_funds_in_blocks(page: &str) {
    assert!(page.contains("/static/elzevir-report-page.js"), "{page}");
    for part in [
        "&#34;entity&#34;:&#34;fund&#34;",
        "&#34;questions&#34;:[{&#34;name&#34;:&#34;budget&#34;",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    assert!(!page.contains("fund_orders_v1"));
}

fn check_fund_revision(address: SocketAddr, user: &str, editor: &str, token: &str) {
    let cross_scope = post(
        address,
        user,
        editor,
        &[
            ("csrf", token),
            ("id", "1"),
            ("revision", "1"),
            ("format", "save"),
            ("name", "Orders"),
            ("definition", r#"{"version":1,"columns":["item_id"]}"#),
        ],
    );
    assert_status(&cross_scope, 400);
    let transfer = format!("{editor}/1/definicao");
    let file = get(address, user, &transfer);
    assert!(
        file.contains("ordered_amount") && !file.contains("189.000001") && !file.contains("budget")
    );
}

#[test]
fn studio_reconciles_direct_fund_balances_and_preserves_overdrafts() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_permissions SELECT id,'report_studio' FROM staff_accounts WHERE login='orcamento';
         INSERT INTO staff_permissions SELECT id,'report_export' FROM staff_accounts WHERE login='orcamento';
         INSERT INTO funds(id,budget_id,code,code_key,name,allocated,access,parent_id)
         VALUES(4,1,'SUB','sub','=Child',100000000,'anyone',1),
         (5,1,'HID','hid','Hidden',567890000,'owner_users',1),
         (6,1,'ZERO','zero','Empty',0,'anyone',NULL);"
    ).unwrap();
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let add = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    for _ in 0..3 {
        line_is_added(address, &buyer, &add, instance);
    }
    db.execute_batch(
        "UPDATE order_lines SET fund_id=4,received=2,unit_tax_included=75000001 WHERE id=2;
         UPDATE order_lines SET status='cancelled' WHERE id=3;",
    )
    .unwrap();
    let user = sign_in(address, "orcamento");
    let editor = "/equipe/relatorios/estudio";
    let token = csrf(&get(
        address,
        &user,
        &format!("{editor}/modelo?template=fund_orders"),
    ));
    let run = |format: &str, filter: &str, amount: &str| {
        let blocks = format!(
            r#"{{"version":103,"columns":["fund_code","fund_name","allocated_amount","ordered_amount","spent_amount","available_amount"],"filter":{filter}}}"#
        );
        post(
            address,
            &user,
            editor,
            &[
                ("csrf", &token),
                ("budget", "1"),
                ("definition", &blocks),
                ("format", format),
                ("amount", amount),
            ],
        )
    };
    let csv = run("csv", "null", "0");
    assert_status(&csv, 200);
    let parent = "LIV,Livros,1000.000000,189.000000,0.000000,811.000000\r\n";
    let child = "SUB,'=Child,100.000000,0.000000,150.000002,-50.000002\r\n";
    let zero = "ZERO,Empty,0.000000,0.000000,0.000000,0.000000\r\n";
    assert!(csv.ends_with(&format!("{parent}{child}{zero}")), "{csv}");
    assert!(!csv.contains("Hidden") && !csv.contains("Antigo"));
    let funds = get(address, &user, "/equipe/aquisicao/orcamentos/1");
    for value in [">811.00<", ">150.00<", ">-50.00<"] {
        assert!(funds.contains(value), "{value}");
    }
    let negative = r#"{"less":"available_amount"}"#;
    let json = run("json", negative, "0");
    assert!(json.contains(r#""-50.000002""#) && !json.contains("LIV") && !json.contains("ZERO"));
    assert!(run("tsv", negative, "0").ends_with("\t-50.000002\r\n"));
    assert!(run("csv", r#"{"greater":"spent_amount"}"#, "150.000001").ends_with(child));
    assert!(run("csv", r#"{"equal":"allocated_amount"}"#, "1000").ends_with(parent));
    db.execute("UPDATE funds SET access='owner_users' WHERE id=4", [])
        .unwrap();
    let csv = run("csv", "null", "0");
    assert!(csv.ends_with(&format!("{parent}{zero}")) && !csv.contains("Child"));
}

/// A basket that names no moment makes its lines' Items on ordering, the library's
/// default: the form asks for their fields, and the OPAC shows them on order
/// (orders.md, items 3 and 18).
#[test]
fn a_line_makes_its_items_on_order() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE baskets SET items_made = NULL;
             INSERT INTO branches (id, name) VALUES (1, 'Biblioteca Central');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    let form = get(
        address,
        &buyer,
        &format!("{new_line}?registro={}", instance.0),
    );
    let page = body(&form);
    for fact in [
        "Items made with the line",
        "name=\"item_branch\"",
        "Biblioteca Central",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    let token = csrf(page);
    let record = instance.0.to_string();
    let send = |policy: &str| {
        post(
            address,
            &buyer,
            &new_line,
            &[
                ("csrf", &token),
                ("record", &record),
                ("fund", "1"),
                ("currency", "BRL"),
                ("quantity", "2"),
                ("list_price", "10"),
                ("item_branch", "1"),
                ("item_policy", policy),
                ("item_call_number", "869.3 R766"),
                ("item_barcode", "FICT-100"),
            ],
        )
    };
    let missing = send("");
    assert_status(&missing, 422);
    assert!(
        body(&missing).contains("Choose the library and the circulation policy"),
        "{missing}"
    );
    let saved = send("1");
    assert_status(&saved, 303);
    let line = location(&saved);
    let shown = get(address, &buyer, &line);
    assert!(body(&shown).contains("This line made 2 Items."), "{shown}");
    // An edit that adds no copy leaves the Items' fields empty.
    let line = line.split('?').next().unwrap().to_owned();
    let edited = post(
        address,
        &buyer,
        &line,
        &[
            ("csrf", &csrf(body(&shown))),
            ("row_version", "1"),
            ("fund", "1"),
            ("currency", "BRL"),
            ("quantity", "2"),
            ("list_price", "11"),
            ("item_branch", ""),
            ("item_policy", ""),
            ("item_barcode", ""),
        ],
    );
    assert_status(&edited, 303);
    let barcodes: Vec<(String, i64)> = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .prepare("SELECT barcode, not_for_loan FROM items ORDER BY id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        barcodes,
        [("FICT-100".to_owned(), -1), ("FICT-101".to_owned(), -1)]
    );
    // The public sees them on order.
    let opac = request(address, "GET", &format!("/record/{}", instance.0), "", "");
    assert!(body(&opac).contains("On order"), "{opac}");
}

/// The basket's manager closes it once it has a line, its lines becoming ordered, and
/// reopens it (orders.md, items 5 and 6).
#[test]
fn a_basket_is_closed_and_reopened() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let basket_page = format!("/equipe/aquisicao/cestas/{}", basket.0);
    let new_line = format!("{basket_page}/linhas/nova");
    let close = format!("{basket_page}/fechar");

    let empty = get(address, &buyer, &basket_page);
    assert!(body(&empty).contains(&format!("action=\"{close}\"")));
    let token = csrf(body(&empty));
    let refused = post(
        address,
        &buyer,
        &close,
        &[("csrf", &token), ("row_version", "1")],
    );
    assert_status(&refused, 422);
    assert!(
        body(&refused).contains("A basket without lines cannot be closed."),
        "{refused}"
    );

    line_is_added(address, &buyer, &new_line, instance);
    let closed = post(
        address,
        &buyer,
        &close,
        &[("csrf", &token), ("row_version", "1")],
    );
    assert_status(&closed, 303);
    assert!(location(&closed).ends_with("?fechada=1"));
    let shown = get(address, &buyer, &location(&closed));
    let page = body(&shown);
    for fact in ["The basket was closed.", "Closed on", ">ordered<"] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    assert!(!page.contains(&format!("href=\"{new_line}\"")), "{page}");
    let reopen = format!("{basket_page}/reabrir");
    assert!(page.contains(&format!("action=\"{reopen}\"")), "{page}");

    let reopened = post(
        address,
        &buyer,
        &reopen,
        &[("csrf", &token), ("row_version", "2")],
    );
    assert_status(&reopened, 303);
    let shown = get(address, &buyer, &location(&reopened));
    let page = body(&shown);
    for fact in ["The basket was reopened.", ">new<"] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    assert!(page.contains(&format!("href=\"{new_line}\"")), "{page}");
    assert!(!page.contains("Closed on"), "{page}");
}

/// A mail server that answers one session and hands back what it was given.
fn mail_server() -> (u16, std::thread::JoinHandle<String>) {
    use std::io::{BufRead, BufReader};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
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

/// "Send order" e-mails the basket's lines to the vendor's contacts for orders and
/// records it on the basket (orders.md, item 8).
#[test]
fn a_basket_s_order_is_sent_to_the_vendor() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let (port, mail) = mail_server();
    std::fs::write(
        data.path().join("elzevir.toml"),
        format!(
            "[notices.email]\nfrom = \"biblioteca@example.org\"\nhost = \"127.0.0.1\"\n\
             port = {port}\nsecurity = \"none\"\n\
             [acquisitions]\norders_from = \"Compras <compras@example.org>\"\n\
             orders_reply_to = \"aquisicao@example.org\"\n"
        ),
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let basket_page = format!("/equipe/aquisicao/cestas/{}", basket.0);
    let send_order = format!("{basket_page}/enviar");

    // No line yet: no button.
    let empty = get(address, &buyer, &basket_page);
    assert!(!body(&empty).contains(&send_order), "{empty}");
    line_is_added(
        address,
        &buyer,
        &format!("{basket_page}/linhas/nova"),
        instance,
    );
    let page = get(address, &buyer, &basket_page);
    assert!(body(&page).contains(&format!("action=\"{send_order}\"")));
    let token = csrf(body(&page));

    // The vendor has no contact for orders yet.
    let refused = post(address, &buyer, &send_order, &[("csrf", &token)]);
    assert_status(&refused, 422);
    assert!(
        body(&refused).contains("The vendor has no contact marked to receive orders."),
        "{refused}"
    );
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO vendor_contacts VALUES
                 (1, 0, 'Vendas', '', '', '', 'vendas@livraria.example', '', 0, 0),
                 (1, 1, 'Rita Compras', '', '', '', 'rita@livraria.example', '', 0, 0);
             INSERT INTO vendor_contact_acquisitions VALUES (1, 0, '', 1, 0, 0),
                 (1, 1, '', 1, 0, 1);
             UPDATE technical_settings SET orders_reply_to = 'respostas@example.org';",
        )
        .unwrap();
    let sent = post(address, &buyer, &send_order, &[("csrf", &token)]);
    assert_status(&sent, 303);
    assert!(location(&sent).ends_with("?enviado=1"), "{sent}");
    let seen = mail.join().unwrap();
    for header in [
        "To: \"Rita Compras\" <rita@livraria.example>",
        "Cc: Vendas <vendas@livraria.example>",
        // The library's choice wins over the file, with the server already running.
        "Reply-To: respostas@example.org",
        "compras@example.org>",
        "Subject: Order Livros 2027",
        "Romance Fict",
    ] {
        assert!(seen.contains(header), "{header} in {seen}");
    }
    let shown = get(address, &buyer, &location(&sent));
    let page = body(&shown);
    for fact in [
        "The order was sent to the vendor.",
        "Order sent",
        "to rita@livraria.example",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
}

const REASONS: &str = "/equipe/aquisicao/motivos-de-cancelamento";

/// The id of the reason shown with `name` on the reasons page.
fn reason_id(page: &str, name: &str) -> String {
    let row = page
        .split("<li class=\"reason-row\">")
        .find(|row| row.contains(&format!("value=\"{name}\"")))
        .unwrap();
    row.split_once("name=\"id\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

/// Item 19: the reasons page adds, renames and removes a reason, refuses a name taken in
/// another case, and is 403 for staff who do not work with baskets.
#[test]
fn the_reasons_for_cancelling_are_kept_on_their_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let home = get(address, &buyer, "/equipe/aquisicao/cestas");
    assert!(body(&home).contains(&format!("href=\"{REASONS}\"")));
    let page = get(address, &buyer, REASONS);
    assert_status(&page, 200);
    assert!(body(&page).contains("No reasons yet."));
    let token = csrf(&page);

    let added = post(
        address,
        &buyer,
        REASONS,
        &[("csrf", &token), ("name", " Esgotado ")],
    );
    assert_status(&added, 200);
    assert!(body(&added).contains("value=\"Esgotado\""));
    let duplicate = post(
        address,
        &buyer,
        REASONS,
        &[("csrf", &token), ("name", "ESGOTADO")],
    );
    assert_status(&duplicate, 422);
    assert!(body(&duplicate).contains("Another reason already has this name."));

    let id = reason_id(body(&added), "Esgotado");
    let renamed = post(
        address,
        &buyer,
        REASONS,
        &[("csrf", &token), ("id", &id), ("name", "Fora de catálogo")],
    );
    assert_status(&renamed, 200);
    assert!(body(&renamed).contains("value=\"Fora de catálogo\""));
    let removed = post(
        address,
        &buyer,
        REASONS,
        &[("csrf", &token), ("id", &id), ("remove", "1")],
    );
    assert_status(&removed, 200);
    assert!(body(&removed).contains("No reasons yet."));
    let gone = post(
        address,
        &buyer,
        REASONS,
        &[("csrf", &token), ("id", &id), ("remove", "1")],
    );
    assert_status(&gone, 422);

    let forged = post(
        address,
        &buyer,
        REASONS,
        &[("csrf", "x"), ("name", "Outro")],
    );
    assert_status(&forged, 403);
    let cataloguer = sign_in(address, "cat");
    assert_status(&get(address, &cataloguer, REASONS), 403);
}

/// Item 19: a line is cancelled from its page with a reason of the library's list, its
/// record deleted on request; the page then shows when and why, and offers no form.
#[test]
fn a_line_is_cancelled_from_its_page() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    let line = line_is_added(address, &buyer, &new_line, instance);
    let cancel = format!("{line}/cancelar");

    let shown = get(address, &buyer, &line);
    let page = body(&shown);
    assert!(page.contains(&format!("action=\"{cancel}\"")), "{page}");
    assert!(page.contains("Add reasons for cancelling"), "{page}");
    let token = csrf(page);
    post(
        address,
        &buyer,
        REASONS,
        &[("csrf", &token), ("name", "Esgotado")],
    );
    let reasons = get(address, &buyer, REASONS);
    let reason = reason_id(body(&reasons), "Esgotado");

    let colleague = sign_in(address, "colega");
    let other = get(address, &colleague, &line);
    assert!(!body(&other).contains(&format!("action=\"{cancel}\"")));
    let stale = post(
        address,
        &buyer,
        &cancel,
        &[
            ("csrf", &token),
            ("row_version", "9"),
            ("motivo", &reason),
            ("confirm", "1"),
        ],
    );
    assert_status(&stale, 422);
    // Without the box ticked, nothing is cancelled.
    let unconfirmed = post(
        address,
        &buyer,
        &cancel,
        &[("csrf", &token), ("row_version", "1")],
    );
    assert_status(&unconfirmed, 422);
    assert!(body(&unconfirmed).contains("Tick the box to confirm."));

    let done = post(
        address,
        &buyer,
        &cancel,
        &[
            ("csrf", &token),
            ("row_version", "1"),
            ("motivo", &reason),
            ("apagar_registro", "1"),
            ("confirm", "1"),
        ],
    );
    assert_status(&done, 200);
    let page = body(&done);
    for text in [
        "The line is cancelled.",
        "The record was deleted.",
        "Cancelled on",
        "Esgotado",
        ">cancelled<",
    ] {
        assert!(page.contains(text), "{text}: {page}");
    }
    assert!(!page.contains(&format!("action=\"{cancel}\"")), "{page}");
    let again = post(
        address,
        &buyer,
        &cancel,
        &[("csrf", &token), ("row_version", "2"), ("confirm", "1")],
    );
    assert_status(&again, 422);
    assert!(body(&again).contains("This line is already cancelled."));
}

/// Item 7: a basket is deleted from its page by staff with `delete_baskets` who manage it;
/// its lines are cancelled first and the vendor's baskets page says what stayed.
#[test]
fn a_basket_is_deleted_from_its_page() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let basket_page = format!("/equipe/aquisicao/cestas/{}", basket.0);
    let delete = format!("{basket_page}/apagar");
    line_is_added(
        address,
        &buyer,
        &format!("{basket_page}/linhas/nova"),
        instance,
    );

    // Without `delete_baskets`, no form and no deletion.
    let shown = get(address, &buyer, &basket_page);
    assert!(!body(&shown).contains(&format!("action=\"{delete}\"")));
    let token = csrf(body(&shown));
    let refused = post(
        address,
        &buyer,
        &delete,
        &[("csrf", &token), ("row_version", "1")],
    );
    assert_status(&refused, 403);
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, 'delete_baskets' FROM staff_accounts WHERE login = 'compras'",
            [],
        )
        .unwrap();
    let buyer = sign_in(address, "compras");
    let shown = get(address, &buyer, &basket_page);
    let page = body(&shown);
    assert!(page.contains(&format!("action=\"{delete}\"")), "{page}");
    let token = csrf(page);
    let stale = post(
        address,
        &buyer,
        &delete,
        &[("csrf", &token), ("row_version", "9"), ("confirm", "1")],
    );
    assert_status(&stale, 422);

    // A line received keeps the basket, and itself: the page says to undo the receipt.
    let database = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    database
        .execute_batch("UPDATE order_lines SET status = 'complete', received = quantity;")
        .unwrap();
    let kept = get(address, &buyer, &basket_page);
    let page = body(&kept);
    assert!(!page.contains(&format!("action=\"{delete}\"")), "{page}");
    assert!(
        page.contains("1 line of this basket was received"),
        "{page}"
    );
    let line: i64 = database
        .query_row("SELECT id FROM order_lines", [], |row| row.get(0))
        .unwrap();
    let line = format!("/equipe/aquisicao/linhas/{line}");
    let shown = get(address, &buyer, &line);
    let page = body(&shown);
    assert!(!page.contains(&format!("{line}/cancelar")), "{page}");
    assert!(page.contains("The copies of this line arrived"), "{page}");
    let received = post(
        address,
        &buyer,
        &delete,
        &[("csrf", &token), ("row_version", "1"), ("confirm", "1")],
    );
    assert_status(&received, 422);
    assert!(body(&received).contains("Copies of this basket arrived"));
    database
        .execute_batch("UPDATE order_lines SET status = 'new', received = 0;")
        .unwrap();

    let deleted = post(
        address,
        &buyer,
        &delete,
        &[("csrf", &token), ("row_version", "1"), ("confirm", "1")],
    );
    assert_status(&deleted, 200);
    let page = body(&deleted);
    assert!(page.contains("The basket was deleted."), "{page}");
    assert!(page.contains("No baskets yet."), "{page}");
    assert_status(&get(address, &buyer, &basket_page), 404);
}

/// Vendor 50 with an open basket of the buyer's (60) and a closed one (61), and vendor 51
/// with none; the vendor of `basket`.
fn other_vendors(data: &Path, basket: BasketId) -> i64 {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes)
                 VALUES (50, 'Distribuidora Fictícia', 1, ''), (51, 'Editora Sem Cestas', 1, '');
             INSERT INTO baskets (id, vendor_id, name, creator_id, created_on, closed_on)
                 SELECT 60, 50, 'Remessa aberta', id, '2027-03-01', NULL
                 FROM staff_accounts WHERE login = 'compras';
             INSERT INTO baskets (id, vendor_id, name, creator_id, created_on, closed_on)
                 SELECT 61, 50, 'Remessa fechada', id, '2027-03-01', '2027-03-02'
                 FROM staff_accounts WHERE login = 'compras';",
        )
        .unwrap();
    let own_vendor: i64 = connection
        .query_row(
            "SELECT vendor_id FROM baskets WHERE id = ?1",
            [basket.0],
            |row| row.get(0),
        )
        .unwrap();
    own_vendor
}

/// Item 20: a line moves to another vendor's open basket from its own page, the vendor
/// chosen first, and both lines name the move.
#[test]
fn a_line_moves_to_another_vendor_s_basket_from_its_page() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let own_vendor = other_vendors(data.path(), basket);
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    let line = line_is_added(address, &buyer, &new_line, instance);
    let move_page = format!("{line}/transferir");

    let shown = get(address, &buyer, &line);
    assert!(
        body(&shown).contains(&format!("href=\"{move_page}\"")),
        "{shown}"
    );
    // Staff who do not manage the basket are sent back to the line.
    let colleague = sign_in(address, "colega");
    assert!(!body(&get(address, &colleague, &line)).contains(&move_page));
    let away = get(address, &colleague, &move_page);
    assert_status(&away, 303);
    assert_eq!(location(&away), line);

    // Vendors with an open basket are offered, then the chosen one's open baskets.
    let vendors = get(address, &buyer, &move_page);
    let page = body(&vendors);
    assert!(page.contains("Distribuidora Fictícia"), "{page}");
    assert!(!page.contains("Editora Sem Cestas"), "{page}");
    let token = csrf(body(&shown));
    let own = get(
        address,
        &buyer,
        &format!("{move_page}?fornecedor={own_vendor}"),
    );
    assert!(
        body(&own).contains("This vendor has no other open basket."),
        "{own}"
    );
    let baskets = get(address, &buyer, &format!("{move_page}?fornecedor=50"));
    let page = body(&baskets);
    assert!(page.contains("name=\"cesta\" value=\"60\""), "{page}");
    assert!(!page.contains("value=\"61\""), "{page}");

    let stale = post(
        address,
        &buyer,
        &move_page,
        &[
            ("csrf", &token),
            ("row_version", "9"),
            ("cesta", "60"),
            ("fornecedor", "50"),
        ],
    );
    assert_status(&stale, 422);
    assert!(
        body(&stale).contains("name=\"cesta\" value=\"60\""),
        "{stale}"
    );
    let moved = post(
        address,
        &buyer,
        &move_page,
        &[
            ("csrf", &token),
            ("row_version", "1"),
            ("cesta", "60"),
            ("fornecedor", "50"),
        ],
    );
    assert_status(&moved, 303);
    let copy = location(&moved);
    assert!(copy.ends_with("?transferida=1"), "{copy}");
    let arrived = get(address, &buyer, &copy);
    let page = body(&arrived);
    for text in [
        "The line was moved here; the old line is cancelled.",
        "Moved from",
        "Livraria Fictícia · Livros 2027",
        &format!("href=\"{line}\""),
    ] {
        assert!(page.contains(text), "{text}: {page}");
    }
    let left = get(address, &buyer, &line);
    let page = body(&left);
    for text in [
        "Moved to",
        "Distribuidora Fictícia · Remessa aberta",
        ">cancelled<",
    ] {
        assert!(page.contains(text), "{text}: {page}");
    }
    assert!(!page.contains(&format!("href=\"{move_page}\"")), "{page}");
}

/// The search page's answer to `query`, once the acquisitions index has `expected` lines
/// for it.
fn searched(address: SocketAddr, session: &str, query: &str, expected: &str) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let found = get(
            address,
            session,
            &format!("/equipe/aquisicao/linhas?{query}"),
        );
        assert_status(&found, 200);
        let page = body(&found).to_owned();
        if page.contains(expected) {
            return page;
        }
        assert!(
            Instant::now() < deadline,
            "{query} never found {expected}: {page}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn lines_are_searched_by_title_vendor_basket_fund_status_and_day() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    let home = get(address, &buyer, "/equipe/aquisicao/cestas");
    assert!(body(&home).contains("href=\"/equipe/aquisicao/linhas\""));
    // Nothing asked lists nothing; every fund is offered, a locked budget's too.
    let empty = get(address, &buyer, "/equipe/aquisicao/linhas");
    let page = body(&empty);
    assert!(
        !page.contains("lines found") && !page.contains("<tbody>"),
        "{page}"
    );
    assert!(
        page.contains("ANT – Antigo") && page.contains("LIV – Livros"),
        "{page}"
    );

    let line = line_is_added(address, &buyer, &new_line, instance);
    let found_line = format!("href=\"{line}\"");
    let page = searched(address, &buyer, "titulo=MARES+romance", &found_line);
    for shown in [
        "One line found.",
        "the last ordered first",
        "Livraria Fictícia",
        &format!("href=\"/equipe/aquisicao/cestas/{}\"", basket.0),
        ">LIV<",
        ">new<",
        "0 of 2",
    ] {
        assert!(page.contains(shown), "{shown}: {page}");
    }
    for query in [
        "fornecedor=ficticia",
        "cesta=livros+2027",
        &format!("cesta={}", basket.0),
        "fundo=1",
        "situacao=new&titulo=romance",
        "situacao=todas&titulo=romance",
        "de=2027-03-10&ate=2027-03-10",
    ] {
        searched(address, &buyer, query, &found_line);
    }
    for query in [
        "fornecedor=outra",
        "fundo=3",
        "situacao=cancelled&titulo=romance",
        "de=2027-03-11",
        "ate=2027-03-09",
    ] {
        let page = searched(address, &buyer, query, "No line found.");
        assert!(!page.contains(&found_line), "{query}: {page}");
    }
    let wrong = searched(
        address,
        &buyer,
        "de=10%2F03%2F2027",
        "A day was not understood",
    );
    assert!(!wrong.contains(&found_line), "{wrong}");
    // Staff who do not order never see the lines.
    let cataloguer = sign_in(address, "cat");
    assert_status(
        &get(
            address,
            &cataloguer,
            "/equipe/aquisicao/linhas?titulo=romance",
        ),
        403,
    );
}

#[test]
fn chosen_lines_are_copied_into_an_open_basket_from_the_search() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let basket_page = format!("/equipe/aquisicao/cestas/{}", basket.0);
    let line = line_is_added(
        address,
        &buyer,
        &format!("{basket_page}/linhas/nova"),
        instance,
    );
    let id = line.rsplit('/').next().unwrap().to_owned();
    let found = searched(
        address,
        &buyer,
        "titulo=romance",
        &format!("href=\"{line}\""),
    );
    assert!(
        found.contains("action=\"/equipe/aquisicao/linhas/copiar\""),
        "{found}"
    );
    assert!(
        found.contains(&format!("name=\"linha\" value=\"{id}\"")),
        "{found}"
    );

    // No line chosen goes back to the search; the chosen line lists the vendors with an
    // open basket, then the chosen vendor's open baskets.
    let none = get(address, &buyer, "/equipe/aquisicao/linhas/copiar");
    assert_status(&none, 303);
    let chosen = get(
        address,
        &buyer,
        &format!("/equipe/aquisicao/linhas/copiar?linha={id}"),
    );
    let page = body(&chosen);
    assert!(page.contains("Romance Fictício das Marés"), "{page}");
    let vendor = page
        .split_once("<select name=\"fornecedor\"><option value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned();
    let baskets = get(
        address,
        &buyer,
        &format!("/equipe/aquisicao/linhas/copiar?linha={id}&fornecedor={vendor}"),
    );
    let page = body(&baskets);
    let basket_id = basket.0.to_string();
    assert!(
        page.contains(&format!("name=\"cesta\" value=\"{basket_id}\"")),
        "{page}"
    );
    let token = csrf(page);
    let form = |basket: &'static str| -> Vec<(&str, String)> {
        let mut fields = vec![
            ("csrf", token.clone()),
            ("linha", id.clone()),
            ("fornecedor", vendor.clone()),
            ("nota", "Segunda remessa".to_owned()),
        ];
        if !basket.is_empty() {
            fields.push(("cesta", basket_id.clone()));
        }
        fields
    };
    let sent = |fields: Vec<(&str, String)>| {
        let pairs: Vec<(&str, &str)> = fields.iter().map(|(n, v)| (*n, v.as_str())).collect();
        post(address, &buyer, "/equipe/aquisicao/linhas/copiar", &pairs)
    };
    let missing = sent(form(""));
    assert_status(&missing, 200);
    assert!(body(&missing).contains("Choose the basket the copies go to."));
    let copied = sent(form("basket"));
    assert_status(&copied, 303);
    assert_eq!(location(&copied), format!("{basket_page}?copiadas=1"));
    let shown = get(address, &buyer, &location(&copied));
    let page = body(&shown);
    assert!(
        page.contains("One line was copied into this basket."),
        "{page}"
    );
    assert_eq!(
        page.matches("Romance Fictício das Marés").count(),
        2,
        "{page}"
    );
    // Staff who do not order never copy.
    let cataloguer = sign_in(address, "cat");
    let refused = post(
        address,
        &cataloguer,
        "/equipe/aquisicao/linhas/copiar",
        &[("csrf", &token), ("linha", &id), ("cesta", &basket_id)],
    );
    assert_status(&refused, 403);
}

#[test]
fn the_record_s_block_lists_the_lines_that_buy_it() {
    // Item 24: the count on the record's block and its dialog, for staff who work with
    // baskets only.
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let cataloguer = sign_in(address, "cat");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    line_is_added(address, &buyer, &new_line, instance);
    let dialog = format!("/equipe/acervo/instancia/{}/pedidos", instance.0);

    let catalog = get(address, &buyer, "/equipe/acervo");
    let page = body(&catalog);
    assert!(
        page.contains(&format!("data-subscriptions=\"{dialog}\""))
            && page.contains("Order line (1)"),
        "{page}"
    );
    let shown = get(address, &buyer, &dialog);
    assert_status(&shown, 200);
    let page = body(&shown);
    assert!(
        page.contains("Romance Fictício das Marés")
            && page.contains("one order line")
            && page.contains("Livraria Fictícia")
            && page.contains(&format!("href=\"/equipe/aquisicao/cestas/{}\"", basket.0))
            && page.contains("LIV"),
        "{page}"
    );

    let catalog = get(address, &cataloguer, "/equipe/acervo");
    let page = body(&catalog);
    assert!(
        page.contains("Romance Fictício das Marés") && !page.contains("Order line ("),
        "{page}"
    );
    assert_status(&get(address, &cataloguer, &dialog), 403);
}

/// Two fictional monthly subscriptions of `instance`, made by a staff member who may
/// create them; the second is bought through another vendor. Returns their numbers.
fn subscriptions(data: &Path, instance: InstanceId) -> [i64; 2] {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(&store, "assinaturas", Permission::CreateSubscriptions);
    account(&store, "periodicos", Permission::ReceiveIssues);
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central') ON CONFLICT (id) DO NOTHING;
             INSERT INTO staff_permissions SELECT id, 'orders' FROM staff_accounts
                 WHERE login = 'assinaturas';",
        )
        .unwrap();
    let first = jiff::civil::date(2027, 1, 15);
    let ids = [0, 1].map(|_| {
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
            history: HistorySettings::default(),
        };
        let command = SubscriptionCommand::Create {
            draft: Box::new(draft),
        };
        match Subscriptions::change(&store, keeper, command).unwrap() {
            SubscriptionOutput::Saved { id, .. } => id.0,
            other => panic!("expected a subscription, got {other:?}"),
        }
    });
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO vendors (id, name, active, notes) VALUES (90, 'Outra Fictícia', 1, '');
             INSERT INTO subscription_vendors (subscription_id, vendor_id) VALUES ({}, 90);",
            ids[1]
        ))
        .unwrap();
    ids
}

#[test]
fn a_line_pays_for_a_subscription() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let [ours, theirs] = subscriptions(data.path(), instance);
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    let ordered = format!("href=\"{new_line}?assinatura={ours}\"");

    // The search finds the subscriptions once the indexer caught up; the one bought
    // through another vendor cannot be ordered.
    let deadline = Instant::now() + Duration::from_mins(1);
    let pick = loop {
        let page = get(address, &buyer, &format!("{new_line}?busca=mar%C3%A9s"));
        if page.contains(&ordered) || Instant::now() > deadline {
            break page;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let page = body(&pick);
    assert!(page.contains("Serial subscriptions"), "{page}");
    assert!(page.contains(&ordered), "{page}");
    assert!(page.contains("Bought through another vendor"), "{page}");
    assert!(!page.contains(&format!("?assinatura={theirs}\"")), "{page}");

    // The form starts from the vendor's terms for one copy and names the subscription.
    let form = get(address, &buyer, &format!("{new_line}?assinatura={ours}"));
    assert_status(&form, 200);
    let page = body(&form);
    for fact in [
        &format!("This line pays for subscription {ours}"),
        &format!("name=\"subscription\" value=\"{ours}\""),
        &format!("name=\"record\" value=\"{}\"", instance.0),
        "name=\"quantity\" value=\"1\"",
        "value=\"USD\" selected",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    assert_status(
        &get(address, &buyer, &format!("{new_line}?assinatura=999")),
        404,
    );

    // The other vendor's subscription is refused by the writer too.
    let token = csrf(page);
    let record = instance.0.to_string();
    let theirs_text = theirs.to_string();
    let refused_pairs = [
        ("csrf", token.as_str()),
        ("record", &record),
        ("subscription", &theirs_text),
        ("fund", "1"),
        ("currency", "USD"),
        ("quantity", "1"),
        ("list_price", "40.00"),
        ("note", "Renovação fictícia"),
    ];
    let refused = post(address, &buyer, &new_line, &refused_pairs);
    assert_status(&refused, 422);
    assert!(
        body(&refused).contains("This subscription is bought through another vendor."),
        "{refused}"
    );

    // Saved for ours, the line names it and the subscription is on order.
    let ours_text = ours.to_string();
    let mut pairs = refused_pairs;
    if let Some(field) = pairs.iter_mut().find(|(name, _)| *name == "subscription") {
        field.1 = &ours_text;
    }
    let saved = post(address, &buyer, &new_line, &pairs);
    assert_status(&saved, 303);
    let line = location(&saved);
    let line = line.split('?').next().unwrap_or_default().to_owned();
    let page = get(address, &buyer, &line);
    assert!(
        body(&page).contains(&format!("subscription {ours}")),
        "{page}"
    );
    let pick = get(address, &buyer, &format!("{new_line}?busca=mar%C3%A9s"));
    assert!(body(&pick).contains("Already on order"), "{pick}");
    assert!(!body(&pick).contains(&ordered), "{pick}");
    assert_status(
        &get(address, &buyer, &format!("{new_line}?assinatura={ours}")),
        303,
    );

    // Received, the next line starts from it.
    let id: i64 = line.rsplit('/').next().unwrap().parse().unwrap();
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "UPDATE order_lines SET received = quantity, status = 'complete' WHERE id = {id};
             INSERT INTO invoices (id, vendor_id, number, number_key)
                 SELECT 77, b.vendor_id, 'NF 77', 'nf 77' FROM order_lines l
                     JOIN baskets b ON b.id = l.basket_id WHERE l.id = {id};
             INSERT INTO order_line_receipts (line_id, received_on, invoice_id)
                 VALUES ({id}, '2026-11-03', 77);"
        ))
        .unwrap();
    let next = get(address, &buyer, &format!("{new_line}?assinatura={ours}"));
    assert_status(&next, 200);
    let page = body(&next);
    for fact in [
        "name=\"list_price\" value=\"40.00\"",
        "Renovação fictícia",
        "name=\"quantity\" value=\"1\"",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }

    subscription_page_lists(address, [ours, theirs], &line, basket);
}

/// The page of subscription `ours` lists `line`, with its basket, fund and cost, to staff
/// who also work with baskets; the page of `theirs` lists none.
fn subscription_page_lists(
    address: SocketAddr,
    [ours, theirs]: [i64; 2],
    line: &str,
    basket: BasketId,
) {
    let keeper = sign_in(address, "assinaturas");
    let shown = get(
        address,
        &keeper,
        &format!("/equipe/periodicos/assinaturas/{ours}"),
    );
    assert_status(&shown, 200);
    let page = body(&shown);
    for fact in [
        "Order lines",
        &format!("href=\"{line}\""),
        &format!("href=\"/equipe/aquisicao/cestas/{}\"", basket.0),
        "<td>LIV</td>",
        "href=\"/equipe/aquisicao/notas-fiscais/77\"",
        "<td>1 / 1</td>",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    let other = get(
        address,
        &keeper,
        &format!("/equipe/periodicos/assinaturas/{theirs}"),
    );
    assert!(
        body(&other).contains("No order line pays for this subscription."),
        "{other}"
    );

    // Who does not work with baskets sees the cost without the links.
    let reader = sign_in(address, "periodicos");
    let shown = get(
        address,
        &reader,
        &format!("/equipe/periodicos/assinaturas/{ours}"),
    );
    assert_status(&shown, 200);
    let page = body(&shown);
    for fact in [
        "<td>LIV</td>",
        "<td>1 / 1</td>",
        "<td>NF 77</td>",
        "Cost by year",
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    assert!(!page.contains("href=\"/equipe/aquisicao"), "{page}");
}

/// Gives the record what a sheet says of it, puts the closed basket in a closed group, and
/// adds a colleague who only keeps groups.
fn group_and_record(data: &Path, basket: BasketId, instance: InstanceId) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    account(&store, "grupos", Permission::BasketGroups);
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "UPDATE instances SET publisher = 'Editora Fictícia', date = '2027' WHERE id = {0};
             INSERT INTO instance_identifiers (instance_id, position, kind, value)
                 VALUES ({0}, 0, 1, '0306406152');
             INSERT INTO match_keys (rule, key, instance_id)
                 VALUES ({2}, '9780306406157', {0});
             INSERT INTO agents (id, kind, heading) VALUES (900, 1, 'Silva, Ana Fictícia');
             INSERT INTO contributions (work_id, position, agent_id, is_primary)
                 SELECT work_id, 0, 900, 1 FROM instances WHERE id = {0};
             INSERT INTO basket_groups (id, vendor_id, name, closed)
                 SELECT 5, vendor_id, 'Edital 12', 1 FROM baskets WHERE id = {1};
             INSERT INTO basket_group_baskets VALUES ({1}, 5);",
            instance.0,
            basket.0,
            MatchRule::Isbn.code()
        ))
        .unwrap();
}

/// The rows of a sheet of text, after its mark of UTF-8.
fn rows(response: &str) -> Vec<&str> {
    body(response)
        .strip_prefix('\u{feff}')
        .unwrap()
        .lines()
        .collect()
}

/// W4-14, part 1: the lines come out under the standard columns or a model of the library.
#[test]
fn a_basket_s_lines_are_downloaded_under_the_library_s_columns() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    group_and_record(data.path(), basket, instance);
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let basket_page = format!("/equipe/aquisicao/cestas/{}", basket.0);
    let sheet = format!("{basket_page}/planilha");
    let new_line = format!("{basket_page}/linhas/nova");
    let page = get(address, &buyer, &basket_page);
    assert!(body(&page).contains(&format!("action=\"{sheet}\"")));

    // A basket without lines has the headings alone.
    let empty = get(address, &buyer, &format!("{sheet}?formato=semicolon"));
    assert_status(&empty, 200);
    assert_eq!(rows(&empty).len(), 1);

    let token = csrf(body(&page));
    let saved = post(
        address,
        &buyer,
        &new_line,
        &[
            ("csrf", &token),
            ("record", &instance.0.to_string()),
            ("fund", "1"),
            ("currency", "USD"),
            ("quantity", "2"),
            ("list_price", "20.123456"),
            ("discount", "12.3456"),
            ("tax_rate", "5"),
            ("note", "=1+1"),
        ],
    );
    assert_status(&saved, 303);

    let standard = get(address, &buyer, &format!("{sheet}?formato=semicolon"));
    assert_status(&standard, 200);
    assert!(
        standard.contains("attachment; filename=\"Livros-2027.csv\""),
        "{standard}"
    );
    let lines = rows(&standard);
    assert_eq!(lines.len(), 2, "{standard}");
    assert!(
        lines[0].starts_with("Order line number;Contract;"),
        "{standard}"
    );
    for value in [
        ";0306406152;",
        "Silva, Ana Fictícia",
        "Romance Fictício das Marés",
        ";2;20.123456;USD;12.3456;5;",
        "'=1+1",
        ";LIV;No;",
    ] {
        assert!(lines[1].contains(value), "{value}: {standard}");
    }
    models_choose_the_columns(address, &buyer, &sheet);

    // Whoever may not open the page may not have the file either.
    let groups = sign_in(address, "grupos");
    let cataloguer = sign_in(address, "cat");
    let group_sheet = "/equipe/aquisicao/grupos/5/planilha?formato=tab";
    assert_status(&get(address, &cataloguer, &sheet), 403);
    assert_status(&get(address, &groups, &sheet), 403);
    assert_status(&get(address, "", &sheet), 303);
    assert_status(&get(address, &buyer, group_sheet), 403);
    let shown = get(address, &groups, "/equipe/aquisicao/grupos/5");
    assert!(body(&shown).contains("action=\"/equipe/aquisicao/grupos/5/planilha\""));
    assert!(!body(&shown).contains("modelos-de-planilha"));
    let grouped = get(address, &groups, group_sheet);
    assert_status(&grouped, 200);
    assert_eq!(rows(&grouped).len(), 2, "{grouped}");
}

/// The models' pages: refusals keep what was typed, and a saved model names the columns.
fn models_choose_the_columns(address: SocketAddr, buyer: &str, sheet: &str) {
    const MODELS: &str = "/equipe/aquisicao/modelos-de-planilha";
    let new = get(address, buyer, &format!("{MODELS}/novo"));
    assert_status(&new, 200);
    assert!(
        body(&new).contains("name=\"position-line\" value=\"1\""),
        "{new}"
    );
    let token = csrf(body(&new));
    let send = |path: &str, version: &str, heading: &str, position: &str| {
        post(
            address,
            buyer,
            path,
            &[
                ("csrf", &token),
                ("row_version", version),
                ("name", "Edital"),
                ("format", "comma"),
                ("position-group", "3"),
                ("position-total", position),
                ("heading-total", heading),
                ("position-isbn", "1"),
            ],
        )
    };
    let twice = send(MODELS, "0", "isbn", "2");
    assert_status(&twice, 422);
    assert!(
        body(&twice).contains("is already the heading of another column"),
        "{twice}"
    );
    assert!(body(&twice).contains("name=\"heading-total\" value=\"isbn\""));
    assert_status(&send(MODELS, "0", "Valor", "dois"), 422);
    assert_status(&send(MODELS, "0", "Valor", "2"), 303);

    let list = get(address, buyer, MODELS);
    assert!(body(&list).contains("Edital"), "{list}");
    let model = format!("{MODELS}/1");
    let stale = send(&model, "9", "Valor", "2");
    assert_status(&stale, 422);
    assert!(body(&stale).contains("Someone changed this model"));

    let chosen = get(address, buyer, &format!("{sheet}?modelo=1"));
    assert_status(&chosen, 200);
    // The form's prices go to the cent (orders.md, item 16), so a copy costs 88.19, or
    // 92.5995 with 5% of tax. The page shows two copies to the cent; the sheet keeps all.
    let basket = get(address, buyer, sheet.trim_end_matches("/planilha"));
    assert!(body(&basket).contains("185.20"), "{basket}");
    assert_eq!(
        rows(&chosen),
        ["ISBN,Valor,Basket group", "0306406152,185.199,Edital 12"]
    );
    let unknown_kind = get(address, buyer, &format!("{sheet}?modelo=1&formato=nada"));
    assert_status(&unknown_kind, 400);
    let deleted = post(
        address,
        buyer,
        &format!("{model}/apagar"),
        &[("csrf", &token), ("row_version", "1")],
    );
    assert_status(&deleted, 303);
    assert_status(&get(address, buyer, &format!("{sheet}?modelo=1")), 404);
    assert_status(&get(address, buyer, &model), 404);
}
