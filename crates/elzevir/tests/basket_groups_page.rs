// SPDX-License-Identifier: GPL-3.0-or-later
//! The basket group pages through the running server (docs/specs/acquisitions/orders.md,
//! item 9).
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

use elzevir_app::baskets::{BasketCommand, BasketHeader, BasketId, BasketOutput, Baskets};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::basket::BasketDraft;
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
    // The order's PDF is not text, so its bytes are read leniently.
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

/// A buyer who keeps basket groups, a buyer who does not, two branches, and a vendor with
/// two closed baskets and an open one.
fn library(data: &Path) -> (VendorId, [BasketId; 3]) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let account = |login: &str, permissions: Vec<Permission>| -> StaffId {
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
        id
    };
    let buyer = account(
        "compras",
        vec![
            Permission::Orders,
            Permission::BasketGroups,
            Permission::Vendors,
        ],
    );
    account("balcao", vec![Permission::Orders]);
    let saved = store
        .change(
            buyer,
            VendorCommand::Add(Vendor {
                name: "Livraria Fictícia".to_owned(),
                active: true,
                notes: String::new(),
                contacts: Vec::new(),
                purchasing: Purchasing::new_vendor(),
            }),
        )
        .unwrap();
    let VendorOutput::Saved { id: vendor, .. } = saved else {
        panic!("expected a vendor")
    };
    let basket = |name: &str| {
        let saved = store
            .change_baskets(
                buyer,
                BasketCommand::Add {
                    send: None,
                    vendor,
                    header: BasketHeader {
                        basket: BasketDraft {
                            name: name.to_owned(),
                            ..BasketDraft::default()
                        },
                        contract: None,
                    },
                    today: jiff::civil::date(2027, 3, 10),
                },
            )
            .unwrap();
        let BasketOutput::Saved { id, .. } = saved else {
            panic!("expected a basket")
        };
        id
    };
    let baskets = [
        basket("Cesta de março"),
        basket("Cesta de abril"),
        basket("Cesta aberta"),
    ];
    store.shutdown().unwrap();
    // Closing needs lines; only the group's rules matter here, so the day is set directly.
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Anexo');
             UPDATE baskets SET closed_on = '2027-03-11' WHERE id IN ({}, {});",
            baskets[0].0, baskets[1].0
        ))
        .unwrap();
    (vendor, baskets)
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

/// Makes group "Remessa de março" of `baskets` from the new group's form; its page.
fn made_group(address: SocketAddr, buyer: &str, groups: &str, baskets: &[BasketId]) -> String {
    let token = csrf(body(&get(address, buyer, &format!("{groups}/novo")))).clone();
    let ids: Vec<String> = baskets.iter().map(|basket| basket.0.to_string()).collect();
    let mut fields = vec![
        ("csrf", token.as_str()),
        ("name", "Remessa de março"),
        ("billing_branch", "1"),
        ("delivery_place", "Rua Fictícia, 100"),
        ("delivery_comment", "Entregar de manhã"),
    ];
    fields.extend(ids.iter().map(|id| ("cestas", id.as_str())));
    let added = post(address, buyer, groups, &fields);
    assert_status(&added, 303);
    location(&added)
}

