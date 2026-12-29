// SPDX-License-Identifier: GPL-3.0-or-later
//! The invoice pages through the running server (docs/specs/acquisitions/receiving.md,
//! items 1 to 5, 9 and 10).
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
use elzevir_app::invoices::{InvoiceCommand, InvoiceId, Invoices};
use elzevir_app::order_lines::LineId;
use elzevir_app::order_receipts::{LineReceipt, ReceiptPrice};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

mod receive_among_branches;
mod receive_by_book;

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

/// Staff with `invoices`, with every invoice permission, with `budgets` only, and with
/// cataloguing; a vendor; a budget with a fund anyone may use.
fn library(data: &Path) -> VendorId {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut keeper = None;
    for (login, permissions) in [
        ("notas", vec![Permission::Invoices]),
        ("pedidos", vec![Permission::Orders]),
        (
            "chefia",
            vec![
                Permission::Invoices,
                Permission::ReopenInvoices,
                Permission::DeleteInvoices,
            ],
        ),
        ("orcamentos", vec![Permission::Budgets]),
        (
            "juntar",
            vec![Permission::Invoices, Permission::MergeInvoices],
        ),
        ("cat", vec![Permission::Cataloguing]),
        ("fornecedores", vec![Permission::Vendors]),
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
    let saved = store
        .change(
            keeper.unwrap(),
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
    drop(store);
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2026', '2026-01-01', '2026-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'FRE', 'fre', 'Frete geral', 0, 'anyone');",
        )
        .unwrap();
    vendor
}

const LIST: &str = "/equipe/aquisicao/notas-fiscais";

#[test]
fn invoices_are_created_warned_listed_closed_reopened_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    let (_server, address) = start(data.path());
    let clerk = sign_in(address, "notas");

    let first = created(address, &clerk, vendor);
    repeated_number_warns(address, &clerk, vendor, &first);
    listed_and_filtered(address, &clerk, vendor);
    closed_then_reopened(address, &clerk, &first);
    deleted(address, &first);
    others_are_checked(address, &first);
}

/// A new invoice with its days, shipping cost and fund; a bad amount is refused first.
fn created(address: SocketAddr, clerk: &str, vendor: VendorId) -> String {
    let list = get(address, clerk, LIST);
    assert_status(&list, 200);
    assert!(body(&list).contains("/equipe/aquisicao/notas-fiscais/nova\""));
    let form = get(
        address,
        clerk,
        &format!("{LIST}/nova?fornecedor={}", vendor.0),
    );
    assert_status(&form, 200);
    let page = body(&form);
    assert!(
        page.contains(&format!("<option value=\"{}\" selected>", vendor.0)),
        "{page}"
    );
    assert!(page.contains("FRE – Frete geral"), "{page}");
    let token = csrf(page);
    let vendor = vendor.0.to_string();
    let mut fields = vec![
        ("csrf", token.as_str()),
        ("fornecedor", vendor.as_str()),
        ("numero", "NF 100"),
        ("envio", "2026-01-05"),
        ("cobranca", ""),
        ("frete", "twelve"),
        ("fundo", "1"),
    ];
    let refused = post(address, clerk, &format!("{LIST}/nova"), &fields);
    assert_status(&refused, 422);
    assert!(body(&refused).contains("aria-invalid"));
    assert!(
        body(&refused).contains("value=\"NF 100\""),
        "the typed values stay"
    );
    *fields.get_mut(5).unwrap() = ("frete", "12.5");
    let saved = post(address, clerk, &format!("{LIST}/nova"), &fields);
    assert_status(&saved, 303);
    let invoice = location(&saved);
    assert!(invoice.ends_with("?salva=1"), "{invoice}");
    let page = get(address, clerk, &invoice);
    assert_status(&page, 200);
    let shown = body(&page);
    assert!(shown.contains("Invoice NF 100"), "{shown}");
    assert!(shown.contains("12.50"), "{shown}");
    assert!(shown.contains("FRE – Frete geral"), "{shown}");
    assert!(shown.contains("/fechar\""), "{shown}");
    assert!(
        !shown.contains("/apagar\""),
        "deleting needs delete_invoices"
    );
    invoice.split('?').next().unwrap().to_owned()
}

/// Another invoice with the same number warns and lists the first; saving again keeps it.
fn repeated_number_warns(address: SocketAddr, clerk: &str, vendor: VendorId, first: &str) {
    let form = get(address, clerk, &format!("{LIST}/nova"));
    let token = csrf(body(&form));
    let vendor = vendor.0.to_string();
    let fields = vec![
        ("csrf", token.as_str()),
        ("fornecedor", vendor.as_str()),
        ("numero", " nf 100 "),
    ];
    let warned = post(address, clerk, &format!("{LIST}/nova"), &fields);
    assert_status(&warned, 422);
    let shown = body(&warned);
    assert!(shown.contains(&format!("href=\"{first}\"")), "{shown}");
    assert!(shown.contains("name=\"confirmado\""), "{shown}");
    let mut confirmed = fields.clone();
    confirmed.push(("confirmado", "1"));
    let saved = post(address, clerk, &format!("{LIST}/nova"), &confirmed);
    assert_status(&saved, 303);
    assert_ne!(location(&saved).split('?').next().unwrap(), first);
}

/// Both invoices are listed; the filters narrow the list.
fn listed_and_filtered(address: SocketAddr, clerk: &str, vendor: VendorId) {
    let all = get(address, clerk, LIST);
    assert!(body(&all).contains("2 invoices found."), "{}", body(&all));
    let shipped = get(
        address,
        clerk,
        &format!(
            "{LIST}?fornecedor={}&envio_de=2026-01-01&envio_ate=2026-01-31",
            vendor.0
        ),
    );
    assert!(
        body(&shipped).contains("One invoice found."),
        "{}",
        body(&shipped)
    );
    let closed = get(address, clerk, &format!("{LIST}?situacao=fechadas"));
    assert!(body(&closed).contains("No invoice found."));
    // Words go to the acquisitions index: the vendor's name finds both, once indexed.
    let found = searched(address, clerk, "busca=ficticia", "2 invoices found.");
    assert!(found.contains("value=\"ficticia\""), "{found}");
    let numbered = get(address, clerk, &format!("{LIST}?busca=NF+100"));
    assert!(
        body(&numbered).contains("2 invoices found."),
        "{}",
        body(&numbered)
    );
    let missing = get(address, clerk, &format!("{LIST}?busca=Mares"));
    assert!(
        body(&missing).contains("No invoice found."),
        "{}",
        body(&missing)
    );

    // The vendor list counts them, and the vendor's page links them.
    let keeper = sign_in(address, "fornecedores");
    let vendors = get(address, &keeper, "/equipe/aquisicao/fornecedores");
    assert!(body(&vendors).contains("2 invoices"), "{}", body(&vendors));
    let page = get(
        address,
        &keeper,
        &format!("/equipe/aquisicao/fornecedores/{}", vendor.0),
    );
    assert!(
        body(&page).contains(&format!("href=\"{LIST}?fornecedor={}\"", vendor.0)),
        "{}",
        body(&page)
    );
}

