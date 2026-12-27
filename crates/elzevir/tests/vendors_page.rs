// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendor pages through the running server (docs/specs/acquisitions/vendors.md, items 9
//! and 10, test 8).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password};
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

/// A serials librarian with the vendors permission and a cataloguer without it.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("serials", Permission::Vendors),
        ("cat", Permission::Cataloguing),
    ] {
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        assert!(matches!(created, WriteOutput::StaffCreated(_)));
    }
    store.shutdown().unwrap();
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

const LIST: &str = "/equipe/aquisicao/fornecedores";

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

/// Adds a vendor through the form and returns its page's path.
fn add(address: SocketAddr, session: &str, fields: &[(&str, &str)]) -> String {
    let form = request(address, "GET", &format!("{LIST}/novo"), session, "");
    assert_status(&form, 200);
    let token = csrf(&form);
    let mut all = vec![("csrf", token.as_str())];
    all.extend_from_slice(fields);
    let saved = post(address, session, &format!("{LIST}/novo"), &all);
    assert_status(&saved, 303);
    let to = location(&saved);
    to.split_once('?').unwrap().0.to_owned()
}

/// The list filtered by `query` once the acquisitions index holds `expected`: the indexer
/// follows the outbox about once a second.
fn indexed(address: SocketAddr, session: &str, query: &str, expected: &str) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let page = request(address, "GET", &format!("{LIST}?{query}"), session, "");
        if page.contains(expected) || Instant::now() > deadline {
            return page;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The list after adding "Agência Periódicos Sul" (two contacts, other name "Distribuidora
/// Ação Cultural") and an inactive "Editora Antiga".
fn the_list_hides_inactive_vendors_and_filters_without_accents(address: SocketAddr, session: &str) {
    let listed = request(address, "GET", LIST, session, "");
    let html = body(&listed);
    assert!(html.contains("Agência Periódicos Sul"), "{html}");
    assert!(html.contains("2 contacts"), "{html}");
    assert!(
        !html.contains("Editora Antiga"),
        "inactive vendors are hidden: {html}"
    );
    let with_inactive = request(address, "GET", &format!("{LIST}?inativos=1"), session, "");
    assert!(body(&with_inactive).contains("Editora Antiga"));
    assert!(
        html.contains("Also Distribuidora Ação Cultural"),
        "the other names under the name: {html}"
    );
    // The box searches the acquisitions index by every word typed (item 24).
    let filtered = indexed(
        address,
        session,
        "nome=AGENCIA&inativos=1",
        "1 of 2 vendors",
    );
    let html = body(&filtered);
    assert!(html.contains("Agência Periódicos Sul"), "{html}");
    assert!(!html.contains("Editora Antiga"), "{html}");
    assert!(html.contains("1 of 2 vendors"), "{html}");
    let other = indexed(address, session, "nome=cultural+acao", "1 of 1 vendor");
    assert!(body(&other).contains("Agência Periódicos Sul"), "{other}");
    let inactive = indexed(address, session, "nome=antiga", "0 of 1 vendor");
    assert!(!body(&inactive).contains("Editora Antiga"), "{inactive}");
    let none = indexed(address, session, "nome=agencia+antiga&inativos=1", "0 of 2");
    assert!(body(&none).contains("0 of 2 vendors"), "{none}");
}

#[test]
fn vendors_are_added_listed_filtered_changed_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "serials");

    let empty = request(address, "GET", LIST, &session, "");
    assert_status(&empty, 200);
    assert!(body(&empty).contains("No vendors yet"), "{empty}");

    let page = add(
        address,
        &session,
        &[
            ("name", "Agência Periódicos Sul"),
            ("active", "1"),
            ("notes", "Assinaturas anuais"),
            ("contact-1-name", "Ana Souza"),
            ("contact-1-email", "ana@example.org"),
            ("contact-1-serial_claims", "1"),
            ("contact-1-serials_primary", "1"),
            ("contact-2-name", "Bruno Lima"),
            ("contact-2-phone", "(11) 5555-0100"),
            ("contact-3-name", ""),
            ("other-1", "Distribuidora Ação Cultural"),
        ],
    );
    let shown = request(address, "GET", &format!("{page}?salvo=1"), &session, "");
    assert_status(&shown, 200);
    let html = body(&shown);
    assert!(html.contains("The vendor was saved."), "{html}");
    assert!(html.contains("value=\"Ana Souza\""), "{html}");
    assert!(
        html.contains("name=\"contact-2-phone\" value=\"(11) 5555-0100\""),
        "{html}"
    );
    // The two contacts and one empty card for the next one.
    assert!(
        html.contains("name=\"contact-3-name\" value=\"\""),
        "{html}"
    );
    assert!(!html.contains("name=\"contact-4-name\""), "{html}");
    assert!(html.contains("__N__"), "the card the page copies");

    add(address, &session, &[("name", "Editora Antiga")]);
    the_list_hides_inactive_vendors_and_filters_without_accents(address, &session);

    // A stale save is refused; the current version saves.
    let token = csrf(&shown);
    let stale = post(
        address,
        &session,
        &page,
        &[
            ("csrf", &token),
            ("row_version", "0"),
            ("name", "Agência Sul"),
        ],
    );
    assert_status(&stale, 422);
    assert!(
        body(&stale).contains("Someone changed this vendor"),
        "{stale}"
    );
    let saved = post(
        address,
        &session,
        &page,
        &[
            ("csrf", &token),
            ("row_version", "1"),
            ("name", "Agência Sul"),
            ("active", "1"),
        ],
    );
    assert_status(&saved, 303);

    let deleted = post(
        address,
        &session,
        &format!("{page}/apagar"),
        &[("csrf", &token), ("row_version", "2")],
    );
    assert_status(&deleted, 303);
    let after = request(address, "GET", &location(&deleted), &session, "");
    assert!(
        body(&after).contains("The vendor Agência Sul was deleted."),
        "{after}"
    );
    assert_status(&request(address, "GET", &page, &session, ""), 404);
}