#[test]
fn a_basket_group_of_closed_baskets_is_made_from_its_form() {
    let data = tempfile::tempdir().unwrap();
    let (vendor, [march, april, open]) = library(data.path());
    let (_server, address) = start(data.path());
    let groups = format!("/equipe/aquisicao/fornecedores/{}/grupos", vendor.0);
    let baskets = format!("/equipe/aquisicao/fornecedores/{}/cestas", vendor.0);

    // Without `basket_groups`, no link and no page.
    let counter = sign_in(address, "balcao");
    assert!(!body(&get(address, &counter, &baskets)).contains(&groups));
    assert_status(&get(address, &counter, &groups), 403);

    let buyer = sign_in(address, "compras");
    let page = get(address, &buyer, &baskets);
    assert!(
        body(&page).contains(&format!("href=\"{groups}\"")),
        "{page}"
    );
    let listed = get(address, &buyer, &groups);
    assert!(body(&listed).contains("No basket groups yet."), "{listed}");

    // The form offers the closed baskets only.
    let new = get(address, &buyer, &format!("{groups}/novo"));
    let page = body(&new);
    assert!(
        page.contains("Cesta de março") && page.contains("Cesta de abril"),
        "{page}"
    );
    assert!(!page.contains("Cesta aberta"), "{page}");
    let token = csrf(page);
    let march_id = march.0.to_string();
    let both = post(
        address,
        &buyer,
        &groups,
        &[
            ("csrf", &token),
            ("name", "Remessa"),
            ("delivery_branch", "2"),
            ("delivery_place", "Rua Fictícia, 100"),
            ("cestas", &march_id),
        ],
    );
    assert_status(&both, 422);
    assert!(
        body(&both).contains("role=\"alert\">Choose a delivery branch"),
        "{both}"
    );
    let open_id = open.0.to_string();
    let open_refused = post(
        address,
        &buyer,
        &groups,
        &[("csrf", &token), ("name", "Remessa"), ("cestas", &open_id)],
    );
    assert_status(&open_refused, 422);
    assert!(
        body(&open_refused).contains("role=\"alert\">Only closed baskets go"),
        "{open_refused}"
    );

    let group = made_group(address, &buyer, &groups, &[march, april]);
    assert!(group.starts_with("/equipe/aquisicao/grupos/"), "{group}");
    let shown = get(address, &buyer, &group);
    let page = body(&shown);
    assert!(page.contains("The group was saved."), "{page}");
    assert!(page.contains("Rua Fictícia, 100"), "{page}");
    // The header also has a checked search scope. Check the basket IDs themselves.
    let checked: Vec<_> = page
        .split("name=\"cestas\" value=\"")
        .skip(1)
        .filter_map(|rest| rest.split_once('"'))
        .filter_map(|(id, attrs)| attrs.starts_with(" checked>").then_some(id))
        .collect();
    assert_eq!(checked.len(), 2, "{page}");
    for basket in [march, april] {
        assert!(checked.contains(&basket.0.to_string().as_str()), "{page}");
    }
    let listed = get(address, &buyer, &groups);
    assert!(body(&listed).contains("2 baskets"), "{listed}");
}