/// The invoice list's answer to `query`, once the acquisitions index shows `expected`.
fn searched(address: SocketAddr, clerk: &str, query: &str, expected: &str) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let found = get(address, clerk, &format!("{LIST}?{query}"));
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

/// Closing; reopening needs `reopen_invoices`; a stale form is refused.
fn closed_then_reopened(address: SocketAddr, clerk: &str, invoice: &str) {
    let page = get(address, clerk, invoice);
    let token = csrf(body(&page));
    let close = format!("{invoice}/fechar");
    let closed = post(
        address,
        clerk,
        &close,
        &[("csrf", &token), ("row_version", "1")],
    );
    assert_status(&closed, 303);
    let page = get(address, clerk, invoice);
    assert!(body(&page).contains("Closed on"), "{}", body(&page));
    assert!(
        !body(&page).contains("/reabrir\""),
        "reopening needs reopen_invoices"
    );
    let stale = post(
        address,
        clerk,
        &close,
        &[("csrf", &token), ("row_version", "1")],
    );
    assert_status(&stale, 422);
    let reopen = format!("{invoice}/reabrir");
    let refused = post(
        address,
        clerk,
        &reopen,
        &[("csrf", &token), ("row_version", "2")],
    );
    assert_status(&refused, 403);

    let chief = sign_in(address, "chefia");
    let page = get(address, &chief, invoice);
    assert!(body(&page).contains("/reabrir\""));
    let token = csrf(body(&page));
    let reopened = post(
        address,
        &chief,
        &reopen,
        &[("csrf", &token), ("row_version", "2")],
    );
    assert_status(&reopened, 303);
    let page = get(address, &chief, invoice);
    assert!(body(&page).contains("/fechar\""));
}

/// Deleting needs `delete_invoices` and returns to the list.
fn deleted(address: SocketAddr, invoice: &str) {
    let chief = sign_in(address, "chefia");
    let page = get(address, &chief, invoice);
    let token = csrf(body(&page));
    let gone = post(
        address,
        &chief,
        &format!("{invoice}/apagar"),
        &[("csrf", &token), ("row_version", "3")],
    );
    assert_status(&gone, 303);
    let list = location(&gone);
    assert!(list.starts_with(&format!("{LIST}?apagada=")), "{list}");
    let shown = get(address, &chief, &list);
    assert!(
        body(&shown).contains("Invoice NF 100 deleted."),
        "{}",
        body(&shown)
    );
    assert_status(&get(address, &chief, invoice), 404);
}

/// Another acquisitions permission sees invoices without their forms; cataloguing alone
/// does not.
fn others_are_checked(address: SocketAddr, invoice: &str) {
    let budgets = sign_in(address, "orcamentos");
    let list = get(address, &budgets, LIST);
    assert_status(&list, 200);
    assert!(!body(&list).contains("/nova\""));
    assert_status(&get(address, &budgets, &format!("{LIST}/nova")), 403);
    let other = location_of_first(body(&list));
    let page = get(address, &budgets, &other);
    assert_status(&page, 200);
    assert!(!body(&page).contains("name=\"numero\""));
    assert_ne!(other, invoice);
    let cataloguer = sign_in(address, "cat");
    assert_status(&get(address, &cataloguer, LIST), 403);
}

/// The first invoice the list links.
fn location_of_first(list: &str) -> String {
    let (_, rest) = list.split_once(&format!("href=\"{LIST}/")).unwrap();
    format!("{LIST}/{}", rest.split('"').next().unwrap())
}

/// The library's reasons: one added, the same name in other case refused. Returns the
/// form token.
fn reasons_are_kept(address: SocketAddr, clerk: &str) -> String {
    let reasons = get(address, clerk, "/equipe/aquisicao/motivos-de-ajuste");
    assert_status(&reasons, 200);
    let token = csrf(body(&reasons));
    let added = post(
        address,
        clerk,
        "/equipe/aquisicao/motivos-de-ajuste",
        &[("csrf", &token), ("name", "Desconto")],
    );
    assert_status(&added, 200);
    assert!(body(&added).contains("value=\"Desconto\""));
    let repeated = post(
        address,
        clerk,
        "/equipe/aquisicao/motivos-de-ajuste",
        &[("csrf", &token), ("name", "desconto")],
    );
    assert_status(&repeated, 422);
    token
}

#[test]
fn adjustments_are_added_refused_changed_and_deleted_with_their_reasons() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    let (_server, address) = start(data.path());
    let clerk = sign_in(address, "notas");
    let token = reasons_are_kept(address, &clerk);

    let vendor = vendor.0.to_string();
    let saved = post(
        address,
        &clerk,
        &format!("{LIST}/nova"),
        &[
            ("csrf", &token),
            ("fornecedor", &vendor),
            ("numero", "NF 9"),
        ],
    );
    let invoice = location(&saved).split('?').next().unwrap().to_owned();
    let adjustments = format!("{invoice}/ajustes");

    let empty = post(
        address,
        &clerk,
        &adjustments,
        &[("csrf", &token), ("valor", "")],
    );
    assert_status(&empty, 422);
    assert!(body(&empty).contains("Give the adjustment an amount or a reason."));
    let credit = post(
        address,
        &clerk,
        &adjustments,
        &[
            ("csrf", &token),
            ("valor", "-2.5"),
            ("motivo", "Desconto"),
            ("fundo", "1"),
            ("empenhar", "1"),
            ("nota", "Promoção"),
        ],
    );
    assert_status(&credit, 303);
    let page = get(address, &clerk, &location(&credit));
    let shown = body(&page);
    assert!(shown.contains("Adjustments saved."), "{shown}");
    assert!(shown.contains("value=\"-2.50\""), "{shown}");
    assert!(shown.contains("Adjustments in all: -2.50"), "{shown}");
    assert!(
        shown.contains("<option value=\"Desconto\" selected>"),
        "{shown}"
    );
    let one = format!("{adjustments}/1");
    assert!(shown.contains(&format!("action=\"{one}\"")), "{shown}");

    let changed = post(
        address,
        &clerk,
        &one,
        &[("csrf", &token), ("row_version", "1"), ("valor", "4")],
    );
    assert_status(&changed, 303);
    let stale = post(
        address,
        &clerk,
        &one,
        &[("csrf", &token), ("row_version", "1"), ("valor", "5")],
    );
    assert_status(&stale, 422);
    assert!(
        body(&stale).contains("value=\"5\""),
        "the typed value stays"
    );

    // Another acquisitions permission sees the adjustments without their forms.
    let budgets = sign_in(address, "orcamentos");
    let seen = get(address, &budgets, &invoice);
    assert!(body(&seen).contains("4.00"), "{}", body(&seen));
    assert!(!body(&seen).contains("name=\"valor\""));
    let list = get(address, &budgets, "/equipe/aquisicao/motivos-de-ajuste");
    assert_status(&list, 200);
    assert!(body(&list).contains("Desconto"));
    // The header's sign-out is the only form that posts (interface §22 item 15).
    let page = body(&list);
    let below_header = page.split_once("</header>").map_or(page, |(_, rest)| rest);
    assert!(!below_header.contains("method=\"post\""), "{page}");
    let refused = post(
        address,
        &budgets,
        "/equipe/aquisicao/motivos-de-ajuste",
        &[("csrf", "any"), ("name", "Frete")],
    );
    assert_status(&refused, 403);

    let deleted = post(
        address,
        &clerk,
        &one,
        &[("csrf", &token), ("row_version", "2"), ("apagar", "1")],
    );
    assert_status(&deleted, 303);
    let page = get(address, &clerk, &invoice);
    assert!(body(&page).contains("No adjustments."), "{}", body(&page));
}