/// The names of the vendors on a page of the list, in its order.
fn names(page: &str) -> Vec<&str> {
    page.split("vendor-name\" href=\"")
        .skip(1)
        .filter_map(|rest| rest.split_once('>')?.1.split_once("</a>"))
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn a_long_list_comes_in_pages_and_the_box_searches_all_of_them() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 120)
             INSERT INTO vendors (name, active, notes)
             SELECT printf('Livraria %03d', i), i <= 110, '' FROM n;",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let session = sign_in(address, "serials");
    let list = |query: &str| {
        let path = format!("/equipe/aquisicao/fornecedores{query}");
        let page = request(address, "GET", &path, &session, "");
        assert_status(&page, 200);
        page
    };
    let first = list("");
    assert!(first.contains(
        "<span>110 of 110 vendors</span> · <span data-order>Vendors 1 to 50 of 110, by name</span>"
    ));
    assert_eq!(names(&first).len(), 50);
    assert_eq!(names(&first)[0], "Livraria 001");
    assert!(first.contains("href=\"/equipe/aquisicao/fornecedores?pagina=2\" rel=\"next\""));
    assert!(!first.contains("rel=\"prev\""));
    let ending = list("?pagina=3");
    assert_eq!(names(&ending).len(), 10);
    assert!(ending.contains("Vendors 101 to 110 of 110, by name"));
    assert!(!ending.contains("rel=\"next\""));
    // Past the end is the last page.
    assert_eq!(names(&list("?pagina=99")), names(&ending));
    // The tick stays from one page to the next.
    let inactive = list("?inativos=1&pagina=2");
    assert!(inactive.contains("Vendors 51 to 100 of 120, by name"));
    assert!(inactive.contains("?inativos=1&#38;pagina=3\" rel=\"next\""));
    // The box finds a vendor of the last page, and what fits has no pages.
    let found = indexed(address, &session, "nome=109", "1 of 110 vendors");
    assert_eq!(names(&found), ["Livraria 109"]);
    assert!(!found.contains("pagina="));
}

#[test]
fn a_refused_contact_keeps_what_was_typed_and_is_named() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "serials");
    let form = request(address, "GET", &format!("{LIST}/novo"), &session, "");
    let token = csrf(&form);
    let refused = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[
            ("csrf", &token),
            ("name", "Livraria Centro"),
            ("active", "1"),
            ("contact-1-name", "Ana"),
            ("contact-1-email", "ana@example.org"),
            ("contact-4-name", "Balcão"),
            ("contact-4-serial_claims", "1"),
        ],
    );
    assert_status(&refused, 422);
    let html = body(&refused);
    assert!(
        html.contains("Contact 2: A contact that receives serial claims needs an e-mail"),
        "{html}"
    );
    assert!(
        html.contains("vendor-contact vendor-contact-refused"),
        "{html}"
    );
    assert!(
        html.contains("name=\"contact-2-name\" value=\"Balcão\""),
        "{html}"
    );
    assert!(html.contains("value=\"Livraria Centro\""), "{html}");
    let listed = request(address, "GET", LIST, &session, "");
    assert!(
        body(&listed).contains("No vendors yet"),
        "nothing was saved"
    );
}