#[test]
fn a_basket_group_is_saved_closed_reopened_and_deleted_from_its_page() {
    let data = tempfile::tempdir().unwrap();
    let (vendor, [march, april, open]) = library(data.path());
    let (_server, address) = start(data.path());
    let groups = format!("/equipe/aquisicao/fornecedores/{}/grupos", vendor.0);
    let buyer = sign_in(address, "compras");
    // Closing an open basket offers a new group to staff who keep groups.
    let open_page = get(
        address,
        &buyer,
        &format!("/equipe/aquisicao/cestas/{}", open.0),
    );
    assert!(body(&open_page).contains("name=\"grupo\""), "{open_page}");
    let group = made_group(address, &buyer, &groups, &[march, april]);
    // A grouped basket names its group and is not reopened.
    let march_page = format!("/equipe/aquisicao/cestas/{}", march.0);
    let page = get(address, &buyer, &march_page);
    assert!(body(&page).contains("Remessa de março (Open)"), "{page}");
    assert!(body(&page).contains("cannot be reopened"), "{page}");
    assert!(
        !body(&page).contains(&format!("action=\"{march_page}/reabrir\"")),
        "{page}"
    );
    let group_path = group.split_once('?').unwrap().0.to_owned();
    let token = csrf(body(&get(address, &buyer, &group_path)));

    // Saving with one basket and the box ticked closes the group.
    let april_id = april.0.to_string();
    let saved = post(
        address,
        &buyer,
        &group_path,
        &[
            ("csrf", &token),
            ("row_version", "1"),
            ("name", "Remessa de março"),
            ("delivery_branch", "2"),
            ("cestas", &april_id),
            ("fechar", "1"),
        ],
    );
    assert_status(&saved, 303);
    assert!(location(&saved).ends_with("?fechado=1"), "{saved}");
    let closed = get(address, &buyer, &location(&saved));
    let page = body(&closed);
    assert!(page.contains("The group was closed."), "{page}");
    assert!(
        page.contains("Anexo") && page.contains("Cesta de abril"),
        "{page}"
    );
    assert!(!page.contains("name=\"cestas\""), "{page}");
    assert!(
        page.contains(&format!("action=\"{group_path}/reabrir\"")),
        "{page}"
    );

    // An old version is refused.
    let stale = post(
        address,
        &buyer,
        &format!("{group_path}/reabrir"),
        &[("csrf", &token), ("row_version", "1")],
    );
    assert_status(&stale, 422);
    let reopened = post(
        address,
        &buyer,
        &format!("{group_path}/reabrir"),
        &[("csrf", &token), ("row_version", "3")],
    );
    assert_status(&reopened, 303);
    let page = get(address, &buyer, &location(&reopened));
    assert!(body(&page).contains("The group was reopened."), "{page}");
    // The other basket left the group and is offered again.
    assert!(body(&page).contains("Cesta de março"), "{page}");

    let deleted = post(
        address,
        &buyer,
        &format!("{group_path}/apagar"),
        &[("csrf", &token), ("row_version", "4")],
    );
    assert_status(&deleted, 303);
    let listed = get(address, &buyer, &location(&deleted));
    let page = body(&listed);
    assert!(page.contains("The group was deleted."), "{page}");
    assert!(page.contains("No basket groups yet."), "{page}");
    assert_status(&get(address, &buyer, &group_path), 404);
}

#[test]
fn a_closed_basket_group_prints_its_order_as_a_pdf() {
    let data = tempfile::tempdir().unwrap();
    let (vendor, [march, april, _]) = library(data.path());
    let (_server, address) = start(data.path());
    let groups = format!("/equipe/aquisicao/fornecedores/{}/grupos", vendor.0);
    let buyer = sign_in(address, "compras");
    let group = made_group(address, &buyer, &groups, &[march, april]);
    let group_path = group.split_once('?').unwrap().0.to_owned();
    let pdf_path = format!("{group_path}/pdf");

    // An open group is closed before its order prints (Koha: `closeandprint`).
    assert_status(&get(address, &buyer, &pdf_path), 409);
    let page = get(address, &buyer, &group_path);
    assert!(body(&page).contains("name=\"imprimir\""), "{page}");
    assert!(
        !body(&page).contains(&format!("href=\"{pdf_path}\"")),
        "{page}"
    );
    let token = csrf(body(&page));
    let closed = post(
        address,
        &buyer,
        &format!("{group_path}/fechar"),
        &[("csrf", &token), ("row_version", "1"), ("imprimir", "1")],
    );
    assert_status(&closed, 303);
    assert_eq!(location(&closed), pdf_path);

    let pdf = get(address, &buyer, &pdf_path);
    assert_status(&pdf, 200);
    let (head, document) = pdf.split_once("\r\n\r\n").unwrap();
    let head = head.to_ascii_lowercase();
    assert!(head.contains("content-type: application/pdf"), "{head}");
    assert!(head.contains("filename=\"remessa-de-mar-o.pdf\""), "{head}");
    assert!(document.starts_with("%PDF-"));
    // The closed group's page links its order.
    let page = get(address, &buyer, &group_path);
    assert!(
        body(&page).contains(&format!("href=\"{pdf_path}\"")),
        "{page}"
    );

    // Staff who do not keep groups do not print them.
    let counter = sign_in(address, "balcao");
    assert_status(&get(address, &counter, &pdf_path), 403);
}