/// Item 8: the budget's page counts an invoice's shipping cost as spent and an adjustment
/// that encumbers as ordered, each linked to its invoice.
#[test]
fn the_budget_page_counts_the_invoices_charges() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    let (_server, address) = start(data.path());
    let clerk = sign_in(address, "notas");
    let form = get(address, &clerk, &format!("{LIST}/nova"));
    let token = csrf(body(&form));
    let vendor = vendor.0.to_string();
    let saved = post(
        address,
        &clerk,
        &format!("{LIST}/nova"),
        &[
            ("csrf", &token),
            ("fornecedor", &vendor),
            ("numero", "NF 7"),
            ("frete", "12.5"),
            ("fundo", "1"),
        ],
    );
    assert_status(&saved, 303);
    let invoice = location(&saved).split('?').next().unwrap().to_owned();
    let encumbering = post(
        address,
        &clerk,
        &format!("{invoice}/ajustes"),
        &[
            ("csrf", &token),
            ("valor", "3"),
            ("fundo", "1"),
            ("empenhar", "1"),
        ],
    );
    assert_status(&encumbering, 303);
    let waiting = post(
        address,
        &clerk,
        &format!("{invoice}/ajustes"),
        &[("csrf", &token), ("valor", "40"), ("fundo", "1")],
    );
    assert_status(&waiting, 303);

    let budgets = sign_in(address, "orcamentos");
    let shown = get(address, &budgets, "/equipe/aquisicao/orcamentos/1");
    assert_status(&shown, 200);
    let page = body(&shown);
    for fact in [
        "Use of the funds",
        ">3.00<",
        ">12.50<",
        ">-15.50<",
        "2 entries",
        "Shipping of invoice NF 7",
        "Adjustment of invoice NF 7",
        &format!("href=\"{invoice}\""),
    ] {
        assert!(page.contains(fact), "{fact}: {page}");
    }
    assert!(!page.contains(">40.00<"), "{page}");
}

/// Invoices NF 21 and NF 22 of `vendor`, the second with a credit of 1.25; their pages.
fn two_invoices(address: SocketAddr, clerk: &str, vendor: VendorId) -> (String, String) {
    let token = csrf(body(&get(address, clerk, &format!("{LIST}/nova"))));
    let vendor = vendor.0.to_string();
    let mut made = Vec::new();
    for number in ["NF 21", "NF 22"] {
        let saved = post(
            address,
            clerk,
            &format!("{LIST}/nova"),
            &[
                ("csrf", &token),
                ("fornecedor", &vendor),
                ("numero", number),
            ],
        );
        made.push(location(&saved).split('?').next().unwrap().to_owned());
    }
    let credit = post(
        address,
        clerk,
        &format!("{}/ajustes", made.get(1).unwrap()),
        &[("csrf", &token), ("valor", "-1.25"), ("nota", "Brinde")],
    );
    assert_status(&credit, 303);
    let second = made.pop().unwrap();
    (made.pop().unwrap(), second)
}

/// Item 5: invoices chosen on the list merge into the one kept, which takes the typed
/// header and the others' adjustments.
#[test]
fn invoices_chosen_on_the_list_merge_into_the_one_kept() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    let (_server, address) = start(data.path());
    let clerk = sign_in(address, "notas");
    let (first, second) = two_invoices(address, &clerk, vendor);
    let id = |page: &str| page.rsplit('/').next().unwrap().to_owned();
    let (kept, other) = (id(&first), id(&second));

    // Only `merge_invoices` chooses invoices on the list.
    assert!(!body(&get(address, &clerk, LIST)).contains("name=\"nota\""));
    assert_status(
        &get(address, &clerk, "/equipe/aquisicao/notas-fiscais/juntar"),
        403,
    );
    let merger = sign_in(address, "juntar");
    let list = get(address, &merger, LIST);
    assert!(body(&list).contains(&format!("name=\"nota\" value=\"{kept}\"")));
    assert!(body(&list).contains("action=\"/equipe/aquisicao/notas-fiscais/juntar\""));

    let alone = get(
        address,
        &merger,
        &format!("/equipe/aquisicao/notas-fiscais/juntar?nota={kept}"),
    );
    assert_status(&alone, 422);
    assert!(body(&alone).contains("Choose at least two invoices to merge."));
    assert!(!body(&alone).contains("name=\"manter\""));

    let chosen = format!("/equipe/aquisicao/notas-fiscais/juntar?nota={kept}&nota={other}");
    let page = get(address, &merger, &chosen);
    assert_status(&page, 200);
    let shown = body(&page);
    assert!(
        shown.contains(&format!("name=\"manter\" value=\"{kept}\"")),
        "{shown}"
    );
    assert!(
        shown.contains(&format!("name=\"outra\" value=\"{other}:1\"")),
        "{shown}"
    );
    assert!(shown.contains("value=\"NF 21\""), "{shown}");
    let switched = get(address, &merger, &format!("{chosen}&manter={other}"));
    assert!(body(&switched).contains(&format!("name=\"manter\" value=\"{other}\"")));
    assert!(body(&switched).contains("value=\"NF 22\""));

    let token = csrf(shown);
    let other_version = format!("{other}:1");
    let fields = |shipping: &'static str| {
        vec![
            ("csrf", token.clone()),
            ("manter", kept.clone()),
            ("row_version", "1".to_owned()),
            ("outra", other_version.clone()),
            ("numero", "NF 21-22".to_owned()),
            ("frete", shipping.to_owned()),
        ]
    };
    let posted = |fields: Vec<(&'static str, String)>| {
        let borrowed: Vec<(&str, &str)> = fields
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        post(
            address,
            &merger,
            "/equipe/aquisicao/notas-fiscais/juntar",
            &borrowed,
        )
    };
    let bad = posted(fields("lots"));
    assert_status(&bad, 422);
    assert!(body(&bad).contains("aria-invalid"), "{}", body(&bad));
    assert!(
        body(&bad).contains("value=\"NF 21-22\""),
        "the typed values stay"
    );
    let done = posted(fields(""));
    assert_status(&done, 303);
    let page = location(&done);
    assert_eq!(page, format!("{first}?juntada=1"));
    let shown = get(address, &merger, &page);
    assert!(body(&shown).contains("Invoices merged."));
    assert!(body(&shown).contains("Invoice NF 21-22"));
    assert!(body(&shown).contains("value=\"-1.25\""), "{}", body(&shown));
    assert_status(&get(address, &merger, &second), 404);
}