#[test]
fn staff_without_the_permission_are_refused_and_unknown_vendors_are_404() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let cataloguer = sign_in(address, "cat");
    for path in [LIST.to_owned(), format!("{LIST}/novo"), format!("{LIST}/1")] {
        assert_status(&request(address, "GET", &path, &cataloguer, ""), 403);
    }
    assert_status(
        &post(
            address,
            &cataloguer,
            &format!("{LIST}/novo"),
            &[("csrf", "x"), ("name", "Editora")],
        ),
        403,
    );
    let hub = request(address, "GET", "/equipe/modulo/aquisicoes", &cataloguer, "");
    assert!(!body(&hub).contains(LIST), "{hub}");

    let serials = sign_in(address, "serials");
    let hub = request(address, "GET", "/equipe/modulo/aquisicoes", &serials, "");
    assert!(body(&hub).contains(LIST), "{hub}");
    assert_status(
        &request(address, "GET", &format!("{LIST}/99"), &serials, ""),
        404,
    );
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/novo"),
        &serials,
        "",
    ));
    assert_status(
        &post(
            address,
            &serials,
            &format!("{LIST}/novo"),
            &[
                ("csrf", &token),
                ("name", "Editora"),
                ("contact-0-name", "Ana"),
            ],
        ),
        400,
    );
}

const METHODS: &str = "/equipe/aquisicao/formas-de-pagamento";

/// The id of the method shown with `name` on the payment methods page.
fn method_id(page: &str, name: &str) -> String {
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

/// Test 22: the payment methods page adds, renames and removes a method, refuses a name
/// taken in another case, and is 403 without the vendors permission.
#[test]
fn payment_methods_are_added_renamed_and_removed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "serials");
    let list = request(address, "GET", LIST, &session, "");
    assert!(body(&list).contains(&format!("href=\"{METHODS}\"")));
    let page = request(address, "GET", METHODS, &session, "");
    assert_status(&page, 200);
    assert!(body(&page).contains("No payment methods yet."));
    let token = csrf(&page);

    let added = post(
        address,
        &session,
        METHODS,
        &[("csrf", &token), ("name", " Boleto bancário ")],
    );
    assert_status(&added, 200);
    assert!(body(&added).contains("value=\"Boleto bancário\""));
    let duplicate = post(
        address,
        &session,
        METHODS,
        &[("csrf", &token), ("name", "BOLETO BANCÁRIO")],
    );
    assert_status(&duplicate, 422);
    assert!(body(&duplicate).contains("Another payment method already has this name."));

    let id = method_id(body(&added), "Boleto bancário");
    let renamed = post(
        address,
        &session,
        METHODS,
        &[("csrf", &token), ("id", &id), ("name", "Boleto")],
    );
    assert_status(&renamed, 200);
    assert!(body(&renamed).contains("value=\"Boleto\""));
    let removed = post(
        address,
        &session,
        METHODS,
        &[("csrf", &token), ("id", &id), ("remove", "1")],
    );
    assert_status(&removed, 200);
    assert!(body(&removed).contains("No payment methods yet."));
    let gone = post(
        address,
        &session,
        METHODS,
        &[("csrf", &token), ("id", &id), ("remove", "1")],
    );
    assert_status(&gone, 422);

    let forged = post(
        address,
        &session,
        METHODS,
        &[("csrf", "x"), ("name", "Pix")],
    );
    assert_status(&forged, 403);
    let cataloguer = sign_in(address, "cat");
    assert_status(&request(address, "GET", METHODS, &cataloguer, ""), 403);
    // The permission is checked before the form's token, as on the vendor pages.
    assert_status(
        &post(
            address,
            &cataloguer,
            METHODS,
            &[("csrf", "x"), ("name", "Pix")],
        ),
        403,
    );
}

