// SPDX-License-Identifier: GPL-3.0-or-later
//! The basket pages through the running server (docs/specs/acquisitions/orders.md, items 1,
//! 4 and 24).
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
use elzevir_app::staff::{Permission, hash_password};
use elzevir_app::vendors::{ContractId, VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::contract::ContractDraft;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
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

/// Staff with `orders` (two), `all_orders`, cataloguing, and vendors and contracts; two
/// branches; an active vendor with a contract in force and an ended one, and an inactive
/// vendor.
fn library(data: &Path) -> (VendorId, VendorId, ContractId) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut keeper = None;
    for (login, permissions) in [
        ("compras", vec![Permission::Orders]),
        ("colega", vec![Permission::Orders]),
        ("chefia", vec![Permission::AllOrders]),
        ("cat", vec![Permission::Cataloguing]),
        (
            "fornecedores",
            vec![Permission::Vendors, Permission::Contracts],
        ),
    ] {
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: permissions
                    .into_iter()
                    .chain([Permission::StaffInterface])
                    .collect(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        let WriteOutput::StaffCreated(id) = created else {
            panic!("expected an account")
        };
        keeper = Some(id);
    }
    let keeper = keeper.unwrap();
    let vendor = |name: &str, active: bool| {
        let saved = store
            .change(
                keeper,
                VendorCommand::Add(Vendor {
                    name: name.to_owned(),
                    active,
                    notes: String::new(),
                    contacts: Vec::new(),
                    purchasing: Purchasing::new_vendor(),
                }),
            )
            .unwrap();
        let VendorOutput::Saved { id, .. } = saved else {
            panic!("expected a vendor")
        };
        id
    };
    let active = vendor("Livraria Fictícia", true);
    let asleep = vendor("Sebo Fictício", false);
    let contract = |name: &str, end: jiff::civil::Date| {
        let saved = store
            .change(
                keeper,
                VendorCommand::AddContract {
                    vendor: active,
                    contract: ContractDraft {
                        name: name.to_owned(),
                        description: String::new(),
                        start: Some(jiff::civil::date(2020, 1, 1)),
                        end: Some(end),
                    },
                },
            )
            .unwrap();
        let VendorOutput::ContractSaved(id) = saved else {
            panic!("expected a contract")
        };
        id
    };
    let in_force = contract("Contrato vigente", jiff::civil::date(2099, 12, 31));
    contract("Contrato antigo", jiff::civil::date(2021, 12, 31));
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch("INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Anexo');")
        .unwrap();
    (active, asleep, in_force)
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

/// The number at the end of `path`.
fn last_number(path: &str) -> i64 {
    path.trim_end_matches(|c: char| !c.is_ascii_digit())
        .rsplit('/')
        .next()
        .unwrap()
        .split('?')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn baskets_are_started_listed_changed_and_shared() {
    let data = tempfile::tempdir().unwrap();
    let (vendor, asleep, in_force) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let baskets = format!("/equipe/aquisicao/fornecedores/{}/cestas", vendor.0);

    vendors_are_offered(address, &buyer, &baskets, asleep);
    let (basket, token, shown) = new_basket(address, &buyer, &baskets, in_force);
    let colleague = colleague_is_refused(address, &baskets, &basket);
    shared_then_changed(address, &buyer, &token, &shown, &basket, &colleague);
    others_are_checked(address, &buyer, &basket, &baskets, vendor);
}

/// The vendors that take baskets, and the inactive one that does not.
fn vendors_are_offered(address: SocketAddr, buyer: &str, baskets: &str, asleep: VendorId) {
    // The page that starts ordering lists both vendors, the active one first.
    let home = get(address, buyer, "/equipe/aquisicao/cestas");
    assert_status(&home, 200);
    let page = body(&home);
    let (first, second) = (
        page.find("Livraria Fictícia").unwrap(),
        page.find("Sebo Fictício").unwrap(),
    );
    assert!(first < second, "{page}");
    assert!(page.contains(baskets), "{page}");

    // An inactive vendor takes no new basket.
    let sleeping = get(
        address,
        buyer,
        &format!("/equipe/aquisicao/fornecedores/{}/cestas", asleep.0),
    );
    assert_status(&sleeping, 200);
    assert!(!body(&sleeping).contains("/nova\""));
    assert_status(
        &get(
            address,
            buyer,
            &format!("/equipe/aquisicao/fornecedores/{}/cestas/nova", asleep.0),
        ),
        303,
    );
}

/// Starts a basket through the form and returns its path, the buyer's token
/// and its page.
fn new_basket(
    address: SocketAddr,
    buyer: &str,
    baskets: &str,
    in_force: ContractId,
) -> (String, String, String) {
    // The new basket's form offers a name and only the contract in force.
    let form = get(address, buyer, &format!("{baskets}/nova"));
    assert_status(&form, 200);
    let page = body(&form);
    assert!(page.contains("value=\"Livraria Fictícia "), "{page}");
    assert!(page.contains("Contrato vigente"), "{page}");
    assert!(!page.contains("Contrato antigo"), "{page}");
    // The first moment names the library's default, on ordering when unset.
    assert!(
        page.contains("When ordering (the library&#39;s default)"),
        "{page}"
    );
    let token = csrf(page);

    // An empty name is refused and named; what was typed stays.
    let refused = post(
        address,
        buyer,
        &format!("{baskets}/nova"),
        &[
            ("csrf", &token),
            ("name", " "),
            ("note", "Pedido do semestre"),
        ],
    );
    assert_status(&refused, 422);
    assert!(body(&refused).contains("Pedido do semestre"));
    assert!(body(&refused).contains("aria-invalid"));

    let contract = in_force.0.to_string();
    let saved = post(
        address,
        buyer,
        &format!("{baskets}/nova"),
        &[
            ("csrf", &token),
            ("name", "Livros 2027"),
            ("billing_branch", "1"),
            ("delivery_branch", "2"),
            ("items_made", "receiving"),
            ("contract", &contract),
            ("note", "Pedido do semestre"),
        ],
    );
    assert_status(&saved, 303);
    let page_path = location(&saved);
    assert!(page_path.ends_with("?salvo=1"), "{page_path}");
    let id = last_number(&page_path);
    let shown = get(address, buyer, &page_path);
    assert_status(&shown, 200);
    let page = body(&shown);
    assert!(page.contains("Livros 2027"));
    assert!(page.contains("compras"), "the creator is named: {page}");
    assert!(page.contains("value=\"receiving\" selected"), "{page}");
    assert!(page.contains("Pedido do semestre"));

    // The vendor's list shows it open.
    let listed = get(address, buyer, baskets);
    assert!(body(&listed).contains(&format!("/equipe/aquisicao/cestas/{id}")));
    (
        format!("/equipe/aquisicao/cestas/{id}"),
        token,
        body(&shown).to_owned(),
    )
}

/// A colleague with `orders` alone; returns their session and token.
fn colleague_is_refused(address: SocketAddr, baskets: &str, basket: &str) -> (String, String) {
    // A colleague with `orders` only sees who manages it, and is refused a change.
    let colleague = sign_in(address, "colega");
    let seen = get(address, &colleague, basket);
    assert_status(&seen, 200);
    let page = body(&seen);
    assert!(page.contains("basket-managed-by"), "{page}");
    assert!(!page.contains("name=\"row_version\""), "{page}");
    // The colleague's token, from a page with a form.
    let colleague_token = csrf(body(&get(address, &colleague, &format!("{baskets}/nova"))));
    let not_yours = post(
        address,
        &colleague,
        basket,
        &[
            ("csrf", &colleague_token),
            ("row_version", "1"),
            ("name", "Outra"),
        ],
    );
    assert_status(&not_yours, 422);
    assert!(
        body(&not_yours).contains("Only the basket"),
        "{}",
        body(&not_yours)
    );
    (colleague, colleague_token)
}

/// The creator shares the basket; the colleague may then change it.
fn shared_then_changed(
    address: SocketAddr,
    buyer: &str,
    token: &str,
    shown: &str,
    basket: &str,
    (colleague, colleague_token): &(String, String),
) {
    let colleague_id = shown
        .split("<span>colega</span>")
        .next()
        .unwrap()
        .rsplit("value=\"")
        .next()
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_owned();
    let shared = post(
        address,
        buyer,
        &format!("{basket}/usuarios"),
        &[
            ("csrf", token),
            ("row_version", "1"),
            ("users", &colleague_id),
        ],
    );
    assert_status(&shared, 303);
    assert!(location(&shared).ends_with("?usuarios=1"));
    let renamed = post(
        address,
        colleague,
        basket,
        &[
            ("csrf", colleague_token),
            ("row_version", "2"),
            ("name", "Livros 2028"),
        ],
    );
    assert_status(&renamed, 303);
    // A form read before that change is stale.
    let stale = post(
        address,
        buyer,
        basket,
        &[("csrf", token), ("row_version", "2"), ("name", "Velho")],
    );
    assert_status(&stale, 422);
    assert!(body(&stale).contains("Livros 2028"), "{}", body(&stale));
}

/// Other staff: `all_orders`, no order permission, and the vendor page.
fn others_are_checked(
    address: SocketAddr,
    buyer: &str,
    basket: &str,
    baskets: &str,
    vendor: VendorId,
) {
    // `all_orders` manages every basket.
    let chief = sign_in(address, "chefia");
    let managed = get(address, &chief, basket);
    assert!(body(&managed).contains("name=\"row_version\" value=\"3\""));

    // Staff without an order permission are refused; unknown baskets are 404.
    let cataloguer = sign_in(address, "cat");
    assert_status(&get(address, &cataloguer, "/equipe/aquisicao/cestas"), 403);
    assert_status(&get(address, &cataloguer, basket), 403);
    assert_status(&get(address, buyer, "/equipe/aquisicao/cestas/999"), 404);

    // The vendor's page links its baskets for staff who work with them.
    let keeper = sign_in(address, "fornecedores");
    let vendor_page = get(
        address,
        &keeper,
        &format!("/equipe/aquisicao/fornecedores/{}", vendor.0),
    );
    assert!(!body(&vendor_page).contains(baskets));
}