/// Two copies of a five-copy line received on invoice NF 9 of `vendor`, by a staff
/// member with `receive`.
fn received_line(data: &Path, vendor: VendorId) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "recebe".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::ReceiveOrders,
                Permission::Vendors,
                Permission::StaffInterface,
            ]
            .into_iter()
            .collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(receiver) = created else {
        panic!("expected an account")
    };
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO works (id, title) VALUES (1, 'Romance fictício');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Romance fictício');
             INSERT INTO baskets (id, vendor_id, name, created_on, closed_on, standing)
                 VALUES (1, {vendor}, 'Cesta de janeiro', '2026-01-02', '2026-01-03', 0);
             INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, rate,
                 list_includes_tax, list_price, discount, tax_rate, retail, replacement,
                 estimated, unit, retail_tax_included, retail_tax_excluded,
                 estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                 unit_tax_excluded, tax_value, status, created_on)
                 VALUES (1, 1, 10, 1, 5, 100000, 0, 10000000, 0, 0, 10000000, 10000000,
                     10000000, 10000000, 10000000, 10000000, 10000000, 10000000, 10000000,
                     10000000, 0, 'ordered', '2026-01-02');
             INSERT INTO invoices (id, vendor_id, number, number_key)
                 VALUES (1, {vendor}, 'NF 9', 'nf 9');",
            vendor = vendor.0,
        ))
        .unwrap();
    let ten = Amount::parse("10", DecimalMark::Point).unwrap();
    store
        .change_invoices(
            receiver,
            InvoiceCommand::Receive(Box::new(LineReceipt {
                branches: None,
                line: LineId(1),
                line_version: 1,
                invoice: InvoiceId(1),
                invoice_version: 1,
                copies: 2,
                received_on: jiff::civil::date(2026, 1, 5),
                today: None,
                early: false,
                fund: FundId(1),
                price: ReceiptPrice::Local(ten),
                tax_rate: TaxRate::from_ten_thousandths(0).unwrap(),
                replacement: ten,
                note: String::new(),
                rounding: PriceRounding::Exact,
                items: Vec::new(),
                item_status: elzevir_domain::acquisitions::receipt::ItemStatusChange::Available,
                made: elzevir_app::order_line_items::OrderItems::Unchecked,
                suggestion: None,
            })),
        )
        .unwrap();
}

#[test]
fn the_invoice_lists_the_lines_received_on_it() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    let (_server, address) = start(data.path());
    let clerk = sign_in(address, "notas");

    let list = get(address, &clerk, LIST);
    assert_status(&list, 200);
    assert!(
        body(&list).contains("One record, 2 copies"),
        "{}",
        body(&list)
    );

    let page = get(address, &clerk, &format!("{LIST}/1"));
    assert_status(&page, 200);
    let shown = body(&page);
    for fact in [
        "Lines received",
        "Romance fictício",
        "href=\"/equipe/aquisicao/cestas/1\">Cesta de janeiro<",
        ">FRE<",
        ">2<",
        ">10.00<",
        ">20.00<",
        "Lines, adjustments and shipping",
    ] {
        assert!(shown.contains(fact), "{fact}: {shown}");
    }
    assert!(!shown.contains("No line was received on this invoice."));
}

/// The block `id` of the relation map of `page`.
fn map_block<'p>(page: &'p str, id: &str) -> Option<&'p str> {
    page.split("<article ")
        .skip(1)
        .find(|block| block.contains(&format!("id=\"{id}\"")))
        .map(|block| block.split_once("</article>").unwrap().0)
}

/// Two buyers, one of whom also answers the suggestions, and a line that a patron suggested
/// and of which a part came.
fn bought_in_part(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, more) in [
        ("compras", None),
        ("sugestoes", Some(Permission::PurchaseSuggestions)),
    ] {
        store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::Orders, Permission::StaffInterface]
                    .into_iter()
                    .chain(more)
                    .collect(),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT OR IGNORE INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO circulation_policies (id, name) VALUES (40, 'Livro');
             INSERT INTO patron_categories (id, name, enrolment_months)
                 VALUES (90, 'Leitores fictícios', 12);
             INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                 enrolled, expires)
                 VALUES (7, 'FIC0007', 'Sobrenomefictício', 'Lia', 1, 90, '2026-01-01',
                         '2028-01-01');
             INSERT INTO suggestions (id, patron_id, title, status, suggested_on)
                 VALUES (3, 7, 'O romance que pedi', 'ordered', '2026-01-01');
             INSERT INTO order_line_suggestions (line_id, suggestion_id) VALUES (1, 3);
             INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
                 VALUES (21, 10, 'R0021', 1, 1, 40);
             INSERT INTO order_line_items (item_id, line_id)
                 SELECT 21, line_id FROM order_line_receipts WHERE parent_id = 1;",
        )
        .unwrap();
}