/// Currencies BRL (active), USD (offered) and GBP (archived), and the payment methods
/// "Boleto" and "Pix".
fn purchasing_lists(data: &Path) {
    use elzevir_app::currencies::CurrencyCommand;
    use elzevir_app::vendors::{PaymentMethodChange, VendorCommand};
    use elzevir_domain::acquisitions::currency::{
        Currency, CurrencyCode, CurrencyState, ExchangeRate,
    };
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "buyer".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::Currencies,
                Permission::Vendors,
            ]
            .into(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let staff = match created {
        WriteOutput::StaffCreated(staff) => Some(staff),
        _ => None,
    }
    .unwrap();
    for (code, state) in [
        ("BRL", CurrencyState::Active),
        ("USD", CurrencyState::Offered),
        ("GBP", CurrencyState::Archived),
    ] {
        let currency = Currency {
            code: CurrencyCode::parse(code).unwrap(),
            symbol: code.to_owned(),
            symbol_first: true,
            symbol_space: true,
            rate: ExchangeRate::parse("1").unwrap(),
            state,
        };
        store
            .submit_as(
                staff.0,
                WriteCommand::Currencies(CurrencyCommand::Add(currency)),
            )
            .unwrap()
            .wait()
            .unwrap();
    }
    for name in ["Boleto", "Pix"] {
        let change = VendorCommand::ChangePaymentMethod(PaymentMethodChange::Add {
            name: name.to_owned(),
        });
        store
            .submit_as(staff.0, WriteCommand::Vendors(change))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
}

/// Posts `fields` to the new vendor form and returns the answer.
fn post_new(address: SocketAddr, session: &str, fields: &[(&str, &str)]) -> String {
    let form = request(address, "GET", &format!("{LIST}/novo"), session, "");
    let token = csrf(&form);
    let mut all = vec![("csrf", token.as_str())];
    all.extend_from_slice(fields);
    post(address, session, &format!("{LIST}/novo"), &all)
}

/// The fields of a vendor with every acquisitions field (test 22).
const FULL: &[(&str, &str)] = &[
    ("name", "Livraria Exemplo"),
    ("active", "1"),
    ("postal_address", "Caixa Postal 10\nCentro"),
    ("phone", "(11) 5555-0100"),
    ("fax", "(11) 5555-0101"),
    ("website", "https://livraria.example.org"),
    ("account_number", "C-123"),
    ("kind", "Livraria"),
    ("list_currency", "USD"),
    ("invoice_currency", "BRL"),
    ("list_includes_tax", "1"),
    ("tax_rate", "12.5"),
    ("discount", "7.25"),
    ("delivery_days", "30"),
    ("payment_method", "Pix"),
    ("other-1", "Exemplo Livros"),
    ("other-2", ""),
    ("contact-1-name", "Ana Souza"),
    ("contact-1-email", "ana@example.org"),
    ("contact-1-fax", "(11) 5555-0102"),
    ("contact-1-orders", "1"),
    ("contact-1-acquisitions_claims", "1"),
    ("contact-1-acquisitions_primary", "1"),
];

/// `FULL` with the field `key` set to `value`.
fn full_with<'a>(key: &'a str, value: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut fields: Vec<(&str, &str)> = FULL
        .iter()
        .map(|&(name, old)| (name, if name == key { value } else { old }))
        .collect();
    if !fields.iter().any(|(name, _)| *name == key) {
        fields.push((key, value));
    }
    fields
}