/// Seven more parts of line 1, received as line 2 was.
fn more_parts(data: &Path) {
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    for id in 3..=9 {
        database
            .execute_batch(&format!(
                "CREATE TEMP TABLE part AS SELECT * FROM order_lines WHERE id = 2;
                 UPDATE part SET id = {id};
                 INSERT INTO order_lines SELECT * FROM part;
                 INSERT INTO order_line_receipts (line_id, parent_id) VALUES ({id}, 1);
                 DROP TABLE part;"
            ))
            .unwrap();
    }
}

/// docs/specs/interface/relation-map.md, items 15 to 19.
#[test]
fn an_order_line_is_joined_to_where_it_comes_from_and_to_what_came_of_it() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    bought_in_part(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let page = get(address, &buyer, "/equipe/aquisicao/linhas/1");
    assert_status(&page, 200);
    let shown = body(&page);

    let own = map_block(shown, "linha-1").unwrap();
    assert!(
        own.contains("data-parent=\"sugestao-3 cesta-1 fundo-1\""),
        "{own}"
    );
    assert!(
        own.contains("data-cord-label=\"order of|in the basket|paid by\""),
        "{own}"
    );
    assert!(!own.contains("data-cord-missing"), "{own}");
    let suggestion = map_block(shown, "sugestao-3").unwrap();
    assert!(suggestion.contains("O romance que pedi"), "{suggestion}");
    assert!(!suggestion.contains("href="), "no permission: {suggestion}");
    let basket = map_block(shown, "cesta-1").unwrap();
    assert!(
        basket.contains("href=\"/equipe/aquisicao/cestas/1\""),
        "{basket}"
    );
    let record = map_block(shown, "instancia-10").unwrap();
    assert!(record.contains("href=\"/equipe/acervo?at="), "{record}");
    let part = map_block(shown, "linha-2").unwrap();
    for said in [
        "data-parent=\"linha-1\" data-cord-label=\"received in part\"",
        "href=\"/equipe/aquisicao/linhas/2\"",
        "2 copies",
        "on invoice NF 9",
    ] {
        assert!(part.contains(said), "{said}: {part}");
    }
    // The Item went with the part that came.
    assert_eq!(map_block(shown, "exemplar-21"), None);
    assert!(!shown.contains("Sobrenomefictício"), "{shown}");
    assert!(!shown.contains("FIC0007"), "{shown}");

    let page = get(address, &buyer, "/equipe/aquisicao/linhas/2");
    let shown = body(&page);
    let own = map_block(shown, "linha-2").unwrap();
    assert!(
        own.contains("data-parent=\"linha-1 cesta-1 fundo-1\""),
        "{own}"
    );
    let invoice = map_block(shown, "nota-1").unwrap();
    assert!(
        invoice.contains("href=\"/equipe/aquisicao/notas-fiscais/1\""),
        "{invoice}"
    );
    assert!(
        invoice.contains("data-cord-label=\"received on\""),
        "{invoice}"
    );
    let item = map_block(shown, "exemplar-21").unwrap();
    assert!(
        item.contains("data-parent=\"linha-2\" data-cord-label=\"became the item\""),
        "{item}"
    );

    // Whoever answers the suggestions has the way to this one.
    let answers = sign_in(address, "sugestoes");
    let page = get(address, &answers, "/equipe/aquisicao/linhas/1");
    let suggestion = map_block(body(&page), "sugestao-3").unwrap();
    assert!(
        suggestion.contains("href=\"/equipe/aquisicao/sugestoes/3\""),
        "{suggestion}"
    );

    // Six parts are shown, the newest first, and the others are counted.
    more_parts(data.path());
    let page = get(address, &buyer, "/equipe/aquisicao/linhas/1");
    let shown = body(&page);
    assert!(shown.contains("2 other parts received"), "{shown}");
    assert!(map_block(shown, "linha-9").is_some());
    assert_eq!(map_block(shown, "linha-3"), None);

    // Cancelled, the line breaks its cords with what it promised, not with its basket.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch("UPDATE order_lines SET status = 'cancelled' WHERE id = 1")
        .unwrap();
    let page = get(address, &buyer, "/equipe/aquisicao/linhas/1");
    let shown = body(&page);
    let own = map_block(shown, "linha-1").unwrap();
    assert!(
        own.contains("data-cord-missing=\"sugestao-3 fundo-1\""),
        "{own}"
    );
    let record = map_block(shown, "instancia-10").unwrap();
    assert!(
        record.contains("data-cord-label=\"cancelled\" data-cord-missing=\"linha-1\""),
        "{record}"
    );
}

#[test]
fn a_shipment_from_the_vendor_starts_an_invoice() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    let (_server, address) = start(data.path());
    let shipments = format!("/equipe/aquisicao/fornecedores/{}/recebimentos", vendor.0);
    // Koha's `parcels.pl` needs `order_receive`.
    let clerk = sign_in(address, "notas");
    assert_status(&get(address, &clerk, &shipments), 403);

    let vendor_page = format!("/equipe/aquisicao/fornecedores/{}", vendor.0);
    let keeper = sign_in(address, "fornecedores");
    assert!(!body(&get(address, &keeper, &vendor_page)).contains("Receive a shipment"));
    let receiver = sign_in(address, "recebe");
    let linked = get(address, &receiver, &vendor_page);
    assert!(
        body(&linked).contains(&format!("href=\"{shipments}\">Receive a shipment<")),
        "{}",
        body(&linked)
    );
    let page = get(address, &receiver, &shipments);
    assert_status(&page, 200);
    let shown = body(&page);
    for fact in [
        "Receive a shipment from Livraria Fictícia",
        "Open invoices",
        "href=\"/equipe/aquisicao/notas-fiscais/1/receber\">NF 9<",
        "One record, 2 copies",
        &format!("action=\"{shipments}\""),
        "Create the invoice",
    ] {
        assert!(shown.contains(fact), "{fact}: {shown}");
    }
    assert!(
        !shown.contains("name=\"envio\" value=\"\""),
        "today: {shown}"
    );
    assert!(!shown.contains("name=\"fornecedor\""), "{shown}");
    let token = csrf(shown);

    let repeated = post(
        address,
        &receiver,
        &shipments,
        &[
            ("csrf", &token),
            ("numero", " nf 9 "),
            ("envio", "2026-02-01"),
        ],
    );
    assert_status(&repeated, 422);
    assert!(body(&repeated).contains("href=\"/equipe/aquisicao/notas-fiscais/1\""));
    assert!(body(&repeated).contains("name=\"confirmado\""));
    let bad = post(
        address,
        &receiver,
        &shipments,
        &[("csrf", &token), ("numero", "NF 10"), ("frete", "lots")],
    );
    assert_status(&bad, 422);
    assert!(body(&bad).contains("aria-invalid"), "{}", body(&bad));

    let created = post(
        address,
        &receiver,
        &shipments,
        &[
            ("csrf", &token),
            ("numero", "NF 10"),
            ("envio", "2026-02-01"),
            ("frete", "4.5"),
            ("fundo", "1"),
        ],
    );
    assert_status(&created, 303);
    assert_eq!(
        location(&created),
        "/equipe/aquisicao/notas-fiscais/2/receber"
    );
    let listed = get(address, &receiver, &format!("{shipments}?fechadas=1"));
    assert!(body(&listed).contains("All invoices"));
    assert!(body(&listed).contains(">NF 10<"));
}