/// Test 22: the vendor's page saves and shows the acquisitions fields in their groups, the
/// other names and the contacts' new flags, and names the field or row of a refusal.
#[test]
fn the_vendor_page_keeps_the_acquisitions_fields() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    purchasing_lists(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "serials");

    let form = request(address, "GET", &format!("{LIST}/novo"), &session, "");
    let html = body(&form);
    for text in [
        "Address and phone",
        "Ordering",
        "Other names",
        "<option value=\"USD\">USD</option>",
        "name=\"payment_method\" value=\"Boleto\"",
        "name=\"other-1\" value=\"\"",
        "name=\"contact-1-orders\"",
        "name=\"list_includes_tax\" value=\"1\" checked",
        "name=\"invoice_includes_tax\" value=\"1\" checked",
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    assert!(
        !html.contains("GBP"),
        "an archived currency is not offered: {html}"
    );

    let saved = post_new(address, &session, FULL);
    assert_status(&saved, 303);
    let page = location(&saved);
    let shown = request(address, "GET", &page, &session, "");
    let html = body(&shown);
    for text in [
        ">Caixa Postal 10\nCentro</textarea>",
        "name=\"fax\" value=\"(11) 5555-0101\"",
        "href=\"https://livraria.example.org\"",
        "<option value=\"USD\" selected>USD</option>",
        "<option value=\"BRL\" selected>BRL (the library&#39;s)</option>",
        "name=\"list_includes_tax\" value=\"1\" checked",
        "name=\"tax_rate\" value=\"12.5\"",
        "name=\"discount\" value=\"7.25\"",
        "name=\"delivery_days\" value=\"30\"",
        "name=\"payment_method\" value=\"Pix\" checked",
        "name=\"other-1\" value=\"Exemplo Livros\"",
        "name=\"other-2\" value=\"\"",
        "name=\"contact-1-fax\" value=\"(11) 5555-0102\"",
        "name=\"contact-1-orders\" value=\"1\" checked",
        "name=\"contact-1-acquisitions_claims\" value=\"1\" checked",
        "name=\"contact-1-acquisitions_primary\" value=\"1\" checked",
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    assert!(
        !html.contains("name=\"invoice_includes_tax\" value=\"1\" checked"),
        "{html}"
    );
    assert!(!html.contains("name=\"payment_method\" value=\"Boleto\" checked"));
    refusals_name_the_field_or_row(address, &session);
}

/// One refused form: the fields posted, the message, and what the form keeps.
type Refused<'a> = (Vec<(&'a str, &'a str)>, &'a str, &'a str);

/// Refusals keep what was typed and name the field or the row (test 22).
fn refusals_name_the_field_or_row(address: SocketAddr, session: &str) {
    let cases: [Refused<'_>; 5] = [
        (
            full_with("tax_rate", "100"),
            "The tax rate is a percentage",
            "name=\"tax_rate\" value=\"100\" maxlength=\"10\" inputmode=\"decimal\" autocomplete=\"off\" aria-invalid=\"true\"",
        ),
        (
            full_with("discount", "-5"),
            "The discount is a percentage",
            "name=\"discount\" value=\"-5\"",
        ),
        (
            full_with("other-2", "LIVRARIA EXEMPLO"),
            "Other name 2: This other name is the vendor&#39;s own name.",
            "name=\"other-2\" value=\"LIVRARIA EXEMPLO\" maxlength=\"200\" autocomplete=\"off\" aria-invalid=\"true\"",
        ),
        (
            full_with("delivery_days", "1000"),
            "The delivery time takes at most 999 days.",
            "name=\"delivery_days\" value=\"1000\"",
        ),
        (
            full_with("contact-1-email", ""),
            "Contact 1: A contact that receives orders or acquisitions claims needs an e-mail",
            "name=\"other-1\" value=\"Exemplo Livros\"",
        ),
    ];
    for (fields, message, kept) in cases {
        let refused = post_new(address, session, &fields);
        assert_status(&refused, 422);
        let html = body(&refused);
        assert!(html.contains(message), "{message}: {html}");
        assert!(html.contains(kept), "{kept}: {html}");
    }
    let long = "w".repeat(256);
    let refused = post_new(address, session, &full_with("website", &long));
    assert_status(&refused, 422);
    assert!(
        body(&refused).contains("Website: A field is longer"),
        "{refused}"
    );
    let unlisted = post_new(address, session, &full_with("payment_method", "Cheque"));
    assert_status(&unlisted, 422);
    assert!(body(&unlisted).contains("is not on the library&#39;s list"));
    let forged = post_new(address, session, &full_with("list_currency", "dollar"));
    assert_status(&forged, 400);
}

/// An account with only the contracts permission.
fn contracts_keeper(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "contratos".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::Contracts].into(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
}

/// Test 22: the contracts list marks an ended contract; the form is offered and accepted
/// only with the contracts permission; a refusal names the field.
#[test]
fn contracts_are_listed_to_both_permissions_and_changed_with_one() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    contracts_keeper(data.path());
    let (_server, address) = start(data.path());
    let vendors = sign_in(address, "serials");
    let page = add(
        address,
        &vendors,
        &[("name", "Livraria Exemplo"), ("active", "1")],
    );
    let contracts = format!("{page}/contratos");
    let keeper = sign_in(address, "contratos");

    // Only the vendors permission: the list, no form, and a post is refused.
    let seen = request(address, "GET", &contracts, &vendors, "");
    assert_status(&seen, 200);
    assert!(body(&seen).contains("No contracts yet."), "{seen}");
    assert!(!body(&seen).contains("name=\"start\""), "{seen}");
    let token = csrf(&request(address, "GET", &page, &vendors, ""));
    let forged = post(
        address,
        &vendors,
        &contracts,
        &[
            ("csrf", &token),
            ("name", "Anual"),
            ("start", "2000-01-01"),
            ("end", "2000-12-31"),
        ],
    );
    assert_status(&forged, 403);

    // The contracts permission adds, refuses with the field named, changes and deletes.
    let form = request(address, "GET", &contracts, &keeper, "");
    assert!(body(&form).contains("name=\"start\""), "{form}");
    let token = csrf(&form);
    for (name, start, end) in [
        ("Antigo", "2000-01-01", "2000-12-31"),
        ("Vigente", "2000-01-01", "2999-12-31"),
    ] {
        let saved = post(
            address,
            &keeper,
            &contracts,
            &[
                ("csrf", &token),
                ("name", name),
                ("start", start),
                ("end", end),
            ],
        );
        assert_status(&saved, 303);
    }
    contract_refusals_name_the_field(address, &keeper, &contracts, &token);

    let listed = request(address, "GET", &contracts, &vendors, "");
    let html = body(&listed);
    let old_row = html
        .split("<tr")
        .find(|row| row.contains("Antigo"))
        .unwrap();
    assert!(old_row.contains("ended"), "{old_row}");
    let current_row = html
        .split("<tr")
        .find(|row| row.contains("Vigente"))
        .unwrap();
    assert!(!current_row.contains("ended"), "{current_row}");
    // The vendor's page lists them too, without the link to change them.
    let vendor_page = request(address, "GET", &page, &vendors, "");
    assert!(body(&vendor_page).contains("Vigente"));
    assert!(!body(&vendor_page).contains("Change the contracts"));

    a_contract_is_changed_and_deleted(address, &keeper, &contracts, &token);

    // Neither permission: 403; the contracts permission alone does not open the vendor.
    let cataloguer = sign_in(address, "cat");
    assert_status(&request(address, "GET", &contracts, &cataloguer, ""), 403);
    assert_status(&request(address, "GET", &page, &keeper, ""), 403);
}