#[test]
fn the_receiving_page_lists_what_waits_and_what_the_invoice_received() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    let (_server, address) = start(data.path());
    let receiving = format!("{LIST}/1/receber");
    let clerk = sign_in(address, "notas");
    assert_status(&get(address, &clerk, &receiving), 403);

    let receiver = sign_in(address, "recebe");
    let page = get(address, &receiver, &receiving);
    assert_status(&page, 200);
    let shown = body(&page);
    // The split left 3 copies awaited on line 1; the 2 received are on the new line.
    for fact in [
        "Receive into invoice NF 9",
        "Lines waiting to be received",
        "0 of 3",
        "href=\"/equipe/aquisicao/notas-fiscais/1/receber/1\"",
        "Lines received",
        "Received by fund",
        ">20.00<",
    ] {
        assert!(shown.contains(fact), "{fact}: {shown}");
    }
    let invoice = get(address, &receiver, &format!("{LIST}/1"));
    assert!(body(&invoice).contains(&format!(
        "href=\"{receiving}\">Receive lines into this invoice<"
    )));
    assert!(!body(&get(address, &clerk, &format!("{LIST}/1"))).contains("Receive lines into"));
    let filtered = get(address, &receiver, &format!("{receiving}?titulo=atlas"));
    assert!(body(&filtered).contains("No line of this vendor waits to be received."));
    let found = get(
        address,
        &receiver,
        &format!("{receiving}?titulo=ROMANCE&cesta=janeiro"),
    );
    assert!(body(&found).contains("/receber/1\""));
    assert_status(&get(address, &receiver, &format!("{LIST}/99/receber")), 404);
}

#[test]
fn a_receipt_is_undone_from_the_receiving_page() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    let (_server, address) = start(data.path());
    let receiving = format!("{LIST}/1/receber");
    let undo = format!("{receiving}/2/desfazer");
    let receiver = sign_in(address, "recebe");
    let page = get(address, &receiver, &receiving);
    let shown = body(&page);
    assert!(
        shown.contains(&format!("action=\"{undo}\"")),
        "the split line's receipt can be undone: {shown}"
    );
    let version = shown
        .split("name=\"versao\" value=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned();
    let token = csrf(shown);
    // Without `receive`, or with a stale page, nothing is undone.
    let clerk = sign_in(address, "notas");
    let clerk_token = csrf(body(&get(address, &clerk, &format!("{LIST}/nova"))));
    assert_status(
        &post(
            address,
            &clerk,
            &undo,
            &[("csrf", clerk_token.as_str()), ("versao", version.as_str())],
        ),
        403,
    );
    let stale = post(
        address,
        &receiver,
        &undo,
        &[("csrf", token.as_str()), ("versao", "99")],
    );
    assert_status(&stale, 422);
    assert!(
        body(&stale).contains("Someone changed this line"),
        "{}",
        body(&stale)
    );

    let done = post(
        address,
        &receiver,
        &undo,
        &[("csrf", token.as_str()), ("versao", version.as_str())],
    );
    assert_status(&done, 303);
    assert_eq!(location(&done), format!("{receiving}?desfeito=1"));
    let page = get(address, &receiver, &location(&done));
    let shown = body(&page);
    for fact in ["Receipt undone", "0 of 5", "No line was received"] {
        assert!(shown.contains(fact), "{fact}: {shown}");
    }
    assert!(!shown.contains("/desfazer\""), "{shown}");
}

#[test]
fn the_receipt_form_receives_the_copies_left() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    let (_server, address) = start(data.path());
    let form_path = format!("{LIST}/1/receber/1");
    let receiver = sign_in(address, "recebe");
    assert_status(
        &get(address, &receiver, &format!("{LIST}/1/receber/99")),
        404,
    );

    let form = get(address, &receiver, &form_path);
    assert_status(&form, 200);
    let shown = body(&form);
    for fact in [
        "Receive Romance fictício",
        "name=\"exemplares\" value=\"3\"",
        "max=\"3\"",
        "name=\"preco\" value=\"10.00\"",
        "name=\"imposto\" value=\"0\"",
        "name=\"versao_linha\" value=\"2\"",
        "0 of 3",
    ] {
        assert!(shown.contains(fact), "{fact}: {shown}");
    }
    let token = csrf(shown);
    let fields = |copies: &'static str, version: &'static str| {
        vec![
            ("csrf", token.clone()),
            ("versao_linha", version.to_owned()),
            ("versao_nota", "1".to_owned()),
            ("exemplares", copies.to_owned()),
            ("dia", "2026-01-09".to_owned()),
            ("fundo", "1".to_owned()),
            ("preco", "10.00".to_owned()),
            ("imposto", "0".to_owned()),
            ("reposicao", "10".to_owned()),
            ("nota", String::new()),
        ]
    };
    let posted = |fields: Vec<(&'static str, String)>| {
        let borrowed: Vec<(&str, &str)> = fields
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        post(address, &receiver, &form_path, &borrowed)
    };
    let too_many = posted(fields("9", "2"));
    assert_status(&too_many, 422);
    assert!(body(&too_many).contains("More copies than the line still awaits."));
    assert!(
        body(&too_many).contains("value=\"9\""),
        "the typed value stays"
    );
    let stale = posted(fields("3", "1"));
    assert_status(&stale, 422);
    assert!(body(&stale).contains("Someone changed this line"));
    let unreadable = posted(fields("three", "2"));
    assert_status(&unreadable, 422);

    let done = posted(fields("3", "2"));
    assert_status(&done, 303);
    assert_eq!(location(&done), format!("{LIST}/1/receber?recebida=1"));
    let page = get(address, &receiver, &location(&done));
    assert!(body(&page).contains("“Romance fictício”: "));
    assert!(body(&page).contains("No line of this vendor waits to be received."));
    assert!(body(&page).contains(">50.00<"), "{}", body(&page));
    assert_status(&get(address, &receiver, &form_path), 404);
}

#[test]
fn the_receipt_form_ticks_the_items_that_came() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT OR IGNORE INTO branches (id, name) VALUES (1, 'Central');
             INSERT OR IGNORE INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');
             INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id,
                 barcode, not_for_loan)
                 VALUES (21, 10, 1, 1, 1, 'A21', -1), (22, 10, 1, 1, 1, NULL, -1),
                        (23, 10, 1, 1, 1, 'A23', -1);
             INSERT INTO order_line_items (item_id, line_id) VALUES (21, 1), (22, 1), (23, 1);",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let form_path = format!("{LIST}/1/receber/1");
    let receiver = sign_in(address, "recebe");
    let form = get(address, &receiver, &form_path);
    assert_status(&form, 200);
    let shown = body(&form);
    // Three copies wait: the three Items on order are ticked.
    for fact in [
        "Items that came",
        "name=\"item\" value=\"21\" checked",
        "name=\"item\" value=\"22\" checked",
        "name=\"item\" value=\"23\" checked",
        "A21 (Central)",
        "Item 22, no barcode (Central)",
    ] {
        assert!(shown.contains(fact), "{fact}: {shown}");
    }
    let token = csrf(shown);
    let fields = |copies: &str, items: &[&str]| {
        let mut fields = vec![
            ("csrf", token.clone()),
            ("versao_linha", "2".to_owned()),
            ("versao_nota", "1".to_owned()),
            ("exemplares", copies.to_owned()),
            ("dia", "2026-01-09".to_owned()),
            ("fundo", "1".to_owned()),
            ("preco", "12.345".to_owned()),
            ("imposto", "0".to_owned()),
            ("reposicao", "20".to_owned()),
        ];
        fields.extend(items.iter().map(|item| ("item", (*item).to_owned())));
        fields
    };
    let posted = |fields: Vec<(&'static str, String)>| {
        let borrowed: Vec<(&str, &str)> = fields
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        post(address, &receiver, &form_path, &borrowed)
    };
    let one_short = posted(fields("2", &["23"]));
    assert_status(&one_short, 422);
    let refused = body(&one_short);
    assert!(
        refused.contains("Tick as many Items as the copies received"),
        "{refused}"
    );
    assert!(
        refused.contains("name=\"item\" value=\"23\" checked"),
        "the ticks stay"
    );
    assert!(
        !refused.contains("name=\"item\" value=\"21\" checked"),
        "{refused}"
    );

    let done = posted(fields("2", &["21", "23"]));
    assert_status(&done, 303);
    let items: Vec<(i64, i64, Option<i64>, Option<String>)> =
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .prepare(
                "SELECT i.id, i.not_for_loan, i.price_cents, i.acquired_on
                 FROM items i JOIN order_line_items o ON o.item_id = i.id
                 WHERE o.line_id <> 1 ORDER BY i.id",
            )
            .unwrap()
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
    // The two Items ticked left the line with the copies received, available, at the
    // price typed rounded to the cent.
    let came = |id| (id, 0, Some(1_235), Some("2026-01-09".to_owned()));
    assert_eq!(items, [came(21), came(23)]);
    let form = get(address, &receiver, &form_path);
    assert!(body(&form).contains("name=\"item\" value=\"22\" checked"));
    assert!(!body(&form).contains("value=\"21\""));
}

#[test]
fn the_receipt_form_makes_the_items_of_a_basket_that_makes_them_on_receiving() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT OR IGNORE INTO branches (id, name) VALUES (1, 'Central');
             INSERT OR IGNORE INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');
             UPDATE baskets SET items_made = 'receiving' WHERE id = 1;",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let form_path = format!("{LIST}/1/receber/1");
    let receiver = sign_in(address, "recebe");
    let form = get(address, &receiver, &form_path);
    assert_status(&form, 200);
    let shown = body(&form);
    assert!(shown.contains("Items made now"), "{shown}");
    assert!(shown.contains("name=\"item_branch\""), "{shown}");
    let token = csrf(shown);
    let fields = |branch: &str| {
        vec![
            ("csrf", token.clone()),
            ("versao_linha", "2".to_owned()),
            ("versao_nota", "1".to_owned()),
            ("exemplares", "2".to_owned()),
            ("dia", "2026-01-09".to_owned()),
            ("fundo", "1".to_owned()),
            ("preco", "10".to_owned()),
            ("imposto", "0".to_owned()),
            ("reposicao", "20".to_owned()),
            ("item_branch", branch.to_owned()),
            ("item_policy", "1".to_owned()),
            ("item_call_number", "869.3 R".to_owned()),
            ("item_barcode", "R100".to_owned()),
        ]
    };
    let posted = |fields: Vec<(&'static str, String)>| {
        let borrowed: Vec<(&str, &str)> = fields
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        post(address, &receiver, &form_path, &borrowed)
    };
    let no_branch = posted(fields(""));
    assert_status(&no_branch, 422);
    assert!(body(&no_branch).contains("choose at least their library"));
    assert!(
        body(&no_branch).contains("value=\"869.3 R\""),
        "the fields stay"
    );

    let done = posted(fields("1"));
    assert_status(&done, 303);
    let items: Vec<(String, i64, Option<i64>, Option<String>)> =
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .prepare(
                "SELECT i.barcode, i.not_for_loan, i.price_cents, i.acquired_on
                 FROM items i JOIN order_line_items o ON o.item_id = i.id ORDER BY i.id",
            )
            .unwrap()
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
    let made = |barcode: &str| {
        (
            barcode.to_owned(),
            0,
            Some(1_000),
            Some("2026-01-09".to_owned()),
        )
    };
    assert_eq!(items, [made("R100"), made("R101")]);
}