/// A refused contract keeps what was typed and names the field (test 22).
fn contract_refusals_name_the_field(
    address: SocketAddr,
    keeper: &str,
    contracts: &str,
    token: &str,
) {
    let backwards = post(
        address,
        keeper,
        contracts,
        &[
            ("csrf", token),
            ("name", "Errado"),
            ("start", "2001-01-02"),
            ("end", "2001-01-01"),
        ],
    );
    assert_status(&backwards, 422);
    let html = body(&backwards);
    assert!(
        html.contains("The contract ends before it starts."),
        "{html}"
    );
    assert!(html.contains("value=\"Errado\""), "{html}");
    assert!(
        html.contains("name=\"end\" value=\"2001-01-01\" required aria-invalid=\"true\""),
        "{html}"
    );
    let no_end = post(
        address,
        keeper,
        contracts,
        &[
            ("csrf", token),
            ("name", "Sem fim"),
            ("start", "2001-01-01"),
            ("end", ""),
        ],
    );
    assert_status(&no_end, 422);
    assert!(body(&no_end).contains("The contract needs an end day."));
}

/// Changes and deletes the first contract listed, which then answers 404 (test 22).
fn a_contract_is_changed_and_deleted(
    address: SocketAddr,
    keeper: &str,
    contracts: &str,
    token: &str,
) {
    let managed = request(address, "GET", contracts, keeper, "");
    let edit = body(&managed)
        .split("href=\"")
        .find(|part| part.contains("?editar="))
        .and_then(|part| part.split_once('"'))
        .unwrap()
        .0
        .to_owned();
    let id = edit.split_once("?editar=").unwrap().1.to_owned();
    let editing = request(address, "GET", &edit, keeper, "");
    assert!(body(&editing).contains("Delete this contract"), "{editing}");
    let changed = post(
        address,
        keeper,
        contracts,
        &[
            ("csrf", token),
            ("id", &id),
            ("name", "Antigo (2000)"),
            ("start", "2000-01-01"),
            ("end", "2000-12-31"),
        ],
    );
    assert_status(&changed, 303);
    let deleted = post(
        address,
        keeper,
        contracts,
        &[("csrf", token), ("id", &id), ("remove", "1")],
    );
    assert_status(&deleted, 303);
    let after = request(
        address,
        "GET",
        &format!("{contracts}?apagado=1"),
        keeper,
        "",
    );
    assert!(body(&after).contains("The contract was deleted."));
    assert!(!body(&after).contains("Antigo"));
    assert_status(
        &request(
            address,
            "GET",
            &format!("{contracts}?editar={id}"),
            keeper,
            "",
        ),
        404,
    );
}