#[test]
fn the_receipt_form_of_a_subscription_line_makes_no_items() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    let database = || rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    database()
        .execute_batch(
            "INSERT OR IGNORE INTO branches (id, name) VALUES (1, 'Central');
             UPDATE baskets SET items_made = 'receiving' WHERE id = 1;
             INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
                 value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
                 VALUES (1, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15');
             INSERT INTO order_line_subscriptions (line_id, subscription_id) VALUES (1, 1);",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let form_path = format!("{LIST}/1/receber/1");
    let receiver = sign_in(address, "recebe");
    let form = get(address, &receiver, &form_path);
    assert_status(&form, 200);
    let shown = body(&form);
    // The subscription's issues make its Items, so the form asks for none.
    assert!(!shown.contains("Items made now"), "{shown}");
    assert!(!shown.contains("name=\"item_branch\""), "{shown}");
    let token = csrf(shown);
    let done = post(
        address,
        &receiver,
        &form_path,
        &[
            ("csrf", &token),
            ("versao_linha", "2"),
            ("versao_nota", "1"),
            ("exemplares", "1"),
            ("dia", "2026-01-09"),
            ("fundo", "1"),
            ("preco", "10"),
            ("imposto", "0"),
            ("reposicao", "20"),
        ],
    );
    assert_status(&done, 303);
    let items: i64 = database()
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(items, 0);
}

#[test]
fn the_receipt_form_makes_the_line_s_suggestion_available() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT OR IGNORE INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO patron_categories (id, name, enrolment_months)
                 VALUES (91, 'Leitores fictícios', 12);
             INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                 enrolled, expires)
                 VALUES (91, 'FIC0091', 'Fictícia', 'Lia', 1, 91, '2026-01-01', '2028-01-01');
             INSERT INTO suggestions (id, patron_id, title, status, suggested_on)
                 VALUES (7, 91, 'Romance fictício', 'ordered', '2026-12-01');
             INSERT INTO order_line_suggestions (line_id, suggestion_id) VALUES (1, 7);",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let form_path = format!("{LIST}/1/receber/1");
    let receiver = sign_in(address, "recebe");
    let form = get(address, &receiver, &form_path);
    assert_status(&form, 200);
    let shown = body(&form);
    for fact in [
        "Purchase suggestion",
        "href=\"/equipe/aquisicao/sugestoes/7\"",
        // The receiver may not see patrons: the form says a patron made it, without the
        // name (docs/specs/acquisitions/receiving.md, item 18).
        "Suggested by a patron",
        "sends the patron the",
    ] {
        assert!(shown.contains(fact), "{fact}: {shown}");
    }
    assert!(
        !shown.contains("FIC0091") && !shown.contains("Fictícia"),
        "{shown}"
    );
    let token = csrf(shown);
    let done = post(
        address,
        &receiver,
        &form_path,
        &[
            ("csrf", token.as_str()),
            ("versao_linha", "2"),
            ("versao_nota", "1"),
            ("exemplares", "1"),
            ("dia", "2026-01-09"),
            ("fundo", "1"),
            ("preco", "10"),
            ("imposto", "0"),
            ("reposicao", "10"),
            ("motivo", "outro"),
            ("outro_motivo", "Chegou o exemplar"),
        ],
    );
    assert_status(&done, 303);
    let (status, reason): (String, Option<String>) =
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .query_row(
                "SELECT status, staff_reason FROM suggestions WHERE id = 7",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
    assert_eq!(
        (status.as_str(), reason.as_deref()),
        ("available", Some("Chegou o exemplar"))
    );
    let form = get(address, &receiver, &form_path);
    assert!(body(&form).contains("available already"), "{}", body(&form));
}

/// A confirmation sent twice (receiving.md, item 23): the second answer leads to the
/// receiving page and says the receipt was already recorded, instead of blaming someone
/// and sending the person back to the form.
#[test]
fn a_receipt_form_sent_twice_says_it_was_already_recorded() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    let (_server, address) = start(data.path());
    let form_path = format!("{LIST}/1/receber/1");
    let receiver = sign_in(address, "recebe");
    let form = get(address, &receiver, &form_path);
    assert_status(&form, 200);
    let token = csrf(body(&form));
    let fields = |copies: &str| {
        vec![
            ("csrf", token.clone()),
            ("versao_linha", "2".to_owned()),
            ("versao_nota", "1".to_owned()),
            ("exemplares", copies.to_owned()),
            ("dia", "2026-01-09".to_owned()),
            ("fundo", "1".to_owned()),
            ("preco", "10.00".to_owned()),
            ("imposto", "0".to_owned()),
            ("reposicao", "10".to_owned()),
            ("nota", String::new()),
        ]
    };
    let posted = |fields: Vec<(&'static str, String)>| {
        let borrowed: Vec<(&str, &str)> = fields
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        post(address, &receiver, &form_path, &borrowed)
    };
    let first = posted(fields("1"));
    assert_status(&first, 303);
    // Line 2 took the 2 copies received first; this copy is on line 3.
    assert_eq!(location(&first), format!("{LIST}/1/receber?recebida=3"));

    let again = posted(fields("1"));
    assert_status(&again, 303);
    assert_eq!(
        location(&again),
        format!("{LIST}/1/receber?recebida=repetida")
    );
    let page = get(address, &receiver, &location(&again));
    let shown = body(&page);
    assert!(
        shown.contains("This receipt was already recorded. Nothing was received twice.")
            && !shown.contains("Someone changed this line")
            && !shown.contains("Copies received."),
        "{shown}"
    );

    // A different receipt on the version read before is still a line changed since.
    let stale = posted(fields("2"));
    assert_status(&stale, 422);
    assert!(body(&stale).contains("Someone changed this line"));
}

#[test]
fn the_home_of_who_ordered_tells_what_arrived_until_it_is_seen() {
    let data = tempfile::tempdir().unwrap();
    let vendor = library(data.path());
    received_line(data.path(), vendor);
    // Line 2 arrived, and `pedidos` ordered it.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE order_lines SET creator_id =
                 (SELECT id FROM staff_accounts WHERE login = 'pedidos') WHERE id = 2;
             INSERT INTO order_arrivals SELECT creator_id, id FROM order_lines WHERE id = 2;",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let clerk = sign_in(address, "pedidos");
    let home = get(address, &clerk, "/equipe");
    let shown = body(&home);
    for fact in [
        "Your order arrived",
        "<a href=\"/equipe/aquisicao/linhas/2\">Romance fictício</a>",
        "2 copies, ",
        "name=\"linhas\" value=\"2\"",
    ] {
        assert!(shown.contains(fact), "{fact}: {shown}");
    }
    let other = sign_in(address, "notas");
    let others = get(address, &other, "/equipe");
    assert!(!body(&others).contains("Your order arrived"));

    let token = csrf(shown);
    let path = "/equipe/mural/chegadas";
    let forged = [("csrf", "x"), ("linhas", "2")];
    assert_status(&post(address, &clerk, path, &forged), 403);
    let wrong = [("csrf", token.as_str()), ("linhas", "two")];
    assert_status(&post(address, &clerk, path, &wrong), 400);
    let seen = [("csrf", token.as_str()), ("linhas", "2")];
    let done = post(address, &clerk, path, &seen);
    assert_status(&done, 303);
    assert_eq!(location(&done), "/equipe");
    let home = get(address, &clerk, "/equipe");
    assert!(!body(&home).contains("Your order arrived"));
    // Sent twice, it changes nothing.
    assert_status(&post(address, &clerk, path, &seen), 303);
}
